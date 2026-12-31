# BoosterVPN (Rust + C++ NDK + Kotlin)

Aplikasi VPN Android ringan & cepat mirip HTTP Custom (support **32-bit `armeabi-v7a`** & **64-bit `arm64-v8a`**).

## Fitur
- **Protokol**: HTTP Payload, SSL/TLS (SNI), WebSocket Upgrade, Direct SSH/TCP, SOCKS5.
- **Template Payload**: `[host]`, `[host_port]`, `[crlf]`, `[cr]`, `[lf]`, `[ua]`, `[protocol]`, `[split]`.
- **Auto-Ping Asli**: TCP RTT langsung dari Rust core (ms real-time).
- **Full-Device VPN**: `VpnService` merutekan trafik semua aplikasi lewat TUN (`0.0.0.0/0`, `addDisallowedApplication` self).
- **Hemat Memori**: Rust core dengan `opt-level = "z"`, `lto = true`, `strip = true`, worker thread terbatas, plus C++ NDK `c++_static`.
- **UI Minimalis**: Material 3 Dark, indikator ping, Rx/Tx live, quick payload tags, simpan konfigurasi otomatis, live log.

## Build Otomatis (GitHub Actions)
1. Push folder ini ke repo GitHub (branch `main`).
2. Workflow `.github/workflows/build-apk.yml` otomatis meng-compile:
   - Rust `.so` (`arm64-v8a`, `armeabi-v7a`) dengan `16 KB` ELF alignment.
   - C++ NDK `libtun_bridge.so`.
   - APK Debug siap install (`boostervpn-debug-apk`).

## Build Lokal
```bash
cd rust_core
cargo ndk -t arm64-v8a -t armeabi-v7a -o ../app/src/main/jniLibs build --release
cd ..
gradle assembleDebug
```
