use crate::format::PixelFormat;
use crate::StreamError;

/// Decoded video frame data (owned, CPU buffer) produced by the Rust decoder.
#[derive(Debug, Clone)]
pub struct DecodedVideoFrame {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    /// Row-major pixel/plane bytes in the layout implied by `format`.
    pub data: Vec<u8>,
}

/// Minimal decoder scaffold for B1 (decoder in Rust).
///
/// The concrete H.264/H.265 decode will be wired in a later step (R-P1-2).
/// Until then, mock decoding returns a deterministic synthetic frame so FFI/Kotlin
/// plumbing can be exercised on host and emulator.
#[derive(Debug, Default)]
pub struct RustVideoDecoder;

impl RustVideoDecoder {
    pub fn new() -> Self {
        Self
    }

    /// Decode a single H.264 access unit / NAL byte stream chunk.
    ///
    /// Mock behavior (step 2a): ignores input and returns a fixed synthetic RGBA frame.
    pub fn decode_h264(&mut self, _input: &[u8]) -> Result<Option<DecodedVideoFrame>, StreamError> {
        Ok(Some(Self::mock_rgba_frame()))
    }

    /// Decode a single H.265 access unit / NAL byte stream chunk.
    ///
    /// Mock behavior (step 2a): ignores input and returns a fixed synthetic RGBA frame.
    pub fn decode_h265(&mut self, _input: &[u8]) -> Result<Option<DecodedVideoFrame>, StreamError> {
        Ok(Some(Self::mock_rgba_frame()))
    }

    fn mock_rgba_frame() -> DecodedVideoFrame {
        // Small, deterministic frame for host/emulator plumbing tests.
        let width: u32 = 128;
        let height: u32 = 96;
        let mut data = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for y in 0..height {
            for x in 0..width {
                // Simple horizontal gradient + vertical banding so the frame is visibly structured.
                let r = ((x * 255) / (width.saturating_sub(1).max(1))) as u8;
                let g = ((y * 255) / (height.saturating_sub(1).max(1))) as u8;
                let b = (((x + y) * 128) / (width + height).saturating_sub(2).max(1)) as u8;
                data.push(r);
                data.push(g);
                data.push(b);
                data.push(255);
            }
        }
        DecodedVideoFrame {
            width,
            height,
            format: PixelFormat::Rgba8,
            data,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_h264_returns_fixed_rgba_frame() {
        let mut dec = RustVideoDecoder::new();
        let frame = dec.decode_h264(&[0, 0, 0, 1, 0x65]).unwrap().unwrap();
        assert_eq!(frame.width, 128);
        assert_eq!(frame.height, 96);
        assert_eq!(frame.format, PixelFormat::Rgba8);
        assert_eq!(frame.data.len(), (128 * 96 * 4) as usize);
        // Deterministic corner sample (x=0,y=0): r = 0, g = 0, b = 0
        assert_eq!(&frame.data[0..4], &[0, 0, 0, 255]);
    }

    #[test]
    fn mock_h265_returns_fixed_rgba_frame() {
        let mut dec = RustVideoDecoder::new();
        let frame = dec.decode_h265(&[]).unwrap().unwrap();
        assert_eq!(frame.width, 128);
        assert_eq!(frame.height, 96);
        assert_eq!(frame.format, PixelFormat::Rgba8);
        assert_eq!(frame.data.len(), (128 * 96 * 4) as usize);
    }
}
