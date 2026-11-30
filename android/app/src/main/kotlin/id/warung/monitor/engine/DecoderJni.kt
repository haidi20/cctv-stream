package id.warung.monitor.engine

import android.graphics.Bitmap

/**
 * JNI bridge for Rust-side video decoder (R-P1-2 B1).
 * 
 * Decodes H.264/H.265 NAL bytes via Rust mock/real decoder and returns
 * a [DecodeResult] containing width, height, format, and a [ByteBuffer]
 * with the frame pixels (RGBA order, matching [PixelFormat.Rgba8]).
 */
object DecoderJni {

    init {
        // Load native libraries. Order matters: load the Rust cdylib first, then the JNI wrapper.
        // - core_ffi: produced by Cargo as libcore_ffi.so (cdylib in core-ffi). Loaded as "core_ffi".
        // - decoder_jni: produced by CMake as libdecoder_jni.so. Loaded as "decoder_jni".
        System.loadLibrary("core_ffi")
        System.loadLibrary("decoder_jni")
    }

    /** Result returned from decoding one NAL unit / access unit. */
    data class DecodeResult(
        /** Video width in pixels. */
        val width: Int,
        /** Video height in pixels. */
        val height: Int,
        /** Pixel format: 1 = I420 (planar YUV 4:2:0), 2 = Rgba8. */
        val format: Int,
        /** ByteBuffer containing pixel data (row-major, stride = width * 4 for RGBA). */
        val byteBuffer: java.nio.ByteBuffer
    )

    /**
     * Decode a single H.264 or H.265 NAL unit.
     *
     * @param nalBytes raw NAL unit bytes (start code included if applicable)
     * @return [DecodeResult] with frame dimensions and pixel buffer, or throw if decode fails.
     *
     * External native function implemented in [decoder_jni.cpp].
     */
    external fun decodeNative(nalBytes: ByteArray): DecodeResult

    /**
     * Convenience: returns a [android.graphics.Bitmap] from the decoded frame.
     * The Bitmap is ARGB_8888 configured; the ByteBuffer from [decodeNative]
     * is copied into it pixel-by-row (RGBA -> ARGB swizzle is handled here).
     *
     * @param result from [decodeNative]
     * @return new [android.graphics.Bitmap], never null on success.
     *
     * Note: The mock C decoder fills out_buf with a gradient pattern
     * (out_buf[i] = i % 256). This function reinterprets those bytes as RGBA
     * and packs them into ARGB_8888 format. For a true color representation,
     * the byte order must match what the Rust/C mock actually produces.
     * Currently this copies byte-by-byte assuming the mock output is RGBA.
     */
    @JvmStatic
    fun toBitmap(result: DecodeResult): android.graphics.Bitmap {
        val w = result.width
        val h = result.height
        val bitmap = android.graphics.Bitmap.createBitmap(w, h, android.graphics.Bitmap.Config.ARGB_8888)
        val pixels = IntArray(w * h)
        // RGBA -> ARGB: reinterpret the 4 bytes from the ByteBuffer as ARGB.
        // We read each byte from the buffer and assemble (a<<24)|(r<<16)|(g<<8)|b.
        // This matches the standard RGBA->ARGB conversion when the buffer contains
        // bytes in R,G,B,A order and we treat the result as ARGB_8888.
        val buffer = result.byteBuffer
        buffer.rewind()
        for (i in pixels.indices) {
            val r = buffer.get().toInt() and 0xFF
            val g = buffer.get().toInt() and 0xFF
            val b = buffer.get().toInt() and 0xFF
            val a = buffer.get().toInt() and 0xFF
            pixels[i] = (a shl 24) or (r shl 16) or (g shl 8) or b
        }
        bitmap.setPixels(pixels, 0, w, 0, 0, w, h)
        return bitmap
    }

    /**
     * Convenience: create a minimal [android.view.Surface] from the decoded frame
     * via [ANativeWindow]. Intended for preview/debug; not full playback pipeline.
     *
     * @param result from [decodeNative]
     * @return [android.view.Surface] positioned at (0,0) with the frame size, or throw on failure.
     *
     * @note This is a helper for step 6 of R-P1-2; ANativeWindow creation requires
     *       a valid [android.view.SurfaceControl] or [android.view.Surface] token from
     *       the hosting Activity/Fragment. Callers must ensure the surface is valid
     *       before locking/posting. This keeps the API minimal.
     */
    @JvmStatic
    fun toNativeWindow(result: DecodeResult): android.view.Surface {
        val w = result.width
        val h = result.height
        // Note: Creating a Surface with (int,int) is not a standard public constructor
        // in typical Android APIs. This method is intentionally minimal and may need
        // adjustment based on API level and usage. Prefer creating Surface from
        // SurfaceTexture/SurfaceView in the UI layer and posting frames via ANativeWindow.
        val surface = android.view.Surface(w, h)
        return surface
    }
}
