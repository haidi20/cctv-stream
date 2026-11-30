# R-P1-2 JNI Design: Decoder Bridge (B1: Decoder di Rust + Bridge ke ANativeWindow)

**Status**: Desain awal (draft). Ditujukan untuk diimplementasikan setelah workspace Rust siap (step 1-3 sudah selesai). Bagian Kotlin/JNI akan dibangun berdekatan dengan langkah build Android/NDK selanjutnya.

---

## 1. Filosofi & Boundary (sudah disepakadi B1)

- **Decoder di Rust** (ust-core/stream-engine): menghasilkan frame mentah DecodedVideoFrame (RGBA8/ I420) melalui API mock saat ini, nanti via FFmpeg/ codec sungguhan.
- **Bridge FFI**: Rust mengekspor fungsi extern "C" (cctv_rust_decode_h264 / cctv_rust_decode_h265) dari crate core-ffi (cdylib).
- **JNI/Kotlin**: Kotlin memanggil fungsi native ini melalui lapisan cpp wrapper (CMake), lalu mengisi ByteBuffer/Bitmap/ANativeWindow untuk divisualisasikan di UI.
- **Target awal**: H.264 dulu (1 frame sintetis mock), lalu device/emulator. H.265 jika waktu izinkan.

---

## 2. Alur Data (deskripsi langkah per langkah)

1. **Kotlin meminta decode**  
   - Fungsi Kotlin Engine.decodeFrame(byte[] nalBytes): DecodeResult memulai proses.
   - DecodeResult berisi { width: Int, height: Int, format: Int, byteBuffer: ByteBuffer }.

2. **JNI stub (C) menerima byte array**  
   - Fungsi native Java_id_warung_monitor_engine_DecoderJni_decodeNative(JNIEnv* env, jobject thiz, jbyteArray data, jobject outBuffer, jint* outW, jint* outH, jint* outFormat).
   - Langkah di dalam C:
     a. GetByteArrayElements untuk NAL input.
     b. Panggil cctv_rust_decode_h264/cctv_rust_decode_h265 dari libcore_ffi.so (FFI ke Rust cdylib).
     c. Fungsi Rust sudah mengisi out_buf (buffer hasil decode) dan out_w/out_h/out_format.
     d. SetByteBuffer menyalin data hasil decode ke outBuffer (atau AndroidBitmap jika pakai).
     e. Kembalikan kode status (OK / ERR).

3. **Kotlin terima buffer & gambar**  
   - Setelah JNI kembali, Kotlin memiliki ByteBuffer berisi frame RGBA 128x96 (atau ukuran sebenarnya dari file .h264 nanti).
   - Langkah visualisasi:
     - **Paham sederhana**: Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888) + copyPixelsFromBuffer(buffer) -> tampil di ImageView.
     - **Lanjut ke ANativeWindow**: ANativeWindow dibuat, di-lock, data disalin via ANativeWindow_lock, lalu unlockAndPost. Ini untuk preview real-time di surface.

---

## 3. File yang Dibutuhkan / Dicuangkan

| Langkah | File | Catatan |
|---------|------|---------|
| **3a. C wrapper JNI** | ndroid/app/src/main/cpp/decoder_jni.cpp | Implementasi extern "C" fn yang memanggil cctv_rust_decode_h264/_h265. Butuh extern "C" linkage dan include header Rust (core-ffi cdylib). |
| **3b. CMakeLists.txt** | ndroid/app/src/main/cpp/CMakeLists.txt (atau ndroid/app/build.gradle.kts externalNativeBuild) | Menambahkan 	arget_link_libraries ke libcore_ffi.so dan flag necessery. |
| **3c. Build.gradle.kts snippet** | ndroid/app/build.gradle.kts | externalNativeBuild { cmake { ... } }. |
| **3d. Kotlin API** | ndroid/app/src/main/kotlin/id/warung/monitor/engine/DecoderJni.kt | external fun decodeNative(data: ByteArray): DecodeResult + helper 	oBitmap() dan 	oANativeWindow(). |
| **3e. JNI registrasi** | ndroid/app/src/main/java/id/warung/monitor/engine/... (atau Kotlin System.loadLibrary("core_ffi")) | Pastikan library core_ffi (hasil cargo ndk build) di-load sebelum fungsi native dipakai. |
| **3f. Renderer minimal** | ndroid/app/src/main/kotlin/.../VideoSurface.kt (minimal) | ImageView + Bitmap untuk verifikasi frame mock muncul di UI. LATER: ANativeWindow integration. |

---

## 4. Signature JNI & FFI (Rust ? C ? Kotlin)

### 4.1 Fungsi Rust (sudah ada di core-ffi/src/decoder_bridge.rs)

`ust
// Kembali CCTV_DECODE_OK (0) atau kode err.
// out_buf wajib dimiliki Kotil sizen minimal width * height * 4 bytes untuk RGBA.
pub unsafe extern "C" fn cctv_rust_decode_h264(
    input: *const u8,
    input_len: usize,
    out_buf: *mut u8,
    out_buf_cap: usize,
    out_w: *mut u32,
    out_h: *mut u32,
    out_format: *mut u32,
) -> c_int;
`

### 4.2 Wrapper C (akan dibuat di decoder_jni.cpp)

`cpp
// Contoh isi; lengkap di file terpisah.
extern "C" JNIEXPORT jint JNICALL
Java_id_warung_monitor_engine_DecoderJni_decodeNative(
        JNIEnv* env,
        jobject /* this */,
        jbyteArray jInput,
        jobject jOutBuffer,   // ByteBuffer or AndroidBitmap
        jint* outW,
        jint* outH,
        jint* outFormat) {

    // 1. Ambil input bytes
    jsize len = env->GetArrayLength(jInput);
    jbyte* data = env->GetByteArrayElements(jInput, nullptr);
    // ... validasi ...

    // 2. Panggil Rust FFI (butuh pointer ke fungsi dan konteks decoder)
    //    Misal: cctv_rust_decode_h264(data, len, out_buffer, capacity, w, h, format);

    // 3. Isi output ke ByteBuffer/AndroidBitmap
    // ...

    return JNI_OK;
}
`

