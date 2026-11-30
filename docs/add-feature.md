# main
## tombol aktif monitoring atau tidak
- tombol aktif atau tidak untuk terhubung ke semua cctv atau tidak, jika tidak maka list cctv yg sdh terhubung jadi terhidden.
jika aktif muncul lagi list cctvnya
- tombol per cctv bisa juga bisa di aktifkan monitoring atau tidak
- tombol re connect per cctv jika cctv tersebut tidak terhubung ke app
- tombol hapus cctv, tapi bisa kita tambah lagi di fitur scanning cctv
- tombol stop dan start analisa computer vision pada cctv di detail cctv. ketika di start ngambil video streamnya yang terbaru
- ketika pertama kali connect cctv, perlu di siapkan form untuk memasukan password untuk bisaa koneksi ke cctvnya dan itu berlaku pertama kali atau 1x saja
- di analisa ketika user klik salah satu cctv lalu di dalamnya di ata kotak cctv streamnya. lalu di bawahhnya muncul hasil analisanya informi lengkap jumlah meja, jumlah meja yang ada orang dan tidak, meja 1 ada berapa orangnya. meja 2 ternyata belum ada orangnya
- di analaisa yang hanya sudah di mapping saja. jika sudah connect tapi belum di mapping belum bisa di analisa
- ui ux lagi proses, atau lagi analisa, ketika loading munculkan juga waktu tanggal jam yang sedang di analisa computer vision di rust. jadi tau ketika lagi di stream dan di analisa ini ada delay berapa lama
- jika sudah terhubung ke cctv dan stream, maka tulisan tombol scan cctv di bawah jadi tulisannya reload. dan fungsinya untuk sebagai reload ke cctv yang sudah di pilih
- di detail cctv jangan ada tulisan rust, informasinya total meja berapa, total meja terisi berapa, dan total meja kosong berapa dan waktu analisa computer vision ketika di waktu keberapa. informasinya hanya itu saja
- terlalu banyak tulisan, di lihatkan oleh user yang penting saja langsung seperti total meja, total meja terisi, total meja kosong. sama tombol aktif atau tidak untuk di analisa computer vision. dengan ui ux meraik dan responsive. gunakan skill yg ada di D:\projects\cctv-stream\AGENTS.md yg relevan

## cctv
- yang di simpan id devicenya jangan ip. jika ada perubahan ip bisa tidak terload settingan mappingnya
-

## login
- page masukkan pin di hide atau kasih kondisi tidak pakai masukkan pin. jadi saat ini dev dan prod langsung masuk ke halaman utama tanpa auth

## semua fitur
- setiap proses load data, event dll wajib selalu async awaiat loading waiting disabled untuk menghindari user spam klik dan userfriendly tau bahwa ini sedang proses atau loading.
- sync ke server wajib running di background dan jika gagal sync, jangan sampai spam sehingga makan resource memory
-

## mode online or offline
- perlu ada informai bahwa user saat ini lagi offline. lebih baik informasinya bentuknya seperti apa dan taruh dimana?
- jika kembali online muncul sesaat habis itu hilang smooth, pakai warna hijau bg tulisannya "anda kembali online"
perlu di bikin ui ux seperti di iphone. gunakan skill yang sesuai

## mode dev
- di setup aja pakai flag dev dan prod
- kasih label di atas kanan "devel"
- test pada video D:\projects\cctv-stream\testdata\videos\istockphoto-678973826-640_adpp_is.mp4 ketika simulasi real apk di list cctv ada 1 data, ketika di buka muncul videonya itu di frame, yg di prod frame itu untuk stream dari cctv. lalu di bawahnya frame hasil analisa computer vision dari rust.

## hard test
- gunakan 10 - 15 fps stream di apknya dan bisa di analisa computer vision oleh rust yg HP ramnya 4gb dan tidak mengganggu apk yg lain yang di jalankan
- gunakan 24 fps stream di apknya dan bisa di analisa computer vision oleh rust yg HP ramnya 4gb dan tidak mengganggu apk yg lain yang di jalankan
- analisa bisa maksimalnya fps berapa?
- jadikan test pada video D:\projects\cctv-stream\testdata\videos\istockphoto-678973826-640_adpp_is.mp4 di kotlin untuk memuatnya lalu rust computer visionnya
- testing simulasi android ram 2, kasih treshold aja bisa berapa fps untuk spek rendah
- sebenarnya di video itu ada 6 meja dan semua meja ada ornagnya, kotak hijau itu masih belum tepat posisinya. dan jadikan itu uji testing validation pada computer vision di rust
- testing e2e real user untuk melakukan mapping pada cctv detail
- ruang lingkup analisa computer vision kasih kotak biru, lalu mendeteksi manusianya kotak hijau. ruang lingkup ini mestinya ialah mapping manual dari user. jika di dev itu auto by code karena pakai video training. itu yang paling penting untuk prioritas.
- bandingkan akurasi dengan py yolo jadi bisa tau akurasi apakah kecil angka error di rust.

## pertanyaan
- apakah dari segi user bisa atur per cctv mau di ataur fpsnya berapa? dan pakai yg resolusi berapa?
-
