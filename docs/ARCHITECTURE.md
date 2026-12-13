# Arsitektur: Linux Cloud Drive

## Gambaran Umum

Linux Cloud Drive adalah aplikasi desktop Rust (`iced 0.13`, arsitektur Elm: `update` / `view` / `subscription`) yang mengelola beberapa akun cloud dan me-mount masing-masing sebagai drive lokal melalui engine sinkronisasi eksternal (mount VFS dengan `--vfs-cache-mode full`). Aplikasi tidak memiliki backend server; seluruh state disimpan lokal.

```mermaid
flowchart LR
    UI["iced UI (Dashboard, Explorer, Settings)"] --> APP["App state (ui/app.rs)"]
    APP --> ACC["accounts.rs (akun, settings, BYOK OAuth)"]
    APP --> MNT["engine/mount_manager.rs"]
    APP --> OPS["engine/account_ops.rs"]
    MNT --> ENGINE["Engine mount (proses anak)"]
    OPS --> RCD["Engine loopback daemon (setup akun)"]
    APP --> RC["engine/rc_client.rs (127.0.0.1 only)"]
    RC --> ENGINE
    ENGINE --> FUSE["FUSE3 / WinFsp"]
    ENGINE --> CLOUD["Google Drive / OneDrive / TeraBox bridge / NAS WebDAV"]
```

## Modul

| Modul | Tanggung Jawab |
|---|---|
| `main.rs` | Entry point `iced::daemon`, fallback renderer CPU `tiny-skia` di sesi tanpa GPU / XRDP |
| `accounts.rs` | `CloudProvider`, `CloudAccount` (slot drive `A`, `B`, ...), `AppSettings` (termasuk `dark_mode`), `GoogleOAuthConfig` (BYOK), penyimpanan JSON atomik |
| `history.rs` | Riwayat log aktivitas yang sudah diredaksi |
| `security.rs` | Validasi nama remote, URL, folder mount, serta redaksi secret pada log |
| `tray.rs` | System tray (tampilkan jendela, mount semua, keluar) |
| `platform/linux.rs` | Deteksi FUSE3, unmount, bookmark GTK, buka file manager/browser, `statvfs`, `PR_SET_PDEATHSIG` |
| `platform/windows.rs` | Deteksi WinFsp, huruf drive, Job Object untuk proses anak |
| `engine/binary.rs` | Satu-satunya tempat nama biner engine dan nama environment variable autentikasi RC |
| `engine/account_ops.rs` | Buat/hapus/reconnect akun, OAuth browser & paste token, kuota (`about`), upload/download, buat folder |
| `engine/mount_manager.rs` | Siklus hidup mount per akun dengan port RC loopback acak dan kredensial RC acak |
| `engine/rc_client.rs` | Klien HTTP/1.1 minimal ke `127.0.0.1` untuk telemetri `/vfs/stats` dan refresh VFS |
| `engine/browser.rs` | Listing direktori lokal dan cloud, breadcrumb, navigasi path |
| `ui/*` | Dashboard, sidebar, explorer, logs, settings, modal tambah akun & konfirmasi, tema Dark/Light, grafik sync SVG |

## Alur Realtime Sync

1. `mount_manager` menjalankan mount engine dengan `--vfs-cache-mode full --vfs-write-back 5s --poll-interval 15s --rc --rc-addr 127.0.0.1:<port acak>`.
2. Setiap 5 detik `TelemetryTick` membaca `/vfs/stats` melalui `rc_client` (antrean upload, ukuran cache, kecepatan).
3. Saat antrean upload berubah dari `> 0` menjadi `0`, aplikasi menandai waktu backup terakhir dan menyegarkan kuota akun serta daftar file.
4. Kuota semua akun dan `Local Disk (System)` juga disegarkan setiap 30 detik.

## Keputusan Arsitektur (ADR)

- **ADR-001 Rust + iced:** satu basis kode native untuk Linux dan Windows tanpa runtime web.
- **ADR-002 Engine sinkronisasi VFS eksternal:** memakai engine yang sudah teruji untuk banyak penyedia cloud (chunked upload, token refresh, backoff, write-back cache) daripada menulis SDK cloud sendiri.
- **ADR-003 Klien RC loopback tanpa dependensi HTTP:** klien kecil di atas `tokio::net::TcpStream` yang hanya menerima `127.0.0.1`, batas respons 1 MiB, dan timeout 3 detik. Secara struktural mencegah SSRF.
- **ADR-004 BYOK OAuth:** tidak ada kredensial bawaan di repositori; pengguna memakai OAuth Client sendiri.
- **ADR-005 Tema aman untuk renderer CPU:** tanpa bayangan beralpha dan tanpa latar tombol transparan agar tidak terjadi penggelapan berulang saat hover pada renderer `tiny-skia`.
- **ADR-006 Fokus pada virtual drive realtime:** fitur BiSync terjadwal dihapus agar aplikasi fokus dan lebih sederhana.
