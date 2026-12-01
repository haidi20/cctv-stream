use std::ffi::c_int;
use std::sync::{Mutex, OnceLock};

use stream_engine::RustVideoDecoder;

static DECODER: OnceLock<Mutex<RustVideoDecoder>> = OnceLock::new();

fn decoder() -> &'static Mutex<RustVideoDecoder> {
    DECODER.get_or_init(|| Mutex::new(RustVideoDecoder::new()))
}

/// Result codes for C ABI decoder functions.
pub const CCTV_DECODE_OK: c_int = 0;
pub const CCTV_DECODE_ERR_NULL_PTR: c_int = -1;
pub const CCTV_DECODE_ERR_BUFFER_TOO_SMALL: c_int = -2;
pub const CCTV_DECODE_ERR_DECODE: c_int = -3;
pub const CCTV_DECODE_ERR_LOCK: c_int = -4;

/// Decode one H.264 chunk using the Rust OpenH264 decoder (R-P1-2).
///
/// # Safety
///
/// - `input` must be valid for reads of `input_len` bytes when `input_len > 0`.
/// - `out_buf` must be valid for writes of `out_buf_cap` bytes.
/// - `out_w`, `out_h`, and `out_format` must be non-null writable pointers.
///
/// `out_format` is the stable integer from [`PixelFormat::as_c_code`]:
/// 1 = I420, 2 = Rgba8, 3 = Rgb8.
#[no_mangle]
pub unsafe extern "C" fn cctv_rust_decode_h264(
    input: *const u8,
    input_len: usize,
    out_buf: *mut u8,
    out_buf_cap: usize,
    out_w: *mut u32,
    out_h: *mut u32,
    out_format: *mut u32,
) -> c_int {
    decode_with(
        input,
        input_len,
        out_buf,
        out_buf_cap,
        out_w,
        out_h,
        out_format,
        |dec, data| dec.decode_h264(data),
    )
}

/// Same as [`cctv_rust_decode_h264`] but for H.265. OpenH264 cannot decode
/// HEVC yet, so this reports a decode error until a HEVC stack lands.
///
/// # Safety
///
/// Same contract as [`cctv_rust_decode_h264`].
#[no_mangle]
pub unsafe extern "C" fn cctv_rust_decode_h265(
    input: *const u8,
    input_len: usize,
    out_buf: *mut u8,
    out_buf_cap: usize,
    out_w: *mut u32,
    out_h: *mut u32,
    out_format: *mut u32,
) -> c_int {
    decode_with(
        input,
        input_len,
        out_buf,
        out_buf_cap,
        out_w,
        out_h,
        out_format,
        |dec, data| dec.decode_h265(data),
    )
}

/// Same as [`cctv_rust_decode_h264`] but decodes to RGB888 (AI pipeline format).
///
/// # Safety
///
/// - `input` must be valid for reads of `input_len` bytes when `input_len > 0`.
/// - `out_buf` must be valid for writes of `out_buf_cap` bytes.
/// - `out_w`, `out_h`, and `out_format` must be non-null writable pointers.
///
/// `out_format` is the stable integer from [`PixelFormat::as_c_code`]: 3 = Rgb8.
#[no_mangle]
pub unsafe extern "C" fn cctv_rust_decode_h264_rgb8(
    input: *const u8,
    input_len: usize,
    out_buf: *mut u8,
    out_buf_cap: usize,
    out_w: *mut u32,
    out_h: *mut u32,
    out_format: *mut u32,
) -> c_int {
    decode_with(
        input,
        input_len,
        out_buf,
        out_buf_cap,
        out_w,
        out_h,
        out_format,
        |dec, data| dec.decode_h264_rgb8(data),
    )
}

#[allow(clippy::too_many_arguments)]
unsafe fn decode_with<F>(
    input: *const u8,
    input_len: usize,
    out_buf: *mut u8,
    out_buf_cap: usize,
    out_w: *mut u32,
    out_h: *mut u32,
    out_format: *mut u32,
    decode: F,
) -> c_int
where
    F: FnOnce(
        &mut RustVideoDecoder,
        &[u8],
    ) -> Result<Option<stream_engine::DecodedVideoFrame>, stream_engine::StreamError>,
{
    if out_buf.is_null() || out_w.is_null() || out_h.is_null() || out_format.is_null() {
        return CCTV_DECODE_ERR_NULL_PTR;
    }
    if input_len > 0 && input.is_null() {
        return CCTV_DECODE_ERR_NULL_PTR;
    }
    let input_slice = if input_len == 0 {
        &[][..]
    } else {
        // SAFETY: caller guarantees validity for input_len bytes.
        unsafe { std::slice::from_raw_parts(input, input_len) }
    };
    let mut guard = match decoder().lock() {
        Ok(g) => g,
        Err(_) => return CCTV_DECODE_ERR_LOCK,
    };
    let frame = match decode(&mut guard, input_slice) {
        Ok(Some(f)) => f,
        Ok(None) | Err(_) => return CCTV_DECODE_ERR_DECODE,
    };
    if frame.data.len() > out_buf_cap {
        return CCTV_DECODE_ERR_BUFFER_TOO_SMALL;
    }
    // SAFETY: caller guarantees out_buf is valid for out_buf_cap bytes and the
    // length was checked above.
    unsafe {
        std::ptr::copy_nonoverlapping(frame.data.as_ptr(), out_buf, frame.data.len());
        *out_w = frame.width;
        *out_h = frame.height;
        *out_format = frame.format.as_c_code();
    }
    CCTV_DECODE_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeroed_buffers_are_rejected_without_a_pointer() {
        let rc = unsafe {
            cctv_rust_decode_h264(
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, CCTV_DECODE_ERR_NULL_PTR);
    }

    #[test]
    fn h265_reports_a_decode_error_instead_of_a_frame() {
        let mut out = [0u8; 64];
        let mut w = 0u32;
        let mut h = 0u32;
        let mut fmt = 0u32;
        let rc = unsafe {
            cctv_rust_decode_h265(
                std::ptr::null(),
                0,
                out.as_mut_ptr(),
                out.len(),
                &mut w,
                &mut h,
                &mut fmt,
            )
        };
        assert_eq!(rc, CCTV_DECODE_ERR_DECODE);
    }
    #[test]
    fn rgb8_decoder_rejects_null_pointers_like_the_rgba_path() {
        let rc = unsafe {
            cctv_rust_decode_h264_rgb8(
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, CCTV_DECODE_ERR_NULL_PTR);
    }

    #[test]
    fn a_valid_rgb8_request_without_data_reports_a_decode_error() {
        let mut out = [0u8; 16];
        let mut w = 0u32;
        let mut h = 0u32;
        let mut fmt = 0u32;
        let rc = unsafe {
            cctv_rust_decode_h264_rgb8(
                std::ptr::null(),
                0,
                out.as_mut_ptr(),
                out.len(),
                &mut w,
                &mut h,
                &mut fmt,
            )
        };
        // Empty input produces no frame; the C ABI reports it as a decode error
        // so a caller never mistakes a zero-filled buffer for a real picture.
        assert_eq!(rc, CCTV_DECODE_ERR_DECODE);
    }
}
