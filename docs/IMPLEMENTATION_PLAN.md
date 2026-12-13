# Status Implementasi & Roadmap: Linux Cloud Drive

## Status Saat Ini (`0.1.0`)

| Area | Status |
|---|---|
| Multi-akun Google Drive, TeraBox (bridge WebDAV), OneDrive, Server NAS | Selesai |
| Slot drive berurutan & format label `<Nama Akun> <Jenis Cloud> (<Urutan>)` | Selesai |
| Realtime mount VFS (write-back 5 detik, poll 15 detik) | Selesai, diuji di Ubuntu 24.04 ARM64 |
| Kapasitas live akun & `Local Disk (System)` | Selesai |
| Dashboard Dark & Light Mode, grafik sync SVG, log aktivitas | Selesai |
| Explorer bawaan (buat folder, upload, download) | Selesai |
| BYOK Google OAuth Client | Selesai |
| Rename akun inline | Selesai |
| Integrasi bookmark file manager GTK | Selesai |
| BiSync terjadwal | Dihapus dari ruang lingkup |

## Verifikasi Kualitas

- `cargo test`: 21 tes lulus.
- `cargo clippy --all-targets -- -D warnings`: tanpa error.
- Uji live: mount Google Drive, tulis file ke folder mount, file muncul di cloud, file uji dihapus kembali.

## Roadmap

1. Uji langsung di Arch Linux dan sesi Wayland (GNOME, KDE, Hyprland).
2. Kompilasi dan uji target Windows (WinFsp), termasuk kapasitas disk lokal lewat `GetDiskFreeSpaceExW`.
3. Sinkronisasi bookmark KDE Dolphin (`user-places.xbel`).
4. Paket distribusi: `PKGBUILD` (AUR), `.deb`, dan AppImage.
5. Opsi Server NAS berbasis SMB/SFTP untuk NAS tanpa WebDAV.
6. Pembaruan dependensi GUI saat `iced` upstream merilis versi dengan `lru >= 0.16.3`.