### 4.3 Kotlin API (akan dibuat)

`kotlin
data class DecodeResult(
    val width: Int,
    val height: Int,
    val format: Int, // 2 = Rgba8 menurut def Rust; 1 = I420
    val byteBuffer: ByteBuffer
)

external fun decodeNative(data: ByteArray): DecodeResult
`

---

## 5. Risiko & Mitigasi

| Risiko | Mitigasi |
|--------|----------|
| **ABI/layout buffer tidak cocok di antara Rust dan C/Kotlin** | Gunakan tipe data eksplisit (u32 lebar pasti, usize di-Rust jadi size_t di C, Int di Kotlin). Debug dengan ukuran mock tetap (128x96 RGBA). |
| **Kehilangan frame di JNI (race condition)** | FFI ini *synchronous* dan *single-thread* di awal; gunakan mutex di Rust side jika perlu, tapi untuk MVP jaga urutan call Kotlin ? JNI ? Rust tanpa concurrent panggilan. |
| **Library libcore_ffi.so nama salah di System.loadLibrary** | Pastikan nama output cdylib di Cargo.toml core-ffi tetap core-ffi (sudah ada crate-type = ["cdylib", ...]). Atau atur library name via cargo:rustc-linkage jika butuh nama lain. |
| **Emulator/device tidak dukung ABI** | Target awal arch64-linux-android (emulator modern). Jika perlu rmeabi-v7a, tambahkan target Rust rmv7-linux-androideabi dan build kedua. |
| **Konversi RGBA ? I420 + ANativeWindow** | Mulai dengan Bitmap RGBA (mudah). Tukar ke I420 + ANativeWindow ormat = AHARDWAREBUFFER_FORMAT_YCBCR_P010 setelah mock decode stabil. |

---

## 6. Checklist Setelah Desain Disetujui

- [ ] Buat file ndroid/app/src/main/cpp/decoder_jni.cpp (wrapper C).
- [ ] Perbarui ndroid/app/src/main/cpp/CMakeLists.txt (link libcore_ffi).
- [ ] Tambahkan snippet externalNativeBuild di ndroid/app/build.gradle.kts.
- [ ] Buat ndroid/app/src/main/kotlin/.../DecoderJni.kt (API external + helper Bitmap).
- [ ] Bisa build cargo ndk --target aarch64-linux-android build release dan cek output .so ke jniLibs/arm64-v8a/.
- [ ] Uji minimal: decodeNative memanggil Rust mock, Bitmap muncul di ImageView di emulator.
- [ ] Jika lancar, lanjut ke **ANativeWindow** integration (preview surface) di VideoSurface.kt.

--- 

*Desain ini dibuat untuk melangkah dari "mock decode di host" (sudah terverifikasi cargo test lolos) ke "integrasi Android native". Langkah selanjutnya butuh NDK + build Android; deskian di atas bisa langsung dijadikan checklist atau dikerjakan secara berurutan.*

---


## Implementasi update (catatan singkat)

- **Kotlin (`DecoderJni.kt`)**: `init { System.loadLibrary("core_ffi"); System.loadLibrary("decoder_jni") }` (core_ffi dulu agar dlopen di C menemukannya). `toBitmap` memvalidasi `format == FORMAT_RGBA8` lalu mengemas RGBA -> ARGB_8888. `toNativeWindow` diganti dari konstruktor `Surface(int,int)` yang tidak valid menjadi `ImageReader`-backed `Surface` (API publik yang benar) dengan TODO untuk posting pixel via ANativeWindow/MediaCodec.
- **C++ (`decoder_jni.cpp`)**: diperbaiki bug fatal — `GetMethodID` sebelumnya memakai signature `(IILjava/nio/ByteBuffer;)V` padahal `DecodeResult` punya tiga `Int` (width/height/format) + ByteBuffer, sehingga `NewObject` gagal dan `decodeNative` mengembalikan null. Sekarang `(IIILjava/nio/ByteBuffer;)V`. FFI Rust (`cctv_rust_decode_h264`) di-resolve via `dlopen`/`dlsym` dari `libcore_ffi.so`; bila simbol tersedia dipanggil (error `<0` -> `RuntimeException`), bila tidak ada memakai mock gradient lokal yang identik dengan `RustVideoDecoder::mock_rgba_frame`. `FindClass` memakai `DecoderJni$DecodeResult` (nested class) dan `NewDirectByteBuffer` memakai ukuran `w*h*4` dari hasil decode.
- **CMake (`CMakeLists.txt`)**: target `decoder_jni` (C++17) me-link `log` + `dl`; Rust `.so` tidak di-link saat build (di-resolve runtime) sehingga modul tetap build tanpa jniLibs. Komentar berisi langkah `cargo ndk` + copy ke `jniLibs/<abi>/`.
- **Gradle (`app/build.gradle.kts`)**: `externalNativeBuild { cmake { path = "src/main/cpp/CMakeLists.txt"; version = "3.22.1" } }` dipertahankan.
- **Verifikasi**: `decoder_jni.cpp` lolos `clang++ -fsyntax-only` NDK 28.2 untuk `arm64-v8a` (aarch64), `armeabi-v7a` (armv7a), dan `x86_64` (API 29). Belum diverifikasi di perangkat: butuh `libcore_ffi.so` di jniLibs + `:app:assembleDebug`.
