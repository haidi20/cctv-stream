# TODO Kotlin/Android (lanjutan) — terurut P0 → P2

Dokumen ini adalah **checklist eksekusi sisi Kotlin/CMake/Gradle/UI** yang masih terbuka, diambil dari `docs/detection-quality-todo.md`, `docs/add-feature-checklist.md`, dan catatan lintas `docs/status.md`. Fokus: **tidak** mengulang pekerjaan Rust yang sudah ditandai selesai di dokumen sumber, kecuali saat diperlukan sebagai konteks wiring.

Aturan singkat:
- Urutan di bawah adalah rekomendasi (P0 → P2). Jangan digabung commit untuk hal yang sengaja dipisah di dokumen sumber (mis. Q-01 dan Q-02).
- Jangan ubah keputusan arsitektur/ADR atau `docs/acceptance.md` tanpa persetujuan pengguna.
- Verifikasi perangkat/lapangan dicatat sebagai **belum diverifikasi** sampai ada bukti (perintah, log, screenshot) yang terlampir di PR/commit message sesuai kebiasaan repo.

Referensi skill (sesuaikan saat implementasi): lihat `AGENTS.md` §2 (mis. `compose-state-and-effects`, `compose-performance`, `compose-component-design`, `adaptive`, `kotlin-concurrency-and-flow`, `navigation-3`, `gradle-run`, `android-cli`).

---

## P0 — menghambat keluhan “kotak salah / tertinggal”

### Q-01 — Overlay digambar dengan aspek video yang benar (Kotlin/Home)
**Sumber:** `docs/detection-quality-todo.md` §1 (Q-01).

- [ ] Di `HomeScreen`/state/viewmodel: bawa `VideoSize` (atau setara) ke lapisan yang menggambar `DetectionOverlay` (saat ini `VideoSize`/callback tidak dipakai untuk layout overlay di Home seperti dijelaskan di dokumen).
- [ ] Hitung aspect video + padding letterbox/pillarbox **sinkron dengan** `resize_mode="fit"` dan kartu UI (ganti asumsi 16:9 tetap).
- [ ] `DetectionOverlay`: petakan koordinat `0..1` dari engine ke rect video yang terlihat (bukan ke seluruh kartu). Konversi `VideoSize` dimutlakkan ke orientasi tampilan yang benar.
- [ ] Perilaku non-positif: bila `VideoSize` belum ada, fallback konservatif + komentar TODO jelas (tidak mengarang angka).
- [ ] Uji Compose: screenshot/golden atau uji semantik/geometry minimal untuk stream 4:3 (dan kasus lain relevan) sesuai pola repo.
- [ ] Perangkat: verifikasi visual (portrait/landscape relevan) — catat sebagai **belum diverifikasi** sampai diuji.

**Referensi file (perkiraan, sesuaikan saat baca kode):**
- `android/app/src/main/kotlin/.../feature/home` (HomeScreen, HomeViewModel, HomeState) — cari `DetectionOverlay`, `aspectRatio(16f/9f)`, pemakaian `VideoSize`.
- `android/app/src/main/res/layout/preview_player.xml` (`app:resize_mode="fit"`).
- `android/app/src/main/kotlin/...` terkait `CameraPreviewSurface` / callback `VideoSize`.

---

### Q-02 — Konsumsi umur kotak / kurangi “kotak hantu” di UI (Kotlin) + Q-12 Kotlin
**Sumber:** `docs/detection-quality-todo.md` §1 (Q-02), §3 (Q-12 sisi Rust sudah selesai; sisa Kotlin).

Prasyarat/catatan: Rust sudah menyediakan `frame_seq`, `captured_at_ms`, `age_ms` pada `DetectionBox` (sesuai dokumen). Angka `ageP50/ageP95` untuk harness **baru bisa diisi setelah** Kotlin memakai data umur.

- [ ] Pastikan model/binding Kotlin (`DetectionBox`/DTO UI) membawa `ageMs` (dan field terkait jika ada) dari sumber data terkini (`RustEngineStatusSource`/state pipeline Home).
- [ ] `HomeViewModel`/`HomeState`: perbarui logika refresh agar kotak tidak “dihidupkan” paksa saat no-op lama; pertimbangkan throttle/polling yang konsisten dengan dokumentasi (hindari mengarang perilaku yang belum ada di kode).
- [ ] `DetectionOverlay`: gunakan `ageMs` / stempel waktu untuk:
  - [ ] **Fade/hold out** melebihi ~800 ms (atau kebijakan yang ditetapkan di kode) — “hilang lebih cepat daripada menunjuk salah”.
  - [ ] Hindari membiarkan kotak lama terlihat seolah live.
