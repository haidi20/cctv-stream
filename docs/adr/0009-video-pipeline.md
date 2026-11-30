# ADR 0009 - Pipeline video: preview, decode, dan frame ownership

- Status: Diterima
- Tanggal: 2026-12-05

## Konteks

Dokumen arsitektur menargetkan satu koneksi RTSP dan satu decode di Rust. Kondisi
implementasi saat ini berbeda:

- `stream-engine` membuka RTSP dan menghasilkan access unit Annex B terenkode.
- Belum ada decoder yang terhubung ke preview atau ke `ai-engine`.
- `core-ffi` menerima frame RGB dari Kotlin melalui `push_frame(width, height, Vec<u8>)`.
- Aplikasi Kotlin sudah memiliki layar mapping dan sink konfigurasi, tetapi belum
  memiliki pemanggil `Engine.start`/`push_frame` atau preview. Rencana preview
  memakai Media3 yang juga membuka RTSP.

Jika kedua jalur dijalankan bersamaan, kamera menerima dua sesi dan perangkat melakukan
dua decode. Beberapa kamera konsumen membatasi jumlah sesi. Sebaliknya, memindahkan
semua ke Rust membutuhkan decoder H.264/H.265 dan jembatan `Surface` yang belum ada.

## Keputusan yang diminta

Pilih satu jalur sebelum Fase K5 dan sebelum status "single connection" boleh diklaim.

| Opsi | Preview | Deteksi | Kelebihan | Konsekuensi |
| --- | --- | --- | --- | --- |
| A. Media3 penuh | Media3 membuka RTSP | Frame RGB dari Media3 ke Rust | Jalur tercepat untuk UI; satu koneksi bila Media3 menjadi satu-satunya sumber | Perlu ekstraksi frame, konversi RGB, dan copy; biaya CPU/RAM harus diukur |
| B. Rust penuh | Decoder Rust ke `Surface` | Frame yang sama di Rust | Satu koneksi, satu decode, tidak ada copy lintas bahasa | Perlu decoder, `ANativeWindow`, lifecycle Surface, dan penanganan codec |
| C. Hybrid sementara | Media3 | Rust membuka RTSP sendiri | UI cepat dan deteksi tetap Rust | Dua koneksi; hanya boleh untuk debug/internal, bukan rilis |

## Kriteria keputusan

Opsi dipilih berdasarkan bukti, bukan preferensi:

1. **Kamera**: berapa sesi RTSP yang diizinkan? Apakah H.264 sub-stream stabil?
2. **Biaya frame**: berapa ms dan MB untuk ekstraksi + konversi RGB + copy pada tablet
   target? Apakah frame drop terkendali?
3. **Stabilitas**: apakah 8 jam berjalan tanpa kebocoran dan tanpa disconnect?
4. **Termal**: apakah suhu tetap di bawah ambang `performance.md` §5?
5. **Kompleksitas rilis**: apakah decoder dan Surface bridge dapat diuji di perangkat
   target tanpa codec proprietary?

## Rekomendasi awal

Untuk MVP internal, Opsi A lebih kecil risikonya karena memakai decoder Media3 yang
sudah matang. Namun Opsi A **bukan** otomatis "single decode": frame tetap harus
diekspor, dikonversi, dan disalin ke Rust. Jika hasil pengukuran menunjukkan copy dan
CPU terlalu mahal, Opsi B menjadi target rilis.

Opsi C hanya boleh dipakai untuk membandingkan hasil deteksi di build debug. Opsi C
tidak boleh menjadi default rilis.

## Konsekuensi kontrak

Siapa pun yang dipilih, kontrak berikut wajib ada sebelum implementasi:

- format frame: RGB888, YUV, atau texture/Surface;
- ownership buffer: dipindahkan, dipinjam, atau disalin;
- ukuran maksimum dan validasi `width * height * 3`;
- kebijakan frame terbaru: drop, overwrite, atau antrean terbatas;
- thread yang memiliki decoder, surface, dan engine;
- urutan `start`, attach surface, push frame, detach, dan `stop`;
- perilaku saat rotasi, app background, dan layar mati.

## Alternatif yang ditolak

- **Dua koneksi sebagai default**: membebani kamera dan jaringan, serta menyulitkan
  diagnosis ketika kamera menolak sesi kedua.
- **Menyerahkan preview ke UI tanpa kontrak frame**: UI akan menjadi sumber kebenaran
  kedua dan sulit diuji.
- **Mengklaim zero-copy tanpa pengukuran**: `Vec<u8>` yang melintasi FFI tidak otomatis
  zero-copy.

## Keputusan

Dipilih **Opsi B - Rust penuh** (target jangka panjang) per keputusan pemilik produk 2026-12-05.

Alasan (sesuai konteks ADR): meminimalkan penggunaan resource (satu koneksi RTSP, satu decode), lalu mengarahkan preview dan deteksi ke jalur yang sama agar tidak ada copy RGB lintas bahasa di jalur utama rilis.

Konsekuensi yang harus dipenuhi sebelum klaim "single connection"/"single decode" ditutup:

- Decoder H.264/H.265 dan jembatan `Surface`/`ANativeWindow` diimplementasikan di sisi Rust (atau modul terkait), dengan kontrak frame yang terdokumentasi di bagian "Konsekuensi kontrak".
- Preview Android di-render dari output decoder Rust (bukan jalur Media3 paralel ke kamera).
- Opsi A/C hanya boleh dipakai untuk perbandingan debug/internal dan tidak boleh jadi default rilis kecuali ADR ini diubah lagi.
- Pengukuran CPU/RAM/termal pada perangkat target tetap wajib saat implementasi siap diukur (lihat kriteria keputusan di atas), karena "hemat resource" harus dibuktikan.

## Status

Diterima. Implementasi R-P1-2 mengikuti Opsi B; update ADR jika terjadi perubahan keputusan.
