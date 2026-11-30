# Worklog - Merge feat/q04-foot-anchor ke main + gate & durasi (2026-11-30)

Dokumen ini mencatat hasil penggabungan worktree `feat/q04-foot-anchor` ke `main`,
perbaikan yang dilakukan saat resolve konflik, hasil gate, dan **durasi tiap proses**
yang benar-benar terukur pada sesi 2026-11-30.

Repo: `D:\projects\cctv-stream` (branch `main`). Shell: PowerShell native (tanpa WSL).

## 1. Hasil merge

- Commit merge: **`16a77b1`** - `[Feat] Gabung feat/q04-foot-anchor ke main (R-P1-2 JNI decoder + Q-04 foot anchor)`.
- `local HEAD == origin/main == 16a77b1`; working tree bersih.
- `feat/rust-input-size` **tidak** di-merge: kode `set_inference_fps` (G-10) sudah identik
  di `main` (5 kemunculan sama), branch justru tertinggal (tak punya kerja q04). Merge
  hanya akan memunculkan konflik doc tanpa manfaat.
- Worktree `cctv-stream-rust` dan `cctv-stream-rust-anchor` dihapus; `git worktree list`
  kini hanya `D:/projects/cctv-stream [main]`. Branch `feat/q04-foot-anchor` dan
  `feat/rust-input-size` dihapus lokal.

## 2. Perbaikan saat resolve konflik / gate

1. **Konflik `rust-core/stream-engine/src/decode.rs` (add/add)** - dua branch sama-sama
   membuat file itu dengan isi berbeda. Diselesaikan: `main` tetap memakai kontrak Opsi B
   (`validate_rgb888_frame`, `DecodedFrameSink`, `NullFrameSink`, `MAX_*`); isi decoder
   q04 dipindah ke file baru **`decoder.rs`** (`DecodedVideoFrame` + `RustVideoDecoder`
   mock).
2. **`format.rs` rusak encoding** - tersimpan sebagai UTF-16 (BOM `FF FE`, 550 byte).
   Ditulis ulang UTF-8 tanpa BOM.
3. **`decoder.rs` ada BOM UTF-8** - ditulis ulang tanpa BOM.
4. **`lib.rs`** - ditambah `pub mod decoder;`, `pub mod format;` dan re-export
   `DecodedVideoFrame`, `RustVideoDecoder`, `PixelFormat` (sisa file tidak diubah).
5. **Clippy gagal** - `cctv_rust_decode_h265` kurang blok `# Safety` pada doc `unsafe fn`.
   Ditambahkan; clippy hijau.
6. **`cargo fmt`** - merapikan urutan modul + trailing newline, lalu di-stage ulang.
7. **UniFFI binding Kotlin hilang** - `android/app/build/generated/uniffi/...` terhapus
   sehingga `:app:compileDebugKotlin` gagal massal (`Unresolved reference 'Engine'` dll).
   Diperbaiki dengan menjalankan ulang `tools/android-build/build-rust.ps1` ->
   `core_ffi.kt` (134 KB) ter-generate.
8. **Hapus worktree anchor** - `git worktree remove` gagal "Filename too long" (path
   `build/intermediates/...` panjang). Dibersihkan via robocopy mirror purge (hanya
   artefak `build/`+`target/` yang gitignored) lalu `Remove-Item` direktori.

## 3. Hasil gate (di `main`)

| Gate | Hasil |
| --- | --- |
| `cargo test --workspace` | hijau (termasuk `decode::tests` Opsi B + `decoder::tests` mock) |
| `cargo clippy --workspace --all-targets -- -D warnings` | hijau |
| `cargo fmt --all -- --check` | hijau |
| `:app:testDebugUnitTest` + 9 modul | BUILD SUCCESSFUL |
| `:app:lintDebug` | 0 error |
| `:app:assembleDebug` | APK 149 MB |
| `:app:assembleDebugAndroidTest` | BUILD SUCCESSFUL (siap untuk perangkat) |

