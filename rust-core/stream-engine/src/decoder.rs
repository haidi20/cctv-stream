use openh264::decoder::Decoder as O264Decoder;
use openh264::formats::YUVSource;

use crate::decode::{validate_rgb888_frame, DecodedFrameSink};
use crate::format::PixelFormat;
use crate::frame::Frame;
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

impl DecodedVideoFrame {
    /// Wrap this frame as a pipeline [`Frame`] when it is packed RGB888.
    pub fn into_frame(
        self,
        seq: u64,
        captured_at: std::time::Duration,
    ) -> Result<Frame, StreamError> {
        if self.format != PixelFormat::Rgb8 {
            return Err(StreamError::Decode {
                detail: format!(
                    "frame is {:?}, not Rgb8; cannot feed the AI pipeline",
                    self.format
                ),
            });
        }
        validate_rgb888_frame(self.width, self.height, self.data.len())?;
        Ok(Frame::new(seq, captured_at, self.width, self.height).with_payload(self.data))
    }
}

/// Decoder implementation strategy for R-P1-2.
pub struct RustVideoDecoder {
    decoder: Option<O264Decoder>,
}

impl Default for RustVideoDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl RustVideoDecoder {
    pub fn new() -> Self {
        Self { decoder: None }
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

    fn decode_picture(
        &mut self,
        data: &[u8],
        to_rgb8: bool,
    ) -> Result<Option<DecodedVideoFrame>, StreamError> {
        if data.is_empty() {
            return Ok(None);
        }
        let decoder = self.ensure_decoder()?;
        match decoder.decode(data) {
            Ok(Some(yuv)) => {
                let width = yuv.width() as u32;
                let height = yuv.height() as u32;
                let pixels = (width as usize) * (height as usize);
                if to_rgb8 {
                    let mut rgb = vec![0u8; pixels * 3];
                    yuv.write_rgb8(&mut rgb);
                    validate_rgb888_frame(width, height, rgb.len())?;
                    Ok(Some(DecodedVideoFrame {
                        width,
                        height,
                        format: PixelFormat::Rgb8,
                        data: rgb,
                    }))
                } else {
                    let mut rgba = vec![0u8; pixels * 4];
                    yuv.write_rgba8(&mut rgba);
                    Ok(Some(DecodedVideoFrame {
                        width,
                        height,
                        format: PixelFormat::Rgba8,
                        data: rgba,
                    }))
                }
            }
            Ok(None) => Ok(None),
            Err(e) => Err(StreamError::Decode {
                detail: format!("openh264 decode failed: {e:?}"),
            }),
        }
    }

    /// Decode one H.264 access unit to RGB888 (AI pipeline format).
    pub fn decode_h264_rgb8(
        &mut self,
        data: &[u8],
    ) -> Result<Option<DecodedVideoFrame>, StreamError> {
        self.decode_picture(data, true)
    }

    /// Decode one H.264 access unit to RGBA8 (preview path).
    pub fn decode_h264(&mut self, data: &[u8]) -> Result<Option<DecodedVideoFrame>, StreamError> {
        self.decode_picture(data, false)
    }

    /// Decode one H.264 AU to RGB888 and hand it to a pipeline sink (validated).
    pub fn decode_h264_rgb8_into(
        &mut self,
        seq: u64,
        captured_at: std::time::Duration,
        data: &[u8],
        sink: &mut dyn DecodedFrameSink,
    ) -> Result<bool, StreamError> {
        let Some(frame) = self.decode_h264_rgb8(data)? else {
            return Ok(false);
        };
        let frame = match frame.into_frame(seq, captured_at) {
            Ok(frame) => frame,
            Err(error) => {
                sink.on_decode_error(&error);
                return Err(error);
            }
        };
        sink.on_frame(frame)?;
        Ok(true)
    }

    /// H.265 not supported by OpenH264; returns Decode error.
    pub fn decode_h265(&mut self, _data: &[u8]) -> Result<Option<DecodedVideoFrame>, StreamError> {
        Err(StreamError::Decode {
            detail: "H.265/HEVC decoding is not supported by OpenH264; use H.264 stream or a different decoder".to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openh264::encoder::{Encoder, EncoderConfig};
    use openh264::formats::YUVBuffer;

    fn encode_solid(width: u32, height: u32, value: u8) -> Vec<u8> {
        let rgb = vec![value; (width * height * 3) as usize];
        let api = openh264::OpenH264API::from_source();
        let mut encoder =
            Encoder::with_config(api, EncoderConfig::new(width, height)).expect("encoder");
        let mut yuv = YUVBuffer::new(width as usize, height as usize);
        yuv.read_rgb(&rgb);
        let bitstream = encoder.encode(&yuv).expect("encode").to_vec();
        assert!(!bitstream.is_empty(), "encoder produced no bytes");
        bitstream
    }

    #[test]
    fn empty_h264_returns_none() {
        let mut dec = RustVideoDecoder::new();
        assert!(dec.decode_h264(&[]).unwrap().is_none());
        assert!(dec.decode_h264_rgb8(&[]).unwrap().is_none());
    }

    #[test]
    fn h265_returns_error() {
        let mut dec = RustVideoDecoder::new();
        assert!(dec.decode_h265(&[]).is_err());
    }

    #[test]
    fn decoded_h264_is_rgb8_that_the_ai_pipeline_accepts() {
        let width = 32u32;
        let height = 32u32;
        let bitstream = encode_solid(width, height, 90);
        let mut decoder = RustVideoDecoder::new();
        let frame = decoder
            .decode_h264_rgb8(&bitstream)
            .expect("decode")
            .expect("one frame");
        assert_eq!(frame.format, PixelFormat::Rgb8);
        assert_eq!(frame.data.len(), (width * height * 3) as usize);
        validate_rgb888_frame(frame.width, frame.height, frame.data.len()).expect("AI contract");
        let pipeline = frame
            .into_frame(7, std::time::Duration::from_millis(50))
            .expect("frame");
        assert_eq!(pipeline.seq, 7);
        assert_eq!(pipeline.payload_len(), (width * height * 3) as usize);
    }

    #[test]
    fn decode_h264_rgb8_into_delivers_a_validated_frame_to_the_sink() {
        #[derive(Default)]
        struct Collect {
            frames: Vec<Frame>,
            errors: usize,
        }
        impl DecodedFrameSink for Collect {
            fn on_frame(&mut self, frame: Frame) -> Result<(), StreamError> {
                self.frames.push(frame);
                Ok(())
            }
            fn on_decode_error(&mut self, _error: &StreamError) {
                self.errors += 1;
            }
        }
        let width = 16u32;
        let height = 16u32;
        let bitstream = encode_solid(width, height, 200);
        let mut decoder = RustVideoDecoder::new();
        let mut sink = Collect::default();
        let delivered = decoder
            .decode_h264_rgb8_into(
                3,
                std::time::Duration::from_millis(20),
                &bitstream,
                &mut sink,
            )
            .expect("decode");
        assert!(delivered);
        assert_eq!(sink.frames.len(), 1);
        assert_eq!(sink.frames[0].seq, 3);
        assert_eq!(sink.errors, 0);
        let delivered = decoder
            .decode_h264_rgb8_into(4, std::time::Duration::from_millis(40), &[], &mut sink)
            .expect("empty input not error");
        assert!(!delivered);
        assert_eq!(sink.frames.len(), 1);
    }

    #[test]
    fn rgba_frame_cannot_pose_as_an_ai_frame() {
        let frame = DecodedVideoFrame {
            width: 2,
            height: 2,
            format: PixelFormat::Rgba8,
            data: vec![0u8; 16],
        };
        assert!(frame.into_frame(1, std::time::Duration::ZERO).is_err());
    }
}
