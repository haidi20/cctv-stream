/// Pixel formats produced by the Rust-side decoder (B1 scaffold).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    /// Planar YUV 4:2:0 (common output before conversion/bridge).
    I420,
    /// Packed RGBA8, 4 bytes per pixel.
    Rgba8,
}
