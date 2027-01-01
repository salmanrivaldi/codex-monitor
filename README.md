# Pemantau kuota Codex untuk Windows 11

Jalankan `Codex-Taskbar-Setup.exe` pada Windows 11 x64. Installer memasang aplikasi untuk akun Windows saat ini dan menambah pintasan di Start. Pilih opsi jalankan saat masuk Windows jika indikator perlu otomatis muncul. Aplikasi bisa dihapus lewat **Settings → Apps → Installed apps**.

Indikator menampilkan kuota tersisa dan hitung mundur reset untuk **5 Hour** dan **Weekly**. Klik indikator untuk melihat jam, hari, dan tanggal reset dalam waktu lokal PC.

Buka **Codex Taskbar Settings** dari Start atau klik kanan indikator dan pilih **Settings**. Tekan **Save** untuk menyimpan ukuran, posisi, dan tema. Jika TrafficMonitor menempati posisi yang sama, Codex Taskbar berpindah ke sebelah kirinya. Gunakan **Position offset** untuk memberi jarak tambahan. Klik kanan dan pilih **Exit** untuk menutup aplikasi.

## Sumber data

- Aplikasi memakai `codex app-server` dari Codex CLI yang sudah terpasang. CLI harus masuk dengan akun ChatGPT yang menyediakan data kuota.
- Jika CLI tidak terdeteksi, atur variabel lingkungan `CODEX_EXE` ke jalur lengkap `codex.exe`, lalu buka kembali indikator.
- Data kuota dimuat ulang setiap menit. Hitung mundur dihitung dari waktu reset. Jika data sebuah periode tidak tersedia, tampilannya memakai tanda `—`. Popup memberi pesan bila koneksi ke CLI bermasalah.

## Kompilasi dari sumber

Jalankan dari direktori ini dengan toolchain Rust untuk Windows yang sudah berfungsi.

```powershell
cargo test --locked
cargo build --release --locked
```

Hasil kompilasi ada di `target\release\codex-taskbar.exe`.

Untuk membuat installer dengan Inno Setup, jalankan:

```powershell
ISCC.exe "/DAppBinary=$PWD\target\release\codex-taskbar.exe" installer.iss
```
