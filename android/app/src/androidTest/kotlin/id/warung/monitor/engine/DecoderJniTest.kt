package id.warung.monitor.engine

import android.graphics.Bitmap
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Proves the JNI decoder bridge (R-P1-2 B1) works on a real device/emulator.
 *
 * This is the on-device counterpart to the `clang++ -fsyntax-only` host check:
 * it loads the shipped `libcore_ffi.so` + `libdecoder_jni.so`, calls
 * [DecoderJni.decodeNative] (which resolves `cctv_rust_decode_h264` via
 * dlopen), and converts the returned RGBA frame to a Bitmap. It needs no
 * camera, no model, and no permission - just the packaged native libraries.
 *
 * Today the Rust decoder is a mock (fixed 128x96 RGBA gradient), so the frame
 * has known dimensions and format; when the real codec replaces it, assert on
 * the actual decoded size instead of the mock constants.
 */
class DecoderJniTest {

    @Test
    fun decodeNative_returns_a_rgba_frame_from_the_rust_bridge() {
        // Empty NAL: the mock decoder ignores input and returns a fixture frame.
        val result = DecoderJni.decodeNative(byteArrayOf())

        assertEquals("mock width", 128, result.width)
        assertEquals("mock height", 96, result.height)
        assertEquals("RGBA format code", DecoderJni.FORMAT_RGBA8, result.format)
        assertEquals(
            "RGBA byte count",
            result.width * result.height * 4,
            result.byteBuffer.capacity(),
        )

        val bitmap = DecoderJni.toBitmap(result)
        assertNotNull(bitmap)
        assertEquals(128, bitmap.width)
        assertEquals(96, bitmap.height)
        assertEquals(Bitmap.Config.ARGB_8888, bitmap.config)

        // The Rust mock always writes alpha=255; a sampled pixel must be opaque.
        val argb = bitmap.getPixel(0, 0)
        val alpha = (argb ushr 24) and 0xFF
        assertEquals("mock frame pixels must be opaque", 255, alpha)
        assertTrue(
            "the frame must not be a single flat colour",
            distinctColourCount(bitmap) > 1,
        )
    }

    private fun distinctColourCount(bitmap: Bitmap): Int {
        val colours = HashSet<Int>()
        // Sample a sparse grid; the gradient guarantees several distinct colours.
        var y = 0
        while (y < bitmap.height) {
            var x = 0
            while (x < bitmap.width) {
                colours.add(bitmap.getPixel(x, y))
                x += 8
            }
            y += 8
        }
        return colours.size
    }
}
