#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <android/log.h>
#include <dlfcn.h>

#define LOG_TAG "DecoderJni"
#define LOGW(...) __android_log_print(ANDROID_LOG_WARN, LOG_TAG, __VA_ARGS__)

// Rust FFI surface from core-ffi cdylib (libcore_ffi.so). Resolved with
// dlopen/dlsym so decoder_jni loads even before libcore_ffi.so is packaged.
// Signature matches rust-core/core-ffi/src/decoder_bridge.rs.
typedef int (*cctv_decode_fn)(const uint8_t* input, size_t input_len,
                              uint8_t* out_buf, size_t out_buf_cap,
                              uint32_t* out_w, uint32_t* out_h, uint32_t* out_format);

namespace {
constexpr size_t kMockW = 128;
constexpr size_t kMockH = 96;
constexpr size_t kMockFrameSize = kMockW * kMockH * 4;

bool g_resolved = false;
void* g_lib = nullptr;
cctv_decode_fn g_decode_h264 = nullptr;
cctv_decode_fn g_decode_h265 = nullptr;

void resolve_ffi() {
    if (g_resolved) return;
    g_resolved = true;
    g_lib = dlopen("libcore_ffi.so", RTLD_NOW | RTLD_LOCAL);
    if (g_lib == nullptr) {
        LOGW("libcore_ffi.so not loadable; using local mock frame");
        return;
    }
    g_decode_h264 = reinterpret_cast<cctv_decode_fn>(dlsym(g_lib, "cctv_rust_decode_h264"));
    g_decode_h265 = reinterpret_cast<cctv_decode_fn>(dlsym(g_lib, "cctv_rust_decode_h265"));
    if (g_decode_h264 == nullptr) {
        LOGW("Rust decode symbols missing; using local mock frame");
    }
}

// Structured RGBA gradient matching RustVideoDecoder::mock_rgba_frame.
void fill_mock_frame(uint8_t* out_buf) {
    const uint32_t width = static_cast<uint32_t>(kMockW);
    const uint32_t height = static_cast<uint32_t>(kMockH);
    const uint32_t denom_x = width > 1 ? width - 1 : 1;
    const uint32_t denom_y = height > 1 ? height - 1 : 1;
    const uint32_t denom_xy = (width + height) > 2 ? (width + height) - 2 : 1;
    size_t i = 0;
    for (uint32_t y = 0; y < height; ++y) {
        for (uint32_t x = 0; x < width; ++x) {
            out_buf[i++] = static_cast<uint8_t>((x * 255) / denom_x);
            out_buf[i++] = static_cast<uint8_t>((y * 255) / denom_y);
            out_buf[i++] = static_cast<uint8_t>(((x + y) * 128) / denom_xy);
            out_buf[i++] = static_cast<uint8_t>(255);
        }
    }
}

void throw_runtime(JNIEnv* env, const char* message) {
    jclass ex = env->FindClass("java/lang/RuntimeException");
    if (ex != nullptr) {
        env->ThrowNew(ex, message);
    }
}
} // namespace

extern "C" JNIEXPORT jobject JNICALL
Java_id_warung_monitor_engine_DecoderJni_decodeNative(JNIEnv* env, jobject, jbyteArray jInput) {
    if (jInput == nullptr) {
        throw_runtime(env, "decodeNative: input bytes are null");
        return nullptr;
    }
    jsize len = env->GetArrayLength(jInput);
    jbyte* data = env->GetByteArrayElements(jInput, nullptr);
    if (data == nullptr) {
        return nullptr; // OutOfMemoryError pending
    }

    static uint8_t out_buf[kMockFrameSize];
    uint32_t out_w = static_cast<uint32_t>(kMockW);
    uint32_t out_h = static_cast<uint32_t>(kMockH);
    uint32_t out_format = 2; // 2 = Rgba8 (PixelFormat::Rgba8)

    resolve_ffi();
    bool decoded = false;
    if (g_decode_h264 != nullptr) {
        int rc = g_decode_h264(reinterpret_cast<const uint8_t*>(data), static_cast<size_t>(len),
                               out_buf, kMockFrameSize, &out_w, &out_h, &out_format);
        if (rc == 0) {
            decoded = true;
        } else {
            env->ReleaseByteArrayElements(jInput, data, JNI_ABORT);
            char msg[128];
            snprintf(msg, sizeof(msg), "decodeNative: Rust decode failed (code %d)", rc);
            throw_runtime(env, msg);
            return nullptr;
        }
    }
    if (!decoded) {
        if (out_w * out_h * 4 > kMockFrameSize) {
            out_w = static_cast<uint32_t>(kMockW);
            out_h = static_cast<uint32_t>(kMockH);
        }
        fill_mock_frame(out_buf);
        out_format = 2;
    }
    env->ReleaseByteArrayElements(jInput, data, JNI_ABORT);

    const jsize frameBytes = static_cast<jsize>(out_w * out_h * 4);

    jclass decodeResultClass = env->FindClass("id/warung/monitor/engine/DecoderJni$DecodeResult");
    if (decodeResultClass == nullptr) {
        return nullptr; // ClassNotFoundError pending
    }
    // DecodeResult(int width, int height, int format, ByteBuffer) -> (IIILjava/nio/ByteBuffer;)V
    jmethodID constructor = env->GetMethodID(decodeResultClass, "<init>", "(IIILjava/nio/ByteBuffer;)V");
    if (constructor == nullptr) {
        return nullptr;
    }
    jobject javaBuffer = env->NewDirectByteBuffer(out_buf, frameBytes);
    if (javaBuffer == nullptr) {
        return nullptr;
    }
    jobject result = env->NewObject(decodeResultClass, constructor,
                                    static_cast<jint>(out_w), static_cast<jint>(out_h),
                                    static_cast<jint>(out_format), javaBuffer);
    return result;
}
