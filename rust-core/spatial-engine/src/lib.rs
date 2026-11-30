//! Table occupancy geometry and status state machine.
//!
//! Everything here runs in normalised `0..=1` frame space, so the same
//! configuration survives resolution changes as long as the aspect ratio is
//! preserved (ADR 0008).
//!
//! One exception: [`view`] compares raw pixel frames to detect a camera that
//! moved, because a 32x18 luminance grid cannot be derived from normalised
//! coordinates without the pixels themselves.

pub mod anchor;
pub mod centroid;
pub mod debounce;
pub mod error;
pub mod geometry;
pub mod loader;
pub mod multi_table;
pub mod polygon;
pub mod region;
pub mod state_machine;
pub mod view;

pub use anchor::Anchor;
pub use centroid::Detection;
pub use debounce::{DebounceConfig, Debounced};
pub use error::ConfigError;
pub use geometry::{
    centroid_normalized, needs_recalibration, to_normalized, AspectRatio, FrameSize, PixelBox,
};
pub use loader::{TableConfig, TableConfigSet, CURRENT_VERSION};
pub use multi_table::{
    assign, totals_for, Assignment, NormalizedDetection, TableTotals, DEFAULT_MIN_CONFIDENCE,
};
pub use polygon::{Point, Polygon, EDGE_TOLERANCE, MIN_POLYGON_AREA};
pub use region::AnalysisRegion;
pub use state_machine::{TableState, TableStateMachine, TableStatus};
pub use view::{
    changed_fraction, ViewChangeConfig, ViewError, ViewGuard, ViewSignature, ViewVerdict,
    DEFAULT_VIEW_COLS, DEFAULT_VIEW_ROWS,
};

use std::time::Duration;

/// Engine that owns every table state machine.
#[derive(Debug, Clone)]
pub struct SpatialEngine {
    config: TableConfigSet,
    debounce: DebounceConfig,
    tables: Vec<TableStateMachine>,
    anchor: Anchor,
}

/// One status change produced by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineEvent {
    /// Index into [`SpatialEngine::table_ids`].
    pub table_index: usize,
    /// New state.
    pub state: TableState,
}

impl SpatialEngine {
    /// Build an engine from a validated configuration.
    pub fn new(config: TableConfigSet, debounce: DebounceConfig, now: Duration) -> Self {
        Self::with_anchor(config, debounce, now, Anchor::default())
    }

    /// Build an engine with an explicit person-to-table anchor.
    ///
    /// The anchor is a session setting, not part of `tables_json`: an existing
    /// map keeps counting the same way until the caller opts into an experiment.
    pub fn with_anchor(
        config: TableConfigSet,
        debounce: DebounceConfig,
        now: Duration,
        anchor: Anchor,
    ) -> Self {
        let tables = config
            .tables
            .iter()
            .map(|table| TableStateMachine::new(table.id.clone(), debounce, now))
            .collect();

        Self {
            config,
            debounce,
            tables,
            anchor,
        }
    }

    /// Configuration in use.
    pub fn config(&self) -> &TableConfigSet {
        &self.config
    }

    /// Mapped analysis scope, or `None` when no table was configured.
    ///
    /// The overlay draws this rectangle as the blue "watched area" outline, so
    /// the operator sees exactly the scope the counts come from instead of a
    /// second, hand-maintained copy in Kotlin.
    pub fn analysis_region(&self) -> Option<AnalysisRegion> {
        self.config.analysis_region()
    }

    /// Debounce configuration.
    pub fn debounce(&self) -> DebounceConfig {
        self.debounce
    }

    /// Anchor used when assigning people to tables.
    pub fn anchor(&self) -> Anchor {
        self.anchor
    }

    /// Table identifiers in engine order.
    pub fn table_ids(&self) -> Vec<&str> {
        self.tables.iter().map(TableStateMachine::id).collect()
    }

    /// Current state for one table.
    pub fn state(&self, table_id: &str) -> Option<TableState> {
        self.tables
            .iter()
            .find(|table| table.id() == table_id)
            .map(TableStateMachine::state)
    }

