//! Decoder pipeline contracts for Opsi B (Rust penuh).
//!
//! # Kontrak frame (wajib sebelum implementasi penuh)
//!
//! - Format frame (AI): `Frame.payload` adalah RGB888, row-major, `Arc<[u8]>`.
//!   Panjang wajib = `width * height * 3` (divalidasi lewat `validate_rgb888_frame`).
//! - Ownership buffer: disalin/di-wrap ke `Arc<[u8]>` untuk berbagi aman ke AI dan log; tidak ada
//!   pinjaman lintas thread tanpa salinan eksplisit.
//! - Ukuran maksimum: `width <= 3840`, `height <= 2160`, dan `width*height*3 <= 24 MiB` (guard rail
//!   host). Decoder perangkat boleh lebih ketat tetapi tidak boleh lebih longgar tanpa ADR baru.
//! - Kebijakan frame terbaru: untuk deteksi, hanya frame terbaru yang dipakai (drop/sampler di
//!   `FrameSampler` / lapisan FFI). Decoder tidak boleh mengantre tak terbatas; jika downstream lambat,
//!   frame lama dibuang.
//! - Threading: decoder berjalan di thread/worker decoder (bukan thread UI). Pemanggil FFI tidak
//!   memegang lock saat callback berat. `Frame` dikirim melalui channel/sink yang thread-safe.
//! - Urutan lifecycle (target): `start` (RTSP/session) -> attach `Surface`/`ANativeWindow` (opsional
//!   untuk preview) -> feed access unit -> detach sebelum `stop` -> `stop` menutup decoder dan session.
//!   Rotasi/background/layar mati diatur di Kotlin + native lifecycle (detach/stop sesuai aturan Android).
//!
//! # Catatan Android
//!
//! Jembatan `ANativeWindow` dan codec hardware (MediaCodec/NdkMediaCodec atau solusi lain) diimplementasikan
//! pada fase implementasi; modul ini mendefinisikan kontrak agar logika bisa diuji di host dengan mock.

use crate::error::StreamError;
use crate::frame::Frame;

/// Hard upper bound on frame dimensions for host safety (Opsi B contract).
pub const MAX_FRAME_WIDTH: u32 = 3840;
pub const MAX_FRAME_HEIGHT: u32 = 2160;
/// Maximum RGB888 payload bytes (24 MiB).
pub const MAX_FRAME_BYTES: usize = 24 * 1024 * 1024;

/// Validates dimensions and RGB888 byte length for a decoded frame payload.
pub fn validate_rgb888_frame(
    width: u32,
    height: u32,
    payload_len: usize,
) -> Result<(), StreamError> {
    if width == 0 || height == 0 {
        return Err(StreamError::Decode {
            detail: "frame width/height must be non-zero".to_string(),
        });
    }
    if width > MAX_FRAME_WIDTH || height > MAX_FRAME_HEIGHT {
        return Err(StreamError::Decode {
            detail: format!(
                "frame {}x{} exceeds maximum {}x{}",
                width, height, MAX_FRAME_WIDTH, MAX_FRAME_HEIGHT
            ),
        });
    }
    let expected = (width as u64)
        .checked_mul(height as u64)
        .and_then(|p| p.checked_mul(3))
        .ok_or_else(|| StreamError::Decode {
            detail: "frame size overflow".to_string(),
        })?;
    let expected_usize = usize::try_from(expected).map_err(|_| StreamError::Decode {
        detail: "frame size exceeds addressable memory".to_string(),
    })?;
    if expected_usize > MAX_FRAME_BYTES {
        return Err(StreamError::Decode {
            detail: format!(
                "frame payload {} bytes exceeds maximum {} bytes",
                expected_usize, MAX_FRAME_BYTES
            ),
        });
    }
    if payload_len != expected_usize {
        return Err(StreamError::Decode {
            detail: format!(
                "expected {} RGB888 bytes, got {}",
                expected_usize, payload_len
            ),
        });
    }
    Ok(())
}

/// Host-testable sink that receives decoded RGB frames for the AI path.
///
/// Implementations must be thread-safe enough for the decoder thread to call
/// `on_frame` (or document otherwise). For tests, use an in-memory sink.
pub trait DecodedFrameSink: Send {
    /// Deliver one decoded RGB888 frame. Called from the decoder/ingest thread.
    fn on_frame(&mut self, frame: Frame) -> Result<(), StreamError>;
    /// Notify that the decoder lost sync or the stream ended; semantics are implementation-defined.
    fn on_eos(&mut self) {}
    /// Notify of a recoverable decode error (frame dropped).
    fn on_decode_error(&mut self, _error: &StreamError) {}
}

/// No-op sink for tests that only care about driving the decoder.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullFrameSink;

impl DecodedFrameSink for NullFrameSink {
    fn on_frame(&mut self, _frame: Frame) -> Result<(), StreamError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn valid_rgb888_frame_is_accepted() {
        validate_rgb888_frame(2, 2, 12).expect("2x2 RGB888 = 12 bytes");
    }

    #[test]
    fn wrong_payload_length_is_rejected() {
        assert!(validate_rgb888_frame(2, 2, 11).is_err());
    }

    #[test]
    fn zero_dimensions_are_rejected() {
        assert!(validate_rgb888_frame(0, 2, 0).is_err());
        assert!(validate_rgb888_frame(2, 0, 0).is_err());
    }

    #[test]
    fn oversized_dimensions_are_rejected_before_allocating() {
        assert!(validate_rgb888_frame(MAX_FRAME_WIDTH + 1, 1, 0).is_err());
        assert!(validate_rgb888_frame(1, MAX_FRAME_HEIGHT + 1, 0).is_err());
    }

    #[test]
    fn null_sink_accepts_a_frame() {
        let mut sink = NullFrameSink;
        let frame = Frame::new(1, Duration::from_secs(1), 2, 2)
            .with_payload(Arc::<[u8]>::from(vec![0u8; 12]));
        sink.on_frame(frame).expect("null sink never rejects");
    }
}
