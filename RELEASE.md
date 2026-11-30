# 🚀 Release Notes — Kasir Jogan (v1.0.0)

**Tanggal Rilis:** Desember 2026  
**Status Proyek:** Stable / Production-Ready (Closed-Source)

## ✨ Fitur Utama (Core Features)
1. **Offline-First PWA (Progressive Web App):** 
   - Dapat diinstal langsung sebagai aplikasi di perangkat Android/iPhone atau diakses melalui browser.
   - Tetap dapat beroperasi penuh secara *offline* berkat dukungan *Service Worker*.
2. **Manajemen Transaksi & Keuangan Real-Time:**
   - Perhitungan otomatis Total Omzet, Harga Pokok Penjualan (HPP), dan Laba Kotor (*Gross Profit*).
   - Fitur ekspor laporan transaksi ke format CSV untuk keperluan audit keuangan.
   - Dukungan cetak struk langsung (*Thermal Printer 58mm*).
3. **Sinkronisasi Dua Arah Google Sheets:**
   - Pencatatan transaksi otomatis ke Google Spreadsheet via Web App (`doPost`).
   - Fitur *"Tarik dari Sheets"* untuk memperbarui daftar menu secara dinamis langsung dari database cloud (`doGet`).
   - Sistem antrean pintar (*Pending Queue*) di `localStorage` untuk mengamankan data transaksi saat internet terputus.

## 🔒 Keamanan & Kontrol Akses (Security Updates)
- **Autentikasi PIN Kasir Terpusat:** Mengamankan halaman kasir dari akses tidak berwenang menggunakan PIN 4-digit (`2432`).
- **Validasi Ketat & Anti-Bypass:** Halaman kasir disembunyikan secara mutlak (`display: none`) saat pertama kali dimuat dan hanya terbuka jika PIN yang dimasukkan benar.
- **Perlindungan Sesi:** Menggunakan `sessionStorage` agar kasir tidak perlu memasukkan ulang PIN secara terus-menerus selama sesi aktif.

## 📦 Informasi Teknis
- **Frontend:** HTML5, Tailwind CSS (CDN), Vanilla JavaScript.
- **Backend:** Google Apps Script (JavaScript) + Google Sheets.
- **Deployment:** GitHub Pages (Static Hosting).