- [ ] Tampilkan indikator visual ringan bila umur > ~350 ms (opsional tapi disebut di doc sebagai arah) — tentukan UX final di kode, jangan menambah teks teknis ke user kecuali sudah disepakati.
- [ ] Uji: unit test state/viewmodel untuk transisi umur/stale; uji Compose bila ada aturan rendering khusus.
- [ ] Jangan gabung commit dengan Q-01 kecuali sengaja; verifikasi di perangkat dengan klip/camera nyata: kotak tidak terlihat tertinggal jauh dari gerakan.

**Referensi file (perkiraan):**
- `android/app/src/main/kotlin/.../feature/home` (`RustEngineStatusSource`, `HomeViewModel`, `HomeState`, `DetectionOverlay*`).
- Binding/generated terkait `DetectionBox` di modul `app`/`core:ui`/model yang dipakai pipeline engine.

---

### Q-13 (Kotlin) — Jangan gambar kotak di luar area mapped (scope)
**Sumber:** `docs/detection-quality-todo.md` §3 Q-13 (Rust sisi sebagian dicatat ada; sisa Kotlin).

- [ ] `HomeViewModel`: ambil `analysisRegion()` (atau setara dari engine/status) dan bawa ke `HomeState` agar overlay dan logika UI konsisten (hindari garis/angka berbeda dari sumber engine).
- [ ] `DetectionOverlay`: **jangan menggambar kotak** dengan `inRegion == false` (atau render abu-abu tipis hanya jika sudah disepakati di UX — doc menyebut opsi “abu-abu tipis”, pilih satu dan dokumentasikan di komentar singkat kode).
- [ ] Pertahankan perilaku `stale` dari Q-07/Q-02 agar tidak konflik (kotak ditahan tapi tetap hormati scope).
- [ ] Uji Compose/Kotlin: satu kotak di luar scope tidak tampil; `region == null` berarti tidak ada garis biru sesuai kebijakan doc.
- [ ] Verifikasi di perangkat: orang di luar mapping tidak muncul sebagai “terdeteksi di meja”.

**Referensi file (perkiraan):**
- `android/app/src/main/kotlin/.../feature/home` (`HomeViewModel`, `HomeState`, overlay).
- API engine/FFI wrapper yang mengekspos `analysisRegion`/scope (cek pemakaian di `RustEngineStatusSource`/hub).

---

## P1 — kualitas, stabilitas, dan kontrol

### Q-05 — Ambang `min_box_area_ratio` bisa diatur dari perangkat (Kotlin + config)
**Sumber:** `docs/detection-quality-todo.md` §2 (Q-05).

- [ ] Tambah setting UI (lokasi: sesuai arsitektur repo, mis. pengaturan kamera/detail atau layar dedikasi — tentukan dan catat di PR) dengan slider/batas yang aman (doc menyebut rentang orientasi 1e-4 s.d. 5e-3).
- [ ] Persist di `DataStore` (atau mekanisme lain yang sudah dipakai project) + validasi rentang.
- [ ] Teruskan nilai ke jalur yang sudah ada (engine/config) tanpa menambah dependensi berat; hindari hardcode baru.
- [ ] Tampilkan nilai saat ini di UI hanya jika membantu debugging/user yang disepakati (doc menyebut “sembunyikan dari UI normal”, sesuaikan keputusan produk).
- [ ] Uji: unit test ViewModel/persist; uji manual bahwa perubahan mempengaruhi hasil sesuai harapan (catat **belum diverifikasi** di perangkat sampai ada bukti).

**Referensi file (perkiraan):**
- `feature:cameras` / layar detail kamera, `core:database` atau `core:sync`/settings layer sesuai pola yang ada, plus pemanggil `EngineConfig`/start planner.

---

### Q-07 (Kotlin) — Stabilitas tampilan kotak (tracking/hold) — ✅ Selesai 2026-12-01
**Sumber:** `docs/detection-quality-todo.md` §2 (Q-07); Rust ada di doc, sisa Kotlin.

- [x] Overlay membaca state `stale` dari data deteksi (jika belum ada alur end-to-end di Kotlin).
- [x] Terapkan aturan visual: tidak render kotak stale sebagai live penuh; pertimbangkan hold singkat + fade sesuai doc.
- [x] Pastikan tidak bentrok dengan Q-02/Q-13 (urutan render, prioritas state).
- [x] Uji: uji Compose/state untuk kasus stale muncul/hilang.
- [ ] Verifikasi di perangkat (25–30 FPS stream) — **belum diverifikasi** (butuh perangkat).

---

