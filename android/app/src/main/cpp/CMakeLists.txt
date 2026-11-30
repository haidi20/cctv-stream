cmake_minimum_required(VERSION 3.22.1)

# R-P1-2 (B1): JNI wrapper that bridges Kotlin <-> Rust (core_ffi cdylib).
# This module builds libdecoder_jni.so (loaded in Kotlin as decoder_jni).
project(cctv_decoder_jni LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

add_library(
    decoder_jni
    SHARED
    decoder_jni.cpp
)

target_include_directories(
    decoder_jni
    PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}
)

# Link against Android logging (optional, useful for debugging).
find_library(log-lib log)
if (log-lib)
    target_link_libraries(decoder_jni ${log-lib})
endif()

# ---------------------------------------------------------------------------
# Link to Rust core_ffi (libcore_ffi.so)
# ---------------------------------------------------------------------------
# Expected build flow (see also android/app/build.gradle.kts comments):
#   1) From rust-core/ build Android cdylibs with cargo-ndk, for example:
#        cargo ndk --target aarch64-linux-android build --release
#        cargo ndk --target armeabi-v7a-linux-androideabi build --release
#        cargo ndk --target x86_64-linux-android build --release
#      (Match the ABIs listed in app/build.gradle.kts ndk.abiFilters.)
#   2) Copy outputs into Android jniLibs:
#        rust-core/target/<triple>/release/libcore_ffi.so
#          -> android/app/src/main/jniLibs/<abi>/libcore_ffi.so
#      Mapping examples:
#        aarch64-linux-android            -> arm64-v8a
#        armeabi-v7a-linux-androideabi    -> armeabi-v7a
#        x86_64-linux-android             -> x86_64
#   3) Kotlin loads System.loadLibrary("core_ffi") so the filename is libcore_ffi.so.
#
# This CMake attempts to import a prebuilt libcore_ffi.so from:
#   android/app/src/main/jniLibs/<ANDROID_ABI>/libcore_ffi.so
# (relative to this file: android/app/src/main/cpp -> ../jniLibs)
set(_CORE_FFI_JNI_LIBS_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../jniLibs")

if (ANDROID_ABI)
    set(_CORE_FFI_SO_PATH "${_CORE_FFI_JNI_LIBS_DIR}/${ANDROID_ABI}/libcore_ffi.so")
else()
    set(_CORE_FFI_SO_PATH "${_CORE_FFI_JNI_LIBS_DIR}/libcore_ffi.so")
endif()

if (EXISTS "${_CORE_FFI_SO_PATH}")
    message(STATUS "decoder_jni: found prebuilt libcore_ffi.so at ${_CORE_FFI_SO_PATH}")
    add_library(core_ffi_prebuilt SHARED IMPORTED)
    set_target_properties(core_ffi_prebuilt PROPERTIES
        IMPORTED_LOCATION "${_CORE_FFI_SO_PATH}"
    )
    target_link_libraries(decoder_jni core_ffi_prebuilt)
else()
    message(WARNING
        "decoder_jni: libcore_ffi.so not found at ${_CORE_FFI_SO_PATH}. "
        "Build will continue, but the app will fail at runtime to resolve Rust FFI symbols "
        "unless libcore_ffi.so is provided in jniLibs for the target ABI. "
        "See comments above for cargo-ndk + copy steps."
    )
endif()
