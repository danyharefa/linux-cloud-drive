# Product Requirements Document (PRD): Linux Cloud Drive

## 1. Ringkasan

Linux Cloud Drive memungkinkan pengguna menghubungkan beberapa akun cloud (lebih dari satu akun per penyedia) dan memakainya seperti drive lokal. File yang disimpan di folder drive tersinkron ke cloud secara realtime, dan perubahan di cloud dapat langsung diakses dari komputer.

## 2. Target Pengguna

- Pengguna Linux desktop (XFCE, GNOME, KDE, Arch, Ubuntu, Debian, Fedora) yang ingin pengalaman seperti Google Drive for Desktop.
- Pengguna dengan banyak akun cloud (pribadi, kerja, arsip) yang butuh satu tempat terpusat.

## 3. Ruang Lingkup

### Termasuk
- Penyedia: **Google Drive**, **TeraBox** (via bridge WebDAV lokal), **OneDrive**, **Server NAS** (WebDAV).
- Banyak akun sekaligus, masing-masing di-mount sebagai drive tersendiri dengan label `<Nama Akun> <Jenis Cloud> (<Urutan>)`.
- Sinkronisasi realtime dua arah melalui VFS write-back dan polling perubahan cloud.
- Kapasitas live per akun dan `Local Disk (System)`.
- Dashboard Dark & Light Mode, explorer file bawaan (buat folder, upload, download), log aktivitas.
- BYOK Google OAuth Client melalui Settings atau environment variable.
- Integrasi bookmark file manager GTK.

### Tidak Termasuk
- BiSync terjadwal antar folder (dihapus agar aplikasi fokus).
- Server/backend milik proyek, akun pengguna terpusat, telemetry.
- Mengunduh biner pihak ketiga secara otomatis.
- Fitur berbagi file (*Shared with Me*) karena belum ada dukungan backend nyata.

## 4. Kebutuhan Fungsional

| ID | Kebutuhan |
|---|---|
| FR-01 | Pengguna dapat menambah, me-rename, me-mount, unmount, reconnect, dan menghapus akun cloud |
| FR-02 | Setiap akun mendapat slot urutan unik `A`..`Z` secara otomatis |
| FR-03 | File yang ditulis ke folder mount terunggah otomatis ke cloud |
| FR-04 | Kapasitas akun diperbarui setelah upload selesai dan setiap 30 detik |
| FR-05 | Pengguna dapat mengganti tema Dark/Light dan preferensi tersimpan |
| FR-06 | Menghapus akun meminta konfirmasi eksplisit dan tidak menghapus file cloud |
| FR-07 | Pengguna dapat memakai OAuth Client sendiri (BYOK) |

## 5. Kebutuhan Non-Fungsional

| ID | Kebutuhan |
|---|---|
| NFR-01 | Tidak ada secret yang di-hardcode atau dicetak ke log |
| NFR-02 | Semua proses eksternal dijalankan tanpa shell dengan argumen terpisah |
| NFR-03 | Kontrol engine hanya melalui `127.0.0.1` dengan autentikasi acak per sesi |
| NFR-04 | Kontras UI memenuhi WCAG AA |
| NFR-05 | `cargo test` dan `cargo clippy --all-targets -- -D warnings` lulus tanpa error |

## 6. Kriteria Sukses

- Pengguna bisa menghubungkan akun pertama dan melihat drive ter-mount dalam waktu kurang dari 3 menit setelah OAuth Client siap.
- File baru di folder drive muncul di cloud dalam hitungan detik setelah file ditutup.
