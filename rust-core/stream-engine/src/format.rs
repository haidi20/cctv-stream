/// Pixel formats produced by the Rust-side decoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// Planar YUV 4:2:0 (raw decoder output before conversion).
    I420,
    /// Packed RGBA8, 4 bytes per pixel.
    Rgba8,
    /// Packed RGB888, 3 bytes per pixel. This is the format the AI contract
    /// (`stream-engine::decode::validate_rgb888_frame` and `Frame::payload`)
    /// expects, so the decoder can hand a frame to `ai-engine` without an
    /// intermediate copy through Kotlin.
    Rgb8,
}

impl PixelFormat {
    /// Bytes per pixel for packed formats; `None` for planar I420.
    pub fn bytes_per_pixel(self) -> Option<usize> {
        match self {
            Self::I420 => None,
            Self::Rgba8 => Some(4),
            Self::Rgb8 => Some(3),
        }
    }

    /// Stable integer used by the C ABI (`core-ffi::decoder_bridge`).
    pub fn as_c_code(self) -> u32 {
        match self {
            Self::I420 => 1,
            Self::Rgba8 => 2,
            Self::Rgb8 => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb8_has_three_bytes_per_pixel_and_its_own_c_code() {
        assert_eq!(PixelFormat::Rgb8.bytes_per_pixel(), Some(3));
        assert_eq!(PixelFormat::Rgba8.bytes_per_pixel(), Some(4));
        assert_eq!(PixelFormat::I420.bytes_per_pixel(), None);
        assert_eq!(PixelFormat::Rgb8.as_c_code(), 3);
        assert_ne!(
            PixelFormat::Rgb8.as_c_code(),
            PixelFormat::Rgba8.as_c_code()
        );
    }
}
