# Checklist Implementasi Fitur dari add-feature.md

Dokumen ini adalah checklist implementasi yang diambil dari docs/add-feature.md, lengkap dengan skill yang relevan dan modul Kotlin yang kemungkinan perlu dimodifikasi untuk setiap fitur.

---

## 1) Tombol aktif monitoring (global) + daftar CCTV

### Tujuan (dari add-feature.md)
- Tombol aktif/nonaktif untuk terhubung ke semua CCTV atau tidak; jika nonaktif, list CCTV yang sudah terhubung jadi ter-cover (hidden).
- Per CCTV bisa aktif/nonaktif monitoring.
- Tombol reconnect per CCTV yang tidak terhubung.
- Tombol hapus CCTV (tetap bisa ditambah lagi via scanning).
- Tombol start/stop analisis CV di detail CCTV; saat start ambil stream terbaru.
- Saat pertama kali connect CCTV, form password (sekali) untuk koneksi.
- Setelah pilih CCTV di detail: area stream di atas, hasil analisis di bawah (total meja, meja terisi/kosong, meja 1 ada).
- UI loading/analisis: tampilkan tanggal/jam yang sedang dianalisis (delay diketahui).
- Jika sudah terhubung ke CCTV dan stream, tombol Scan CCTV di bawah jadi Reload untuk reload CCTV yang dipilih.
- Di detail CCTV jangan tulis "rust"; info hanya: total meja, total terisi, total kosong, dan waktu analisis (kapan terakhir).
- Catatan terkait identitas CCTV: simpan device id, bukan IP (lihat bagian 2).

### Skill relevan
- using-chrisbanes-skills
- navigation-3
- compose-state-and-effects
- kotlin-concurrency-and-flow
- kotlin-control-flow
- compose-component-design
- compose-performance
- adaptive
- edge-to-edge
- compose-ui-testing-patterns
- kotlin-api-design

### Modul/area yang kemungkinan diubah (Kotlin)
- :feature:home — Home UI/VM/State (toggle global monitoring, sembunyikan/tampilkan list terkait, label/tombol reload vs scan).
- :feature:cameras — list/scan/detail kamera, state koneksi, reconnect/hapus, enable/disable per CCTV, form password await.
- :app — shell/navigasi (destinasi detail CCTV, wiring MonitoringHub/service), routing/logic level atas jika kontrol global.
- :feature:tables / mapping — guard analisa hanya jika sudah mapping (selaras dengan policy di home/engine).
- :app engine/data — EngineFramePump, MonitoringHub, MonitoringService, StreamFailureReporter, status engine untuk menamplak state ke UI.
- :core:model, :core:database — field enable/disable per kamera (jika belum ada), metadata identitas device vs IP, penyesuaian skema.
- (Opsional) :core:network — reconnect/test koneksi.

### Checklist
- [ ] Definisikan model/state: global monitoring ON/OFF, per-kamera monitoringEnabled, status koneksi (connected/disconnected).
- [ ] UI toggle global: saat OFF, list CCTV yang sudah terhubung disembunyikan (dan perilaku lain sesuai UX). Saat ON, tampilkan list beserta opsi per-CCTV.
- [ ] UI per CCTV: toggle monitoring, tombol reconnect (jika gagal), tombol hapus (hapus profil; tetap bisa scan ulang).
- [ ] Detail CCTV: tombol start/stop analisis CV; saat start ambil stream terbaru (refresh/reconnect pipeline sesuai kebijakan).
- [ ] Form password saat pertama kali connect (sekali) dan simpan dengan aman sesuai kebijakan repo.
- [ ] Halaman detail: stream di atas, hasil analisis di bawah; tampilkan total meja, terisi, kosong, dan detail per meja.
- [ ] Guard: jika belum mapping — jangan analisa (tampilkan pesan/empty state yang jelas).
- [ ] Indikator loading/analisis: tampilkan tanggal/jam yang sedang dianalisis dan delay (jika bisa diestimasi/diketahui dari backend).
- [ ] Ubah tombol Scan CCTV menjadi Reload ketika sudah terhubung dan stream aktif (reload CCTV terpilih).
- [ ] Detail CCTV: hilangkan kata rust, info ringkas saja (total meja, terisi, kosong, waktu analisis). UI rapi, responsif.
- [ ] Tulis/ubah test (unit/instrumented) sesuai docs/tdd-plan.md untuk logic baru.

---

## 2) CCTV (identitas & penyimpanan)

### Tujuan
- Simpan device id (bukan IP) agar perubahan IP tidak merusak load mapping/setting.

### Skill relevan
- kotlin-api-design
- kotlin-control-flow
- testing-setup

