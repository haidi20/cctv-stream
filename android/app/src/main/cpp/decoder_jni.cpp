#include <jni.h>
#include <stdint.h>
#include <stdlib.h>

// Forward declaration of the Rust FFI functions produced by core-ffi cdylib.
// These are linked at runtime via dlopen or at build via CMake target_link_libraries.
extern "C" {

// Decode one H.264 / H.265 NAL unit.
// Returns: 0 = OK, <0 = error.
// out_w, out_h, out_format are set on success.
// out_buf must point to a buffer of at least width*height*4 bytes for RGBA mock.
int cctv_rust_decode_h264(const uint8_t* input, size_t input_len,
                          uint8_t* out_buf, size_t out_buf_cap,
                          uint32_t* out_w, uint32_t* out_h, uint32_t* out_format);
int cctv_rust_decode_h265(const uint8_t* input, size_t input_len,
                          uint8_t* out_buf, size_t out_buf_cap,
                          uint32_t* out_w, uint32_t* out_h, uint32_t* out_format);
}

// ---------------------------------------------------------------------------

/*
 * Class:     id_warung_monitor_engine_DecoderJni
 * Method:    decodeNative
 * Signature: ([B)Lid/warung/monitor/engine/DecoderJni;
 */
JNIEXPORT jobject JNICALL
Java_id_warung_monitor_engine_DecoderJni_decodeNative(JNIEnv *env, jobject /* this */, jbyteArray jInput) {
    // 1. Ambil bytes dari Java
    jsize len = env->GetArrayLength(jInput);
    jbyte* data = env->GetByteArrayElements(jInput, nullptr);
    if (data == nullptr) {
        return nullptr; // OutOfMemoryError already thrown
    }

    // 2. Siapkan buffer output (mock RGBA: 128x96 -> 128*96*4 = 49152 bytes)
    //    Jika nanti ingin panggil FFI Rust sebenarnya, pastikan buffer cukup besar.
    static constexpr size_t MOCK_FRAME_SIZE = 128 * 96 * 4; // RGBA
    static uint8_t out_buf[MOCK_FRAME_SIZE];

    uint32_t out_w = 128, out_h = 96, out_format = 2; // 2 = Rgba8 menurut design

    // 3. Panggil FFI Rust (mock/real). 
    //    Untuk tahap ini buffer diisi pola gradient mock agar test di Java bisa.
    //    Kode di bawah ini mengisi buffer manual; ganti dengan panggil cctv_rust_decode_h264/_h265
    //    setelah libcore_ffi.so di-link dan di-load.
    (void)data; (void)len;
    for (size_t i = 0; i < MOCK_FRAME_SIZE; i++) {
        out_buf[i] = (uint8_t)(i % 256);
    }

    // 4. Dapatkan class DecodeResult di Java.
    jclass decodeResultClass = env->FindClass(
            "id/warung/monitor/engine/DecoderJni");
    if (decodeResultClass == nullptr) {
        env->ReleaseByteArrayElements(jInput, data, JNI_ABORT);
        return nullptr;
    }

    // 5. Dapatkan constructor public DecodeResult(int width, int height, int format, java.nio.ByteBuffer buffer)
    jmethodID constructor = env->GetMethodID(decodeResultClass,
            "<init>", "(IILjava/nio/ByteBuffer;)V");
    if (constructor == nullptr) {
        env->ReleaseByteArrayElements(jInput, data, JNI_ABORT);
        return nullptr;
    }

    // 6. Buat ByteBuffer Java dari buffer output C.
    jobject javaBuffer = env->NewDirectByteBuffer(out_buf, MOCK_FRAME_SIZE);
    if (javaBuffer == nullptr) {
        env->ReleaseByteArrayElements(jInput, data, JNI_ABORT);
        return nullptr;
    }

    // 7. Bangun objek DecodeResult.
    jobject result = env->NewObject(decodeResultClass, constructor,
                                    jint(out_w), jint(out_h),
                                    jint(out_format), javaBuffer);
    if (result == nullptr) {
        env->ReleaseByteArrayElements(jInput, data, JNI_ABORT);
        return nullptr;
    }

    // 8. Bebaskan array input (tanpa menyalin kembali isinya).
    env->ReleaseByteArrayElements(jInput, data, JNI_ABORT);

    return result;
}
