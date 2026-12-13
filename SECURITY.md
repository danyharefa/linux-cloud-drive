# Security Policy

Linux Cloud Drive mengelola akses ke akun cloud pribadi Anda. Keamanan dan keutuhan data pengguna adalah prioritas utama proyek ini.

## Versi yang Didukung

| Versi | Didukung |
|---|---|
| `0.1.x` (branch `main`) | Ya |

## Melaporkan Kerentanan

**Jangan membuka Issue publik untuk masalah keamanan.**

Gunakan **GitHub Private Vulnerability Reporting**: buka tab **Security** di repositori ini, lalu klik **Report a vulnerability**. Sertakan langkah reproduksi, dampak, dan versi yang terdampak. Laporan akan ditinjau secara privat sebelum perbaikan dipublikasikan.

## Model BYOK (Bring Your Own Key)

- Repositori ini **tidak menyertakan** API key, OAuth client secret, token, atau kredensial apa pun.
- Pengguna memakai **OAuth Client milik sendiri** dari Google Cloud Console (tipe *Desktop app*), lalu meng-import file `client_secret_*.json` dari menu **Settings**, atau mengisi environment variable `LINUX_CLOUD_DRIVE_GOOGLE_CLIENT_ID` dan `LINUX_CLOUD_DRIVE_GOOGLE_CLIENT_SECRET` (lihat `.env.example`).
- Jika OAuth Client sendiri belum diisi, engine sinkronisasi memakai OAuth client publik bawaan engine (kuota dibagi bersama pengguna lain). Untuk penggunaan serius, BYOK sangat disarankan.

## Data Lokal yang Disimpan

Semua data hanya disimpan di komputer pengguna. Tidak ada server milik proyek ini.

| File | Isi | Izin |
|---|---|---|
| `~/.config/linux-cloud-drive/google-oauth.json` | OAuth Client ID & Secret milik pengguna (BYOK) | `0600` |
| `~/.config/linux-cloud-drive/accounts.json` | Daftar akun, nama tampilan, folder mount | `0600` |
| `~/.config/linux-cloud-drive/settings.json` | Preferensi (tema, folder mount, interval sync) | standar |
| `~/.local/share/linux-cloud-drive/history.json` | Riwayat log aktivitas (sudah diredaksi) | standar |
| File konfigurasi engine sinkronisasi (`*.conf` di direktori konfigurasi engine) | Token OAuth akun cloud, dikelola oleh engine | `0600` |

> Token OAuth akun cloud disimpan oleh engine sinkronisasi di file konfigurasinya dalam bentuk teks biasa dengan izin `0600`. Lindungi akun sistem operasi Anda, atau aktifkan enkripsi konfigurasi sesuai dokumentasi resmi engine.

## Yang Tidak Pernah Dilakukan Aplikasi Ini

- Tidak ada telemetry, analytics, atau pengiriman data ke server pihak ketiga selain penyedia cloud yang Anda hubungkan sendiri.
- Tidak mengunduh atau menjalankan biner dari internet secara otomatis.
- Tidak menjalankan perintah lewat shell (`sh`, `bash`, `cmd`, `powershell`); semua proses dijalankan dengan argumen terpisah dan pemisah `--`.
- Tidak mencetak secret ke log; semua log melewati `security::redact_secrets` (Authorization header, `client_secret`, `token`, `password`, `GOCSPX-*`).
- Menghapus akun dari aplikasi **tidak menghapus file Anda di cloud**; hanya konfigurasi lokal yang dihapus setelah konfirmasi eksplisit.

## Kontrol Keamanan Utama

- Kontrol jarak jauh engine (RC) hanya terikat ke `127.0.0.1`, memakai Basic Auth acak per sesi yang dikirim lewat environment proses anak (tidak terlihat di `ps aux`).
- Kredensial akun WebDAV/NAS dan OAuth dikirim ke engine melalui body JSON di loopback, bukan argumen baris perintah.
- Validasi ketat nama remote (`[a-zA-Z0-9_-]`, maksimal 48 karakter, tidak diawali `-`) untuk mencegah *flag injection*.
- Folder mount wajib kosong dan path kanonis divalidasi untuk mencegah file lokal tertimpa atau tersembunyi.
- Proses anak otomatis dihentikan saat aplikasi ditutup (`PR_SET_PDEATHSIG` di Linux, Job Object di Windows) dan cache VFS di-flush sebelum unmount.

## Audit Rilis Publik

Sebelum repositori dipublikasikan, dilakukan pemeriksaan berikut:

- Pemindaian secret pada seluruh file yang di-commit (pola Google OAuth, API key, token GitHub/AWS/Slack, private key, JWT, URL berisi password) dan pengecekan bahwa kredensial asli pengguna tidak ada di repositori.
- Review kode untuk perilaku tersembunyi: koneksi jaringan hanya ke `127.0.0.1`, tidak ada dekode payload tersembunyi, tidak ada eksekusi shell, tidak ada unduhan otomatis.
- Pemindaian dependensi `Cargo.lock` terhadap database OSV/RustSec (581 crate, seluruhnya dari crates.io).

### Advisory Dependensi Transitif yang Diketahui

Advisory berikut berasal dari dependensi tidak langsung (melalui toolkit GUI `iced` dan system tray) dan tidak dipanggil langsung oleh kode proyek:

| Crate | Advisory | Status |
|---|---|---|
| `lru 0.12.5` | RUSTSEC-2026-0002, RUSTSEC-2026-0253 | Diperbaiki di `lru >= 0.16.3`; menunggu pembaruan `iced` upstream |
| `chrono`, `instant`, `paste`, `pin-utils`, `rustybuzz`, `ttf-parser`, `zbus_names`, `zvariant` | RUSTSEC *unmaintained* | Informasional, tanpa kerentanan yang diketahui |