### Q-09 — Verifikasi perilaku “semua meja unknown padahal ada orang” (Kotlin/engine wiring)
**Sumber:** `docs/detection-quality-todo.md` §2 (Q-09), `docs/status.md`.

- [ ] Uji end-to-end: kamera digeser (view moved) → UI menunjukkan banner/flag recalibration sesuai `RustEngineStatusSource` (`needsRecalibration`/`viewMoved`) dan meja tidak menampilkan angka menyesatkan (sudah ada sebagian wiring, perlu verifikasi manual).
- [ ] Pastikan tidak ada jalur yang menimpa `unknown` dengan total stale tanpa sumber jelas (audit alur di `HomeState`/`RustEngineStatusSource`).
- [ ] Dokumentasikan langkah uji manual di catatan PR (perangkat + kondisi).

**Referensi file (perkiraan):**
- `android/app/src/main/kotlin/.../feature/home/RustEngineStatusSource.kt`, `HomeState`, banner di `HomeScreen`.

---

### `add-feature-checklist.md` — item Kotlin/Android prioritas tinggi (pilih yang relevan dengan fase Anda)

Dari `docs/add-feature-checklist.md`, contoh item **jelas Kotlin/Android** yang sering menjadi blocker UX (centang sesuai kebutuhan saat sprint):

**Monitoring & UI detail (bagian 1 checklist):**
- [ ] State: `globalMonitoringEnabled`, `perCameraMonitoringEnabled`, status koneksi (model + DB + UI).
- [ ] Toggle global + sembunyikan list saat OFF (Home).
- [ ] Per-CCTV: toggle, reconnect, hapus profil (dan alur scan ulang).
- [ ] Detail CCTV: start/stop analisis CV, ambil stream terbaru saat start (sesuai kebijakan engine).
- [ ] Form password saat pertama kali connect (sekali), penyimpanan aman sesuai repo.
- [ ] Layout detail: stream atas, hasil bawah; tampilkan total meja/terisi/kosong + detail per meja (dan hilangkan kata “rust”).
- [ ] Guard: belum mapping → tidak analisa + empty state jelas.
- [ ] Loading/analisis tampilkan waktu tanggal jam yang dianalisis + indikasi delay jika diketahui.
- [ ] Tombol Scan di bawah menjadi **Reload** saat sudah terhubung/stream aktif untuk CCTV terpilih.
- [ ] Semua aksi async: loading/disabled anti spam klik (`using-chrisbanes-skills`, `kotlin-concurrency-and-flow`).

**Identitas CCTV (bagian 2):**
- [ ] Audit pemakaian IP sebagai kunci; migrasi ke **device id** sebagai identitas utama + migrasi Room + relasi mapping (`core:model`, `core:database`, `feature:cameras`).

**Offline/online (bagian 5):**
- [ ] Deteksi koneksi + info offline di header/shell; banner hijau “anda kembali online” (smooth) dengan aksi retry/sync sesuai desain (`core:network`, `core:ui`/shell).

**Mode dev (bagian 6):**
- [ ] Label “devel” di kanan atas saat dev; list 1 CCTV + video test di dev; frame prod dari RTSP saat tersedia (`app` BuildConfig, engine/preview, seed feature:cameras).

> Catatan: item “Login tanpa PIN” di `add-feature.md` perlu **dicocokkan** dengan keadaan saat ini (`feature:auth`/flow) sebelum ditambah checklist duplikat.

---

## P2 — kerapian dan dokumentasi operasional

### Q-11 — Kerapian visual overlay (Kotlin)
**Sumber:** `docs/detection-quality-todo.md` §2 (Q-11).

- [ ] Ketebalan garis kotak, warna, dan label keyakinan (confidence) sesuai desain; hindari noise visual berlebih.
- [ ] Pastikan tidak mengganggu performa Compose (ingat `compose-performance`).

---

### Pembersihan & dokumentasi
- [ ] Setelah verifikasi manual, perbarui `docs/status.md` / catatan relevan jika ada klaim yang berubah (jangan mengarang bukti).
- [ ] Jika menambah file baru di `docs/`, pastikan tautan dari checklist ini masih benar.

---

## Di luar scope dokumen ini (jangan dikerjakan di sini kecuali diminta)
- Q-03/Q-04/Q-06/Q-08/Q-10 pekerjaan **Rust/harness/data** utama (lihat `detection-quality-todo.md`).
- Hard test besar E2E, banding Python YOLO, soak panjang di 4 GB — jalankan sesuai `docs/fps-24-4gb-plan.md`, `docs/mvp-priority.md`.
- Keputusan ADR baru tanpa persetujuan pengguna.
