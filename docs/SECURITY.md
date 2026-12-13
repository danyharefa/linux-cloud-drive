# Model Keamanan & Ancaman: Linux Cloud Drive

Kebijakan pelaporan kerentanan dan daftar data lokal ada di [SECURITY.md](../SECURITY.md). Dokumen ini menjelaskan model ancaman teknis.

## 1. Aset & Trust Boundary

- **Aset:** token OAuth akun cloud, OAuth Client Secret milik pengguna (BYOK), kredensial WebDAV/NAS, file pengguna di folder mount dan di cloud.
- **Trust boundary:** input GUI, file konfigurasi lokal, output teks proses engine, port RC loopback `127.0.0.1:<port>`, URL endpoint WebDAV yang diisi pengguna.

## 2. Ancaman Utama & Mitigasi

| Ancaman | Dampak | Mitigasi |
|---|---|---|
| Kebocoran kredensial ke daftar proses (`ps aux`) atau log | Akun cloud dibajak proses lokal lain | Kredensial dikirim lewat body JSON loopback dan environment proses anak; semua log melewati `redact_secrets` |
| Akses tidak sah ke port RC engine | Proses lokal lain mengendalikan mount | RC hanya di `127.0.0.1`, port acak, Basic Auth acak per sesi |
| *Flag / argument injection* ke engine | Eksekusi opsi berbahaya | `validate_remote_name` (`[a-zA-Z0-9_-]`, maks 48, tidak diawali `-`), argumen dipisah `--`, tanpa shell |
| SSRF dari klien HTTP internal | Akses ke layanan internal | Klien RC hanya menerima `Ipv4Addr::LOCALHOST`, batas respons 1 MiB, timeout 3 detik |
| Mount menimpa / menyembunyikan file lokal | Kehilangan akses data lokal | Folder mount wajib kosong, path kanonis divalidasi |
| Data belum ter-upload saat aplikasi ditutup | File baru tidak sampai ke cloud | Flush VFS lewat RC sebelum keluar, fallback `fusermount3 -u` / `-uz`, proses anak ikut berhenti (`PR_SET_PDEATHSIG` / Job Object) |
| Penghapusan akun tidak sengaja | Konfigurasi hilang | Dialog konfirmasi dengan centang kesadaran; file di cloud tidak pernah dihapus |
| Secret ter-commit ke Git | Kredensial bocor publik | `.gitignore` memblokir `.env*`, `client_secret*.json`, `google-oauth.json`, file `*.conf` engine, `accounts.json`, kunci privat |

## 3. Kontrol OWASP ASVS yang Diterapkan

| Kontrol | Implementasi |
|---|---|
| SEC-ENV-01 | Tidak ada kredensial default atau hardcoded; BYOK lewat file `0600` atau environment |
| SEC-LOG-01 | Redaksi `Authorization`, `client_secret`, `token`, `password`, `refresh_token`, `GOCSPX-*` |
| SEC-VAL-01 | Validasi nama remote, URL `http/https`, panjang dan karakter OAuth Client |
| SEC-INJ-02 | `Command::new(bin)` langsung, tanpa `sh`/`cmd`/`powershell` |
| SEC-SSRF-01 | Klien RC loopback-only |
| SEC-PATH-01 | Validasi path mount kanonis dan penolakan null byte |
| SEC-DEP-02 | Pemindaian `Cargo.lock` terhadap OSV/RustSec sebelum rilis |

## 4. Risiko Residual

- Token OAuth disimpan engine sinkronisasi di file konfigurasinya sebagai teks dengan izin `0600`. Pengguna dengan akses ke akun OS yang sama dapat membacanya.
- Beberapa dependensi transitif dari toolkit GUI berstatus *unmaintained* (lihat SECURITY.md).
- Dukungan Windows belum dikompilasi dan diuji.
