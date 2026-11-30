//! Which point of a person box is tested against a table polygon.
//!
//! The default is `FootWithFallback`: a seated person is assigned to a table by
//! the bottom-centre of the box, because the centre is often above the table.
//! When the box touches the bottom edge the feet are not in view, so the point
//! falls back to the centre and `bbox_clipped` marks the count as uncertain.
//! `Center` and `BottomCenter` remain available for comparison (Q-04 in
//! `docs/detection-quality-todo.md`).

use crate::geometry::PixelBox;
use crate::polygon::Point;

/// Point of a detection that decides which table it occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Anchor {
    /// Middle of the box. Kept for comparison with the default.
    Center,
    /// Middle of the box's bottom edge.
    BottomCenter,
    /// Bottom edge, falling back to the centre when the feet are not in view.
    #[default]
    FootWithFallback,
}

impl Anchor {
    /// Parse the name used by the FFI and by experiment configurations.
    ///
    /// An unknown name is an error rather than a silent `Center`: a preset
    /// that asks for feet must never quietly count heads instead.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "center" => Some(Self::Center),
            "bottom_center" => Some(Self::BottomCenter),
            "foot_with_fallback" => Some(Self::FootWithFallback),
            _ => None,
        }
    }

    /// Stable name used in logs and error messages.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Center => "center",
            Self::BottomCenter => "bottom_center",
            Self::FootWithFallback => "foot_with_fallback",
        }
    }

    /// Whether the box reaches the bottom of the frame, where feet are cut off.
    pub(crate) fn feet_clipped(box_: PixelBox, frame_height: u32) -> bool {
        let height = f64::from(frame_height);
        height > 0.0 && box_.y + box_.height >= height
    }

    /// Whether this anchor had to fall back to the centre because the box
    /// reaches the bottom of the frame and the feet are out of view.
    ///
    /// Only `FootWithFallback` can return `true`. The FFI publishes this as
    /// `bbox_clipped` so the app can show that the count for that person is a
    /// guess instead of pretending the feet were seen.
    pub fn uses_fallback(self, box_: PixelBox, frame_height: u32) -> bool {
        self == Self::FootWithFallback && Self::feet_clipped(box_, frame_height)
    }

    /// Normalised point tested against polygons for one detection.
    pub fn point(self, box_: PixelBox, frame_width: u32, frame_height: u32) -> Point {
        let width = f64::from(frame_width);
        let height = f64::from(frame_height);
        if width <= 0.0 || height <= 0.0 {
            return Point::new(0.0, 0.0);
        }

        let left = (box_.x / width).clamp(0.0, 1.0);
        let top = (box_.y / height).clamp(0.0, 1.0);
        let right = ((box_.x + box_.width) / width).clamp(left, 1.0);
        let bottom = ((box_.y + box_.height) / height).clamp(top, 1.0);

        let (x, y) = match self {
            Self::Center => ((left + right) / 2.0, (top + bottom) / 2.0),
            Self::BottomCenter => ((left + right) / 2.0, bottom),
            Self::FootWithFallback if self.uses_fallback(box_, frame_height) => {
                ((left + right) / 2.0, (top + bottom) / 2.0)
            }
            Self::FootWithFallback => ((left + right) / 2.0, bottom),
        };
        Point::new(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_anchor_is_foot_with_fallback_for_seated_people() {
        assert_eq!(Anchor::default(), Anchor::FootWithFallback);
        let standing = PixelBox::new(100.0, 20.0, 100.0, 200.0);
        let point = Anchor::default().point(standing, 640, 360);
        let bottom = Anchor::BottomCenter.point(standing, 640, 360);
        assert_eq!(point, bottom);
        assert!(!Anchor::default().uses_fallback(standing, 360));
    }

    #[test]
    fn the_default_anchor_falls_back_to_centre_when_feet_are_not_visible() {
        let clipped = PixelBox::new(100.0, 300.0, 100.0, 120.0);
        let point = Anchor::default().point(clipped, 640, 360);
        assert_eq!(point, Anchor::Center.point(clipped, 640, 360));
        assert!(Anchor::default().uses_fallback(clipped, 360));
    }

    #[test]
    fn bottom_anchor_selects_a_point_inside_a_table_below_the_centre() {
        let person = PixelBox::new(100.0, 20.0, 100.0, 200.0);
        let center = Anchor::Center.point(person, 640, 360);
        let bottom = Anchor::BottomCenter.point(person, 640, 360);
        assert!((center.y - 120.0 / 360.0).abs() < 1e-9);
        assert!((bottom.y - 220.0 / 360.0).abs() < 1e-9);
        assert!(bottom.y > center.y);
    }

    #[test]
    fn foot_anchor_falls_back_to_centre_when_the_box_is_cut_by_the_frame_edge() {
        let clipped = PixelBox::new(100.0, 300.0, 100.0, 120.0);
        let bottom = Anchor::BottomCenter.point(clipped, 640, 360);
        let foot = Anchor::FootWithFallback.point(clipped, 640, 360);
        let center = Anchor::Center.point(clipped, 640, 360);
        assert!((bottom.y - 1.0).abs() < 1e-9);
        assert_eq!(foot, center);
        assert!(foot.y < bottom.y);
    }

    #[test]
    fn only_the_foot_anchor_reports_a_fallback_when_the_box_touches_the_edge() {
        let clipped = PixelBox::new(100.0, 300.0, 100.0, 120.0);
        let visible = PixelBox::new(100.0, 100.0, 100.0, 120.0);
        assert!(Anchor::FootWithFallback.uses_fallback(clipped, 360));
        assert!(!Anchor::FootWithFallback.uses_fallback(visible, 360));
        assert!(!Anchor::BottomCenter.uses_fallback(clipped, 360));
        assert!(!Anchor::Center.uses_fallback(clipped, 360));
    }

    #[test]
    fn unknown_anchor_name_is_not_silently_mapped_to_centre() {
        assert_eq!(Anchor::parse("center"), Some(Anchor::Center));
        assert_eq!(Anchor::parse("bottom_center"), Some(Anchor::BottomCenter));
        assert_eq!(
            Anchor::parse("foot_with_fallback"),
            Some(Anchor::FootWithFallback)
        );
        assert_eq!(Anchor::parse("feet"), None);
        assert_eq!(Anchor::parse("CENTER"), None);
    }
}
