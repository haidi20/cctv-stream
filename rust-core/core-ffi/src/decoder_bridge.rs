use std::ffi::c_int;
use std::sync::{Mutex, OnceLock};

use stream_engine::{PixelFormat, RustVideoDecoder};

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

/// Decode one H.264 chunk using the Rust mock decoder (R-P1-2 step 2a/3 scaffold).
///
/// # Safety
/// - input must be valid for reads of input_len bytes if input_len > 0.
/// - out_buf must be valid for writes of out_buf_cap bytes.
/// - out_w, out_h, out_format must be non-null writable pointers when provided.
///
/// out_format is set to a stable integer: 0 = unknown, 1 = I420, 2 = Rgba8 (matches PixelFormat order).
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
    let guard = match decoder().lock() {
        Ok(g) => g,
        Err(_) => return CCTV_DECODE_ERR_LOCK,
    };
    let mut dec = guard;
    let frame = match dec.decode_h264(input_slice) {
        Ok(Some(f)) => f,
        Ok(None) => return CCTV_DECODE_ERR_DECODE,
        Err(_) => return CCTV_DECODE_ERR_DECODE,
    };
    if frame.data.len() > out_buf_cap {
        return CCTV_DECODE_ERR_BUFFER_TOO_SMALL;
    }
    // SAFETY: caller guarantees out_buf is valid for out_buf_cap bytes and we checked length.
    unsafe {
        std::ptr::copy_nonoverlapping(frame.data.as_ptr(), out_buf, frame.data.len());
        *out_w = frame.width;
        *out_h = frame.height;
        *out_format = match frame.format {
            PixelFormat::I420 => 1,
            PixelFormat::Rgba8 => 2,
        };
    }
    CCTV_DECODE_OK
}

/// Same as [cctv_rust_decode_h264] but for H.265 (mock path currently identical).
///
/// # Safety
/// - input must be valid for reads of input_len bytes if input_len > 0.
/// - out_buf must be valid for writes of out_buf_cap bytes.
/// - out_w, out_h, out_format must be non-null writable pointers.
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
    if out_buf.is_null() || out_w.is_null() || out_h.is_null() || out_format.is_null() {
        return CCTV_DECODE_ERR_NULL_PTR;
    }
    if input_len > 0 && input.is_null() {
        return CCTV_DECODE_ERR_NULL_PTR;
    }
    let input_slice = if input_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(input, input_len) }
    };
    let guard = match decoder().lock() {
        Ok(g) => g,
        Err(_) => return CCTV_DECODE_ERR_LOCK,
    };
    let mut dec = guard;
    let frame = match dec.decode_h265(input_slice) {
        Ok(Some(f)) => f,
        Ok(None) => return CCTV_DECODE_ERR_DECODE,
        Err(_) => return CCTV_DECODE_ERR_DECODE,
    };
    if frame.data.len() > out_buf_cap {
        return CCTV_DECODE_ERR_BUFFER_TOO_SMALL;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(frame.data.as_ptr(), out_buf, frame.data.len());
        *out_w = frame.width;
        *out_h = frame.height;
        *out_format = match frame.format {
            PixelFormat::I420 => 1,
            PixelFormat::Rgba8 => 2,
        };
    }
    CCTV_DECODE_OK
}
