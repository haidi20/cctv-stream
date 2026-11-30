cmake_minimum_required(VERSION 3.22.1)

# R-P1-2 (B1): JNI wrapper bridging Kotlin <-> Rust (core_ffi cdylib).
# Builds libdecoder_jni.so (loaded in Kotlin as "decoder_jni"). The bridge
# resolves cctv_rust_decode_h264/_h265 from libcore_ffi.so at runtime via
# dlopen/dlsym, so this module compiles and loads even before the Rust .so is
# packaged; without it the bridge falls back to a local structured mock frame.
project(cctv_decoder_jni LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(decoder_jni SHARED decoder_jni.cpp)

target_include_directories(decoder_jni PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})

# liblog for __android_log_print, libdl for dlopen/dlsym (both are NDK system libs).
target_link_libraries(decoder_jni log dl)

# ---------------------------------------------------------------------------
# Rust core_ffi (libcore_ffi.so) packaging notes
# ---------------------------------------------------------------------------
# The Rust cdylib is NOT linked at build time; it is resolved at runtime with
# dlopen("libcore_ffi.so"). To get the real Rust mock decoder in the APK:
#   1) From rust-core/ build Android cdylibs with cargo-ndk, e.g.:
#        cargo ndk --target aarch64-linux-android build --release
#        cargo ndk --target armeabi-v7a-linux-androideabi build --release
#        cargo ndk --target x86_64-linux-android build --release
#   2) Copy into jniLibs so Gradle packages them per ABI:
#        rust-core/target/<triple>/release/libcore_ffi.so
#          -> android/app/src/main/jniLibs/<abi>/libcore_ffi.so
#      (aarch64-linux-android -> arm64-v8a, armeabi-v7a-linux-androideabi ->
#       armeabi-v7a, x86_64-linux-android -> x86_64).
#   3) Kotlin calls System.loadLibrary("core_ffi") before "decoder_jni".
# If jniLibs is absent the bridge still builds and returns the local mock.
