use openh264::decoder::Decoder as O264Decoder;
use openh264::formats::YUVSource;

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

/// Decoder implementation strategy for R-P1-2.
pub struct RustVideoDecoder {
    _api: openh264::OpenH264API,
    decoder: Option<O264Decoder>,
}

impl Default for RustVideoDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl RustVideoDecoder {
    pub fn new() -> Self {
        // Build default API from source; the library caches decoder params per thread
        let api = openh264::OpenH264API::from_source();
        Self {
            _api: api,
            decoder: None,
        }
    }

    fn ensure_decoder(&mut self) -> Result<&mut O264Decoder, StreamError> {
        if self.decoder.is_none() {
            let decoder = O264Decoder::new(openh264::OpenH264API::from_source()).map_err(|e| {
                StreamError::Decode {
                    detail: format!("openh264 decoder init failed: {e:?}"),
                }
            })?;
            self.decoder = Some(decoder);
        }
        Ok(self.decoder.as_mut().expect("decoder initialized"))
    }

    /// Decode one H.264 access unit / NAL byte-stream chunk.
    ///
    /// Returns `Ok(None)` when the decoder needs more data (headers only, or a
    /// partial access unit). Returns `Ok(Some(frame))` with an RGBA8 frame when
    /// a picture is ready. Corrupt bitstreams yield `Err(StreamError::Decode)`.
    pub fn decode_h264(&mut self, data: &[u8]) -> Result<Option<DecodedVideoFrame>, StreamError> {
        if data.is_empty() {
            return Ok(None);
        }
        let decoder = self.ensure_decoder()?;
        match decoder.decode(data) {
            Ok(Some(yuv)) => {
                let width = yuv.width() as u32;
                let height = yuv.height() as u32;
                let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
                yuv.write_rgba8(&mut rgba);
                Ok(Some(DecodedVideoFrame {
                    width,
                    height,
                    format: PixelFormat::Rgba8,
                    data: rgba,
                }))
            }
            Ok(None) => Ok(None),
            Err(e) => Err(StreamError::Decode {
                detail: format!("openh264 decode failed: {e:?}"),
            }),
        }
    }

    /// Decode one H.265 access unit.
    ///
    /// OpenH264 does not implement HEVC decoding, so this returns a decode
    /// error. The camera must be configured to H.264 (the EZVIZ default for
    /// sub-streams); supporting HEVC needs a different decoder stack and an
    /// ADR update.
    pub fn decode_h265(&mut self, _data: &[u8]) -> Result<Option<DecodedVideoFrame>, StreamError> {
        Err(StreamError::Decode {
            detail: "H.265/HEVC decoding is not supported by OpenH264; use H.264 stream or a different decoder".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_h264_returns_none() {
        let mut dec = RustVideoDecoder::new();
        assert!(dec.decode_h264(&[]).unwrap().is_none());
    }

    #[test]
    fn h265_returns_error() {
        let mut dec = RustVideoDecoder::new();
        assert!(dec.decode_h265(&[]).is_err());
    }
}
