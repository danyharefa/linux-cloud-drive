# Linux Cloud Drive

Aplikasi desktop **100% Rust** (`iced 0.13`) untuk menghubungkan beberapa akun cloud sekaligus dan memakainya seperti drive lokal dengan **sinkronisasi realtime**. Setiap akun tampil sebagai drive tersendiri di dashboard dan file manager.

> [!IMPORTANT]
> **Catatan Penting Sebelum Memakai**
> - **BYOK (Bring Your Own Key):** repositori ini tidak berisi API key atau OAuth secret apa pun. Gunakan OAuth Client Google Cloud milik Anda sendiri (lihat [Setup BYOK](#setup-byok-google-drive)).
> - **Jangan pernah commit** file `.env`, `client_secret_*.json`, `google-oauth.json`, file `*.conf` engine, atau `accounts.json`. Semua pola ini sudah diblokir di `.gitignore`.
> - **Data tetap di komputer Anda.** Tidak ada server, telemetry, maupun analytics milik proyek ini.
> - **Menghapus akun di aplikasi tidak menghapus file di cloud.** Hanya konfigurasi lokal yang dihapus setelah konfirmasi.
> - Laporkan masalah keamanan secara privat sesuai [SECURITY.md](SECURITY.md), bukan lewat Issue publik.

---

## Fitur

- **Multi-akun & multi-cloud:** Google Drive, TeraBox, OneDrive, dan Server NAS (WebDAV) dalam satu aplikasi.
- **Penamaan drive berurutan:** setiap akun tampil sebagai `<Nama Akun> <Jenis Cloud> (<Urutan>)`, misalnya `Kerja Google Drive (A)`, `Pribadi OneDrive (B)`, dengan tombol **Rename** inline.
- **Sinkronisasi realtime:** file yang disimpan di folder drive diunggah otomatis ke cloud (write-back 5 detik), perubahan dari cloud ditarik setiap 15 detik.
- **Kapasitas live:** kapasitas terpakai dan sisa setiap akun serta `Local Disk (System)` diperbarui otomatis.
- **Dashboard Dark & Light Mode:** kartu `Devices and Connected Drives`, grafik `Real-time Sync & Storage Monitor`, tabel `Recent Cloud Activity & Logs`, pencarian cepat, dan mode tampilan ringkas.
- **Integrasi file manager:** drive yang ter-mount otomatis muncul di sidebar Thunar, GNOME Files, Nemo, dan file manager berbasis GTK.
- **Explorer bawaan:** jelajahi isi drive, buat folder, upload, dan download langsung dari aplikasi.

## Status Platform

| Platform | Status |
|---|---|
| Ubuntu 24.04 (ARM64, XFCE, XRDP) | Diuji langsung |
| Arch Linux, Debian, Fedora, distro modern lain (X11/Wayland) | Didukung secara kode, belum diuji langsung |
| Windows 10/11 (WinFsp) | Eksperimental, belum dikompilasi dan diuji |

## Prasyarat

| Komponen | Keterangan |
|---|---|
| Rust toolchain stabil | `rustup` / `cargo` |
| Engine sinkronisasi CLI | Proses terpisah di `PATH` (nama biner didefinisikan di `src/engine/binary.rs`), atau atur path kustom di **Settings** |
| FUSE3 | `fuse3` / `fusermount3` untuk mount drive di Linux |
| Library X11/Wayland | `libxkbcommon-x11` (dan `xdg-desktop-portal` untuk dialog file) |

Contoh instalasi:

```bash
# Ubuntu / Debian
sudo apt install fuse3 libxkbcommon-x11-0 xdg-desktop-portal-gtk

# Arch Linux
sudo pacman -S rust fuse3 libxkbcommon-x11 xdg-desktop-portal xdg-desktop-portal-gtk
```

## Build & Jalankan

```bash
git clone https://github.com/danyharefa/linux-cloud-drive.git
cd linux-cloud-drive
cargo build --release
./target/release/linux-cloud-drive
```

Verifikasi kualitas:

```bash
cargo test
cargo clippy --all-targets -- -D warnings
```

## Setup BYOK (Google Drive)

1. Buka [Google Cloud Console](https://console.cloud.google.com/), buat atau pilih project.
2. Aktifkan **Google Drive API**.
3. Di **Google Auth Platform > Audience**, tambahkan email Google Anda sebagai **Test user**.
4. Di **Clients > Create client**, pilih **Desktop app**, lalu **Download JSON**.
5. Di aplikasi, buka **Settings > Google Cloud OAuth Console > Import client_secret_*.json**.

Kredensial disimpan lokal di `~/.config/linux-cloud-drive/google-oauth.json` dengan izin `0600`. Alternatif: gunakan environment variable sesuai [`.env.example`](.env.example).

## Menambah Akun

1. Klik **+ Add Account**.
2. Pilih jenis cloud: **Google Drive**, **TeraBox**, **OneDrive**, atau **Server NAS**.
3. Isi nama akun (contoh `Kerja`), lalu klik **Connect & Authorize** dan selesaikan login di browser.
4. Drive otomatis ter-mount di `~/CloudDrives/<Jenis Cloud>/<Nama Akun>` dan muncul di dashboard.

**TeraBox:** dihubungkan melalui bridge WebDAV lokal tepercaya (misalnya OpenList/AList di `http://127.0.0.1:5244/dav/terabox`).
**Server NAS:** isi URL WebDAV NAS Anda (Synology, QNAP, TrueNAS, Nextcloud, dan sejenisnya).

## Struktur Proyek

```text
src/
  main.rs              Entry point & pemilihan renderer
  accounts.rs          Model akun, pengaturan, BYOK OAuth, penyimpanan JSON atomik
  history.rs           Riwayat log aktivitas
  security.rs          Validasi input & redaksi secret
  tray.rs              System tray
  platform/            Integrasi Linux (FUSE3, GTK bookmarks) & Windows (WinFsp)
  engine/              Engine: akun, browser file, mount manager, klien RC loopback
  ui/                  Dashboard, sidebar, explorer, logs, settings, tema Dark/Light
docs/                  Arsitektur, desain, PRD, panduan pengguna, model keamanan
```

Dokumentasi lengkap: [Arsitektur](docs/ARCHITECTURE.md) | [Desain](docs/DESIGN.md) | [PRD](docs/PRD.md) | [Panduan Pengguna](docs/USER_GUIDE.md) | [Model Keamanan](docs/SECURITY.md) | [Status & Roadmap](docs/IMPLEMENTATION_PLAN.md)

## Privasi & Keamanan

Lihat [SECURITY.md](SECURITY.md) untuk kebijakan keamanan, daftar file lokal yang disimpan, hasil audit rilis, dan cara melaporkan kerentanan.

## Kredit

- [iced](https://iced.rs/) (MIT) sebagai toolkit GUI.

## Lisensi

Lisensi belum ditetapkan oleh pemilik repositori. Tanpa file `LICENSE`, seluruh hak cipta tetap dimiliki penulis.
