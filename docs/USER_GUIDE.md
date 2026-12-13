# Panduan Pengguna: Linux Cloud Drive

## 1. Instalasi

Lihat bagian **Prasyarat** dan **Build & Jalankan** di [README](../README.md). Setelah build, jalankan:

```bash
./target/release/linux-cloud-drive
```

## 2. Siapkan OAuth Client (BYOK) untuk Google Drive

1. Buka Google Cloud Console, buat atau pilih project.
2. Aktifkan **Google Drive API**.
3. Di **Google Auth Platform > Audience**, tambahkan email Google Anda sebagai **Test user**.
4. Di **Clients > Create client**, pilih **Desktop app**, lalu **Download JSON**.
5. Di aplikasi: **Settings > Google Cloud OAuth Console > Import client_secret_*.json**.

Indikator hijau `Custom Google Cloud OAuth active` menandakan BYOK aktif. Client Secret selalu ditampilkan tersamar.

## 3. Menambah Akun

1. Klik **+ Add Account**.
2. Pilih **Google Drive**, **TeraBox**, **OneDrive**, atau **Server NAS**.
3. Isi **Account Name** (contoh `Kerja`). Pratinjau label tampil seperti `Kerja Google Drive (B)`.
4. Google Drive / OneDrive: klik **Connect & Authorize**, selesaikan login di browser (batas 15 menit). Jika browser tidak tersedia, gunakan mode **Paste Token**.
5. TeraBox: isi endpoint bridge WebDAV lokal (default `http://127.0.0.1:5244/dav/terabox`), username, dan password.
6. Server NAS: isi URL WebDAV NAS, username, dan password atau app token.

## 4. Memakai Drive

- Klik **Open Drive** untuk melihat isi drive di aplikasi, atau **File Manager** untuk membukanya di file manager sistem.
- Simpan atau salin file ke folder drive (`~/CloudDrives/<Jenis Cloud>/<Nama Akun>`); file terunggah otomatis.
- Gunakan **New Folder**, **Upload**, dan **Download** dari explorer bawaan.
- **Rename** mengganti nama akun tanpa memutus mount.
- **Mount All / Unmount All** di top bar untuk semua akun sekaligus.

## 5. Tema & Tampilan

- Tombol **Light / Dark** di top bar atau sakelar di **Settings > Appearance & Theme**.
- Sakelar **Compact View** di Home untuk kartu drive yang lebih ringkas.

## 6. Pemecahan Masalah

| Gejala | Solusi |
|---|---|
| `FUSE3 Missing` | Instal paket `fuse3` dan pastikan `/dev/fuse` tersedia |
| `Sign-in Required` pada kartu akun | Klik **Reconnect** dan login ulang |
| Folder mount tidak kosong | Pilih folder mount kosong agar file lokal tidak tersembunyi |
| Browser OAuth tidak terbuka | Pasang browser (Chromium/Firefox) atau gunakan mode **Paste Token** |
| Kuota tidak tampil | Klik **Scan Drives** atau tekan `F5` |

## 7. Pintasan Keyboard

| Tombol | Aksi |
|---|---|
| `Ctrl+F` | Fokus pencarian |
| `Ctrl+N` | Tambah akun |
| `F5` / `Ctrl+R` | Refresh |
| `Alt+Left` / `Alt+Right` / `Alt+Up` | Navigasi explorer |
| `Enter` | Buka drive terpilih |
| `Esc` | Tutup dialog / batal |
