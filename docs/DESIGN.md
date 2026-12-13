# Desain UI/UX: Linux Cloud Drive

## Prinsip

- Dashboard cloud drive yang tenang dan mudah dipindai, tersedia dalam **Dark Mode** (default) dan **Light Mode**.
- Satu fokus utama per layar: kartu drive dan status sinkronisasi.
- Semua tombol berfungsi (tidak ada kontrol mati); state kosong, loading, dan error ditampilkan eksplisit.
- Kontras teks memenuhi WCAG AA (`>= 4.5:1` teks normal).
- Dials: `ENERGY 2 / RHYTHM 2 / MOTION 1`.

## Tata Letak

| Area | Isi |
|---|---|
| Sidebar kiri (`238px`) | Brand, menu `OVERVIEW` (Home, All Files, Activity & Logs, Settings), `DEVICES & DRIVES` live, tombol `+ Add Cloud Account`, ringkasan `Total Cloud Storage`, status `FUSE3` |
| Top bar | Pencarian, `+ Add Account`, `Upload`, `Mount All` / `Unmount All`, `Scan Drives`, `Settings`, pengalih tema, jumlah akun |
| Home | `Devices and Connected Drives` (grid 2 kolom, sakelar `Compact View`), banner status, `Real-time Sync & Storage Monitor`, `Recent Cloud Activity & Logs` |
| Status bar | Jumlah item, status backup realtime, status FUSE3, kecepatan transfer |

## Token Warna

| Token | Dark | Light |
|---|---|---|
| Canvas | `#0B0D11` | `#F6F8FB` |
| Sidebar / Card | `#0E1117` / `#12161F` | `#FFFFFF` / `#FFFFFF` |
| Border card | `#20293A` | `#DCE3EE` |
| Teks utama | `#F3F6FA` | `#0F172A` |
| Teks sekunder / muted | `#CBD5E1` / `#94A3B8` | `#334155` / `#526075` |
| Aksen | `#2563EB` (teks aksen `#60A5FA`) | `#2563EB` (teks aksen `#1D4ED8`) |
| Progress bar | `#3B82F6`, merah `#EF4444` saat `>= 90%` | `#2563EB`, merah `#DC2626` saat `>= 90%` |
| Sukses / Peringatan / Bahaya | `#4ADE80` / `#FBBF24` / `#F87171` | `#15803D` / `#B45309` / `#C81E1E` |

## Penamaan Drive

Format wajib: `<Nama Akun> <Jenis Cloud> (<Urutan>)`, contoh `Kerja Google Drive (A)`. Urutan diberikan otomatis (`A`, `B`, `C`, ...) dan tetap stabil walau akun lain dihapus. Disk lokal tampil sebagai `Local Disk (System)`.

## Catatan Renderer

Pada sesi tanpa GPU (misalnya XRDP), aplikasi memakai renderer CPU `tiny-skia`. Seluruh style memakai warna latar solid tanpa bayangan beralpha untuk mencegah artefak penggelapan saat kursor bergerak.