### Modul/area yang kemungkinan diubah (Kotlin)
- :core:model — representasi CameraId/profil (kunci stabil = device id).
- :core:database — entitas, DAO, migrasi Room (cek skema saat ini dan schemas/).
- :feature:cameras — discovery, daftar, simpan profil, pemilihan kamera berbasis device id.
- :app / data layer — mapping kamera ke konfigurasi/tabel/polygon berdasarkan device id.

### Checklist
- [ ] Audit: cari penggunaan IP sebagai primary key/identifier di model, DB, UI, dan engine wiring.
- [ ] Ubah ke device id sebagai kunci utama (dengan strategi fallback/migrasi jika ada data lama).
- [ ] Migrasi Room + update query/relasi (termasuk tabel mapping per kamera).
- [ ] Pastikan UI menampilkan info yang membantu user (nama, device id ringkas) tanpa mengandalkan IP sebagai identitas.
- [ ] Test migrasi dan alur load mapping setelah ganti jaringan/IP.

---

## 3) Login

### Tujuan
- PIN hideable/conditional "no PIN"; dev/prod currently go straight to Home.

### Skill relevan
- navigation-3
- kotlin-api-design
- compose-state-and-effects
- compose-ui-testing-patterns

### Modul/area yang kemungkinan diubah (Kotlin)
- :feature:auth — logika verifikasi PIN, penyimpanan DataStore, alur auto-bypass di dev.
- :app MainActivity — switch ke Home bila PIN lolos (atau lolos langsung di dev/prod).

### Checklist
- [ ] Definisikan logika PIN: boleh dikosongkan (no PIN) untuk dev, wajib untuk prod.
- [ ] UI PIN: fields terhide (password toggle) dan kondisional berdasarkan BuildConfig.
- [ ] Alur: login PIN sukses → Home; login dibatalkan → kembali layar PIN.
- [ ] Dev bypass: bila BuildConfig.DEV_MODE true, lewati PIN dan langsung ke Home.
- [ ] Tulis test verifikasi PIN (unit) dan test alur login (instrumented).

---

## 4) Semua fitur (kebijakan UX/perilaku umum)

### Tujuan
- Setiap proses load data/event wajib async + loading + disabled.
- Sync background: jika gagal jangan spam (boros memori); gunakan backoff + batas percobaan/jeda; log ringkas, hindari flooding.

### Skill relevan
- kotlin-concurrency-and-flow
- compose-state-and-effects
- compose-performance
- testing-setup

### Modul/area yang kemungkinan diubah (Kotlin)
- Semua feature UI (home, cameras, tables, settings, onboarding) — pola loading/disabled konsisten.
- :app sync layer — SyncScheduler, SyncWorker, SyncRunner, retry/backoff.
- :core:sync (jika ada) — policy retry/queue.

### Checklist
- [ ] Audit flow: load daftar kamera, load mapping, scan, reconnect, simpan setting, dll., pastikan ada loading state dan tombol/disable sesuai status.
- [ ] Audit sync: pastikan tidak ada retry loop tanpa batas; gunakan backoff + batas percobaan/jeda; log ringkas, hindari flooding.
- [ ] Dokumentasikan pola standar (mis. di docs/) jika perlu untuk konsistensi tim.

---

## 5) Mode online/offline

### Tujuan
- Show offline info; back-online green banner "anda kembali online" (iPhone-like).

### Skill relevan
- compose-component-design
- compose-performance
- compose-state-and-effects
- adaptive
- using-chrisbanes-skills

### Modul/area yang kemungkinan diubah (Kotlin)
- :app/:core:network — deteksi koneksi (ConnectionChecker, NetworkCallback), status online/offline di UI.
- :feature:home/shell — komponen toast/snackbar/info offline, green banner pulang online.

### Checklist
- [ ] Implementasi deteksi koneksi: saat tidak ada internet, tampilkan info offline di header/shell.
- [ ] Saat kembali online: tampilkan green banner "anda kembali online" dengan aksi minimal (retry sync otomatis atau manual).
- [ ] Fitur ini tidak menyematkan kredensial atau URL RTSP ke log/error.

---

## 6) Mode dev

### Tujuan
- Dev/prod flag; label "devel" di kanan atas.
- Video test di D:\projects\cctv-stream\testdata\videos\istockphoto-678973826-640_adpp_is.mp4.
- Dev: 1 CCTV di list, buka menampilkan video tersebut di frame.
- Prod: frame dari RTSP stream sebenarnya.

### Skill relevan
- compose-component-design
- compose-performance
- kotlin-concurrency-and-flow
- testing-setup

### Modul/area yang kemungkinan diubah (Kotlin)
- :app (BuildConfig.DEV_MODE sudah ada, tambahkan label "devel" di kanan atas UI).
- :app engine/preview (DevSeed/DevSeed flow untuk video test tanpa CCTV nyata).
- :feature:cameras seed (1 CCTV sintetis di list saat dev).