    /// Feed one frame worth of detections.
    pub fn update(
        &mut self,
        detections: &[PixelBox],
        frame: FrameSize,
        now: Duration,
    ) -> Vec<EngineEvent> {
        let normalized: Vec<NormalizedDetection> = detections
            .iter()
            .map(|bbox| NormalizedDetection {
                centroid: self.anchor.point(*bbox, frame.width, frame.height),
                confidence: 1.0,
            })
            .collect();

        self.update_normalized(&normalized, now)
    }

    /// Feed detections that already carry confidence and normalised centres.
    pub fn update_normalized(
        &mut self,
        detections: &[NormalizedDetection],
        now: Duration,
    ) -> Vec<EngineEvent> {
        self.update_normalized_with_totals(detections, now).0
    }

    /// Feed detections and return the per-table totals that decided the states.
    ///
    /// The FFI layer builds its events from these totals. Returning them here
    /// keeps one assignment pass per frame and guarantees that the debounce
    /// decision and the reported person count can never disagree.
    pub fn update_normalized_with_totals(
        &mut self,
        detections: &[NormalizedDetection],
        now: Duration,
    ) -> (Vec<EngineEvent>, Vec<TableTotals>) {
        let totals = totals_for(&self.config, detections, DEFAULT_MIN_CONFIDENCE);

        let mut events = Vec::new();
        for (index, table) in self.tables.iter_mut().enumerate() {
            let count = totals.get(index).map_or(0, |totals| totals.persons);
            if let Some(state) = table.observe(count, now) {
                events.push(EngineEvent {
                    table_index: index,
                    state,
                });
            }
        }
        (events, totals)
    }

    /// Mark every table `unknown` when the source drops.
    pub fn stream_down(&mut self, now: Duration) -> Vec<EngineEvent> {
        self.tables
            .iter_mut()
            .enumerate()
            .filter_map(|(index, table)| {
                table.stream_down(now).map(|state| EngineEvent {
                    table_index: index,
                    state,
                })
            })
            .collect()
    }

    /// Mark every table `available` after the source recovers.
    pub fn stream_up(&mut self, now: Duration) -> Vec<EngineEvent> {
        self.tables
            .iter_mut()
            .enumerate()
            .filter_map(|(index, table)| {
                table.stream_up(now).map(|state| EngineEvent {
                    table_index: index,
                    state,
                })
            })
            .collect()
    }

    /// True when the configured aspect ratio no longer matches the stream.
    pub fn needs_recalibration(&self, frame: FrameSize) -> bool {
        needs_recalibration(self.config.aspect_ratio, frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = include_str!("../../../contracts/fixtures/valid/meja-mock.json");

    fn engine() -> SpatialEngine {
        SpatialEngine::new(
            TableConfigSet::from_json(CONFIG).unwrap(),
            DebounceConfig::new(Duration::from_secs(2)),
            Duration::ZERO,
        )
    }

    #[test]
    fn polygon_survives_resolution_change_when_aspect_matches() {
        let engine = engine();
        assert!(!engine.needs_recalibration(FrameSize::new(960, 540).unwrap()));
        assert!(!engine.needs_recalibration(FrameSize::new(1280, 720).unwrap()));
        assert!(!engine.needs_recalibration(FrameSize::new(768, 432).unwrap()));
    }

    #[test]
    fn aspect_change_requires_recalibration() {
        let engine = engine();
        assert!(engine.needs_recalibration(FrameSize::new(1024, 768).unwrap()));
        assert_eq!(engine.table_ids(), vec!["meja-mock"]);
    }

    #[test]
    fn engine_publishes_the_scope_the_user_mapped() {
        let engine = engine();
        let region = engine
            .analysis_region()
            .expect("the fixture maps one table, so there is a scope");

        assert!(region.width > 0.0 && region.height > 0.0);
        for table in &engine.config().tables {
            for point in table.polygon.points() {
                assert!(
                    region.contains(*point),
                    "the published scope must contain the mapping it came from"
                );
            }
        }
    }

    #[test]
    fn person_inside_polygon_occupies_after_debounce() {
        let mut engine = engine();
        let frame = FrameSize::new(1280, 720).unwrap();
        let person = PixelBox::new(384.0, 216.0, 0.0, 0.0);

        assert!(engine.update(&[person], frame, Duration::ZERO).is_empty());
        let events = engine.update(&[person], frame, Duration::from_secs(2));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].state.status, TableStatus::Occupied);
    }

