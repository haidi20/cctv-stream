package id.warung.monitor.engine

import android.graphics.Bitmap
import android.media.ImageReader

/**
 * JNI bridge for Rust-side video decoder (R-P1-2 B1).
 *
 * Decodes H.264/H.265 NAL bytes via the Rust mock/real decoder and returns a
 * [DecodeResult] containing width, height, format, and a [java.nio.ByteBuffer]
 * with the frame pixels (RGBA order, matching [PixelFormat.Rgba8]).
 *
 * The native side (decoder_jni.cpp) resolves `cctv_rust_decode_h264`/`_h265`
 * from libcore_ffi.so with dlopen; when the symbol is absent it returns a local
 * structured mock frame, so this class is usable before the Rust .so is packaged.
 */
object DecoderJni {

    init {
        // Load the Rust cdylib first (so dlopen in decoder_jni finds it already
        // mapped), then the JNI wrapper. Both must be present in jniLibs; if
        // core_ffi is missing, loadLibrary throws here and callers see it early.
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
        val byteBuffer: java.nio.ByteBuffer,
    )

    /**
     * Decode a single H.264 or H.265 NAL unit.
     *
     * @param nalBytes raw NAL unit bytes (start code included if applicable)
     * @return [DecodeResult] with frame dimensions and pixel buffer. Throws
     *   [RuntimeException] if the native decoder reports an error.
     */
    external fun decodeNative(nalBytes: ByteArray): DecodeResult

    /**
     * Convert a decoded frame to an ARGB_8888 [Bitmap] for verification/preview.
     *
     * The decoder emits RGBA bytes; this packs them into Android's ARGB_8888
     * (`(a<<24)|(r<<16)|(g<<8)|b`). Only [Rgba8] (format 2) is supported; other
     * formats throw so a planar frame is never silently misread as RGBA.
     */
    @JvmStatic
    fun toBitmap(result: DecodeResult): Bitmap {
        require(result.format == FORMAT_RGBA8) {
            "toBitmap expects Rgba8 (format=2), got format=${result.format}"
        }
        val w = result.width
        val h = result.height
        val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val pixels = IntArray(w * h)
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
     * Minimal, valid public-API surface for future ANativeWindow rendering.
     *
     * An ImageReader-backed [android.view.Surface] is the supported way to get a
     * real producer surface on modern Android; posting raw pixels through it is
     * the caller's job (see TODO). This replaces the invalid `Surface(int,int)`
     * constructor and is only a hook for step 6 of R-P1-2.
     *
     * TODO: wire decoded RGBA into the ImageReader via a native
     * ANativeWindow_lock/copy/unlockAndPost path (or MediaCodec) before using
     * this for live preview. Today it just hands back a sized surface.
     */
    @JvmStatic
    fun toNativeWindow(result: DecodeResult): android.view.Surface {
        val reader = ImageReader.newInstance(
            result.width,
            result.height,
            android.graphics.PixelFormat.RGBA_8888,
            2,
        )
        return reader.surface
    }

    /** Pixel format value emitted by the decoder for RGBA frames. */
    const val FORMAT_RGBA8: Int = 2

    /** Pixel format value emitted by the decoder for planar I420 frames. */
    const val FORMAT_I420: Int = 1
}