### Checklist
- [ ] Tampilkan label "devel" di kanan atas halaman hanya di mode dev (cek BuildConfig.DEV_MODE).
- [ ] Mode dev: hanya 1 CCTV di list, video test (istockphoto-678973826-640_adpp_is.mp4) tampil di area stream.
- [ ] Mode prod: gunakan RTSP stream sebenarnya (jika tersedia) atau placeholder "no stream".
- [ ] Dokumentasikan cara beralih dev ↔ prod di README atau docs/dev-setup.md.

---

## 7) Hard test (FPS, akurasi, E2E)

### Tujuan (ringkas dari add-feature.md)
- Uji stream 10–15 FPS dan 24 FPS di HP 4GB tanpa ganggu app lain; cari FPS maksimal yang layak.
- Uji threshold untuk RAM rendah (mis. 2GB) — simulasi/kondisi yang mungkin.
- Gunakan video testdata di Kotlin lalu Rust CV (pipeline end-to-end sesuai arsitektur).
- Validasi: di video test ada 6 meja semua terisi; kotak hijau belum tepat → jadikan uji validasi CV Rust.
- Prioritas: ruang lingkungan = mapping manual user (kotak biru). Di dev bisa auto karena video training. Deteksi manual.
- Bandingkan akurasi dengan Python YOLO (angka error).
- Testing E2E real user untuk mapping di detail CCTV.

### Skill relevan
- testing-setup
- compose-ui-testing-patterns
- kotlin-concurrency-and-flow
- (Dokumen pendukung: docs/fps-24-4gb-plan.md, docs/performance.md, docs/acceptance.md, docs/testdata.md)

### Modul/area yang kemungkinan diubah (Kotlin/Android)
- :app engine pipeline — kontrol FPS capture/inference sesuai setting (jika nanti ada per-CCTV), integrasi EngineStartPlanner.
- :feature:home / UI overlay — visualisasi ruang lingkungan (kotak biru) vs deteksi manusia (kotak hijau) sesuai aturan.
- Tooling tools/ (device-bench, device-e2e, device-soak) dan test instrumented/unit terkait.
- Hasil uji dicatat di docs/ (bukan kode) tetapi kode perlu menyiapkan hook/setting yang dibutuhkan.

### Checklist
- [ ] Definisikan metrik: FPS target, drop frame, latency, penggunaan memori (4GB/2GB), dampak ke app lain.
- [ ] Jalankan uji 10–15 FPS dan 24 FPS pada perangkat target; catat hasil di docs/.
- [ ] Tentukan FPS maksimal yang layak dan threshold RAM rendah (rekomendasi setting).
- [ ] Pastikan overlay: ruang lingkungan = dari mapping user (biru), deteksi manusia (hijau); di dev boleh auto hanya unit test.
- [ ] Siapkan alur perbandingan dengan Python YOLO (input sama / skenario sama) dan catat error/akurasi.
- [ ] E2E mapping di detail CCTV (manual) divalidasi dengan langkah yang terdokumentasi.

---

## 8) Pertanyaan terbuka

### Q: Bisa pengguna set FPS & resolusi per-CCTV?

Jika ya:
- Skills: kotlin-api-design, compose-state-and-effects, kotlin-control-flow, navigation-3.
- Modules: :core:model, :core:database, :feature:cameras, :app engine.
- Decision checklist:
  * [ ] FPS per-CCTV hanya bisa diatur saat mode dev? atau juga prod?
  * [ ] Resolusi stream per-CCTV memengaruhi penggunaan memori; atur batas default.
  * [ ] Jika user mengubah FPS, apakah engine harus restart atau cukup ubah setting?
  * [ ] Cek dampak ke akurasi CV: FPS terlalu tinggi/terlalu rendah berakurasi berapa?
  * [ ] UI/UX: setting FPS/resolusi ditempatkan di mana (halaman detail, home, atau setting terpisah)?

### Catatan referensi
- Sumber permintaan produk: docs/add-feature.md
- Aturan routing skill: AGENTS.md §2 table
- Dokumen terkait yang direferensikan di dalam checklist:
  * docs/mvp-priority.md
  * docs/tdd-plan.md
  * docs/android-app-plan.md
  * docs/table-mapping-plan.md
  * docs/fps-24-4gb-plan.md
  * docs/performance.md
  * docs/acceptance.md
  * docs/testdata.md
- Modul yang sudah diverifikasi ada di settings.gradle.kts:
  :app, :core:model, :core:database, :core:network, :core:sync, :core:ui,
  :feature:cameras, :feature:tables, :feature:auth, :feature:home, :feature:onboarding, :feature:settings