Belum diverifikasi: `DecoderJniTest` via `connectedDebugAndroidTest` (belum ada
device/AVD aktif).

## 4. Durasi per proses (terukur 2026-11-30)

Angka dari log yang benar-benar terukur. "BUILD SUCCESSFUL in ..." adalah ukuran Gradle
(paling akurat); `cargo test --workspace` dan `build-rust.ps1` berjalan sebagai
background session sehingga wall time-nya diberi rentang.

### Fase 1 - Merge + gate Rust

| Proses | Durasi | Sumber |
| --- | --- | --- |
| `cargo test -p stream-engine` (validasi resolve) | 8,08 s | wall time tool |
| `cargo clippy --workspace` (gagal `# Safety`) | 2,52 s | wall time tool |
| `cargo clippy --workspace` (ulang, hijau) | 2,21 s | "Finished in 2.21s" |
| `cargo check --workspace` | 6,06 s | "Finished in 6.06s" |
| `cargo test --workspace` (118+ test) | ~30-40 s | background session |
| `cargo fmt --all -- --check` | 0,95 s | wall time tool |
| `cargo fmt --all` + re-check | 1,33 s | wall time tool |
| **Subtotal** | **~52-62 s** | |

### Fase 2 - Regenerasi binding + test Kotlin

| Proses | Durasi | Sumber |
| --- | --- | --- |
| `build-rust.ps1` (cargo-ndk 3 ABI: arm64 15,33 s + armv7 15,63 s + x86_64 8,82 s + gen UniFFI) | ~40-45 s | "Finished ... in ..." tiap target |
| `:app:testDebugUnitTest` (gagal compile, binding hilang) | 27,27 s | wall time tool |
| `:app:compileDebugKotlin` (diagnosa error) | 8,25 s | wall time tool |
| `:app:testDebugUnitTest` (ulang, sukses) | 1 m 21 s | "BUILD SUCCESSFUL in 1m 21s" |
| Test 9 modul (model/network/ui/database/cameras/tables/auth/home/onboarding) | 1 m 9 s | "BUILD SUCCESSFUL in 1m 9s" |
| **Subtotal** | **~225-230 s (~3m 45s)** | |

### Fase 3 - Build APK + lint

| Proses | Durasi | Sumber |
| --- | --- | --- |
| `:app:assembleDebug :app:lintDebug` (CMake `decoder_jni` 3 ABI + lint semua modul) | 2 m 9 s | "BUILD SUCCESSFUL in 2m 9s" |
| `:app:assembleDebugAndroidTest` | 10 s | "BUILD SUCCESSFUL in 10s" |
| **Subtotal** | **~139 s (~2m 19s)** | |

### Fase 4 - Bersih-bersih worktree

| Proses | Durasi | Sumber |
| --- | --- | --- |
| `git worktree remove` (gagal "Filename too long") | 4,28 s | wall time tool |
| scan ukuran + cari path panjang | 6,89 s | wall time tool |
| robocopy mirror purge | 13,86 s | wall time tool |
| `Remove-Item` direktori kosong | 0,47 s | wall time tool |
| **Subtotal** | **~25,5 s** | |

### Total

- **~7,5-8 menit** komputasi murni (build + test + lint + Rust).
- Fase terberat: build/lint (2m 19s) dan test Kotlin (3m 45s) - wajar untuk
  Rust + NDK + Kotlin multi-modul.
- Banyak task `UP-TO-DATE`/`FROM-CACHE`; run berikutnya jauh lebih cepat.
- Untuk angka bersih dari cache, ukur ulang gate dengan `Measure-Command`.

## 5. Catatan berikutnya

- Sisa verifikasi: jalankan `DecoderJniTest` lewat `connectedDebugAndroidTest` di perangkat
  `RRCY8074D3M` (SM-A176B, API 36, arm64-v8a) untuk menutup item verifikasi terakhir.