    #[test]
    fn person_outside_polygon_keeps_table_available() {
        let mut engine = engine();
        let frame = FrameSize::new(1280, 720).unwrap();
        let person = PixelBox::new(1000.0, 500.0, 0.0, 0.0);

        assert!(engine.update(&[person], frame, Duration::ZERO).is_empty());
        assert!(engine
            .update(&[person], frame, Duration::from_secs(2))
            .is_empty());
        assert_eq!(
            engine.state("meja-mock").unwrap().status,
            TableStatus::Available
        );
    }

    #[test]
    fn seated_person_counts_only_when_the_bottom_anchor_is_used() {
        let config = TableConfigSet::from_json(CONFIG).unwrap();
        let frame = FrameSize::new(1280, 720).unwrap();
        // Body extends from y=20 to y=160: the centre (90) is above the
        // polygon (y=144..288) while the feet (160) are inside it.
        let person = PixelBox::new(384.0, 20.0, 0.0, 140.0);
        let now = Duration::from_secs(2);

        let mut centered = SpatialEngine::with_anchor(
            config.clone(),
            DebounceConfig::new(Duration::ZERO),
            Duration::ZERO,
            Anchor::Center,
        );
        assert!(centered.update(&[person], frame, now).is_empty());
        assert_eq!(
            centered.state("meja-mock").unwrap().status,
            TableStatus::Available
        );

        let mut bottom = SpatialEngine::with_anchor(
            config,
            DebounceConfig::new(Duration::ZERO),
            Duration::ZERO,
            Anchor::BottomCenter,
        );
        let events = bottom.update(&[person], frame, now);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].state.status, TableStatus::Occupied);
    }

    #[test]
    fn the_default_engine_counts_a_seated_person_by_the_feet() {
        // Body from y=20 to y=160: the centre (90) is above the polygon
        // (y=144..288) while the feet (160) are inside it. A default engine
        // must behave like the foot anchor, not like the old centre anchor.
        let mut engine = SpatialEngine::new(
            TableConfigSet::from_json(CONFIG).unwrap(),
            DebounceConfig::new(Duration::ZERO),
            Duration::ZERO,
        );
        assert_eq!(engine.anchor(), Anchor::FootWithFallback);

        let frame = FrameSize::new(1280, 720).unwrap();
        let person = PixelBox::new(384.0, 20.0, 0.0, 140.0);
        let events = engine.update(&[person], frame, Duration::from_secs(2));

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].state.status, TableStatus::Occupied);
    }

    #[test]
    fn unreachable_camera_marks_tables_unknown() {
        let mut engine = engine();
        let frame = FrameSize::new(1280, 720).unwrap();
        let person = PixelBox::new(384.0, 216.0, 0.0, 0.0);
        engine.update(&[person], frame, Duration::ZERO);
        engine.update(&[person], frame, Duration::from_secs(2));

        let events = engine.stream_down(Duration::from_millis(2_500));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].state.status, TableStatus::Unknown);
        assert_eq!(
            engine.stream_down(Duration::from_secs(30)).len(),
            0,
            "unknown must be reported once, not every tick"
        );
    }

    #[test]
    fn empty_frames_flip_back_after_debounce() {
        let mut engine = engine();
        let frame = FrameSize::new(1280, 720).unwrap();
        let person = PixelBox::new(384.0, 216.0, 0.0, 0.0);
        engine.update(&[person], frame, Duration::ZERO);
        engine.update(&[person], frame, Duration::from_secs(2));

        assert!(engine.update(&[], frame, Duration::from_secs(3)).is_empty());
        let events = engine.update(&[], frame, Duration::from_secs(5));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].state.status, TableStatus::Available);
    }
}
