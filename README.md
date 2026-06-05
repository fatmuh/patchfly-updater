# Patchfly Updater

Native updater library (`libpatchfly_updater.so`) untuk Patchfly. Handles runtime patching of `libapp.so` di Android apps pakai bsdiff.

## Cara kerja

```
[APK boot]
  └─ PatchflyApplication.attachBaseContext()
       └─ Java: shorebird_init()           ← set cache dir
       └─ Java: shorebird_update()         ← apply bsdiff patch
       └─ Java: shorebird_active_path()    ← get path to patched libapp.so
       └─ Java: set application_library_path
       └─ Engine loads patched libapp.so
```

## Prerequisites (sekali)

```bash
# 1. Rust toolchain (kalau belum)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 2. cargo-ndk (cross-compile helper)
cargo install cargo-ndk

# 3. Android NDK (install via Android Studio SDK Manager,
#    atau download manual dari https://developer.android.com/ndk/downloads)
#    Set env var:
export ANDROID_NDK_HOME="C:/Users/FM/AppData/Local/Android/Sdk/ndk/28.2.13676358"
# (sesuaikan versi NDK dengan yang terinstall di mesin Anda)

# 4. Rust target untuk Android (4 ABI)
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android i686-linux-android
```

## Build

### Opsi A — pakai script (recommended)

```bash
cd D:/Personal/patchfly/patchfly-updater
./build.sh release
```

Output otomatis di-copy ke `dist/lib/<abi>/libpatchfly_updater.so`:

```
dist/lib/
├── arm64-v8a/libpatchfly_updater.so
├── armeabi-v7a/libpatchfly_updater.so
├── x86_64/libpatchfly_updater.so
└── x86/libpatchfly_updater.so
```

### Opsi B — manual (kalau mau lihat proses-nya)

```bash
cd D:/Personal/patchfly/patchfly-updater

cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -t x86 build --release
```

Output ada di:
```
target/aarch64-linux-android/release/libpatchfly_updater.so
target/armv7-linux-androideabi/release/libpatchfly_updater.so
target/x86_64-linux-android/release/libpatchfly_updater.so
target/i686-linux-android/release/libpatchfly_updater.so
```

## Integrasi ke Flutter / Android app

Setelah `.so` ter-build, taruh di `jniLibs/<abi>/` di Android module app Anda:

```
your_app/
└── android/
    └── app/
        └── src/
            └── main/
                └── jniLibs/
                    ├── arm64-v8a/libpatchfly_updater.so
                    ├── armeabi-v7a/libpatchfly_updater.so
                    ├── x86_64/libpatchfly_updater.so
                    └── x86/libpatchfly_updater.so
```

### Otomatis (kalau pakai `build.sh`):

```bash
cd D:/Personal/patchfly/patchfly-updater
./build.sh release

# Copy ke test app
APP=../Mobile/test/patchfly
mkdir -p "$APP/android/app/src/main/jniLibs"
cp dist/lib/arm64-v8a/libpatchfly_updater.so    "$APP/android/app/src/main/jniLibs/arm64-v8a/"
cp dist/lib/armeabi-v7a/libpatchfly_updater.so  "$APP/android/app/src/main/jniLibs/armeabi-v7a/"
cp dist/lib/x86_64/libpatchfly_updater.so       "$APP/android/app/src/main/jniLibs/x86_64/"
cp dist/lib/x86/libpatchfly_updater.so          "$APP/android/app/src/main/jniLibs/x86/"
```

### Pakai symlink (development only — biar rebuild Rust auto-reflected):

```bash
APP=../Mobile/test/patchfly
mkdir -p "$APP/android/app/src/main/jniLibs"
ln -sf "$(pwd)/dist/lib/arm64-v8a/libpatchfly_updater.so"    "$APP/android/app/src/main/jniLibs/arm64-v8a/libpatchfly_updater.so"
ln -sf "$(pwd)/dist/lib/armeabi-v7a/libpatchfly_updater.so"  "$APP/android/app/src/main/jniLibs/armeabi-v7a/libpatchfly_updater.so"
ln -sf "$(pwd)/dist/lib/x86_64/libpatchfly_updater.so"       "$APP/android/app/src/main/jniLibs/x86_64/libpatchfly_updater.so"
ln -sf "$(pwd)/dist/lib/x86/libpatchfly_updater.so"          "$APP/android/app/src/main/jniLibs/x86/libpatchfly_updater.so"
```

## Build APK (Flutter)

```bash
cd /path/to/your_flutter_app
flutter pub get
flutter build apk --release --split-per-abi
# Output: build/app/outputs/flutter-apk/app-{abi}-release.apk
```

APK sudah include `libpatchfly_updater.so` di `lib/<abi>/` (otomatis di-bundle sama Flutter build).

## API

```c
// Init dengan parameter aplikasi
int shorebird_init(const char* release_version,
                   const char* cache_dir,
                   const char* libapp_dir);

// Apply patch + check active
int shorebird_update(void);

// Get path ke patched libapp.so
const char* shorebird_active_path(void);
const char* shorebird_active_patch_number(void);

// Free string yang di-return oleh active_path/active_patch_number
void shorebird_free_string(char* s);
```

## Cache layout (di-write oleh Android plugin saat apply)

```
<cacheDir>/patches/
└── <patchNumber>/
    ├── libapp.so            (full file — hasil extract/copy)
    └── libapp.so.sha256     (optional sidecar)
```

atau kalau pakai bsdiff delta:

```
<cacheDir>/patches/
└── <patchNumber>/
    └── patch.bin            (bsdiff 4.x format)
```

`shorebird_update()` otomatis pilih yang terbaru (lexicographically max patch number).

## JNI binding (kalau mau expose langsung dari Java/Kotlin)

Lihat `src/jni_shim.rs` untuk exported functions:

```
Java_dev_patchfly_PatchflyNative_nativeShorebirdInit
Java_dev_patchfly_PatchflyNative_nativeShorebirdUpdate
Java_dev_patchfly_PatchflyNative_nativeShorebirdActivePath
Java_dev_patchfly_PatchflyNative_nativeShorebirdActivePatchNumber
```

Sisi Kotlin ada di `../patchfly/sdk/android/src/main/kotlin/dev/patchfly/PatchflyNative.kt`.

## Test

```bash
# Unit tests (Rust)
cargo test

# Build verify
cargo check --target aarch64-linux-android
```

## Troubleshooting

**`error: failed to find NDK`**
→ `export ANDROID_NDK_HOME=/path/to/ndk/XX.X.XXXXXXX`

**`cargo-ndk: command not found`**
→ `cargo install cargo-ndk`

**App crash: `UnsatisfiedLinkError: libpatchfly_updater.so`**
→ File .so belum di-bundle di APK. Cek `apk-analyzer` atau:
```bash
unzip -l app-release.apk | grep patchfly
```
Kalau kosong, .so tidak ke-include. Pastikan `jniLibs/<abi>/libpatchfly_updater.so` ada.

**App crash: `dlopen failed: cannot locate symbol`**
→ ABI mismatch. Cek device ABI:
```bash
adb shell getprop ro.product.cpu.abi
```
Pastikan `libpatchfly_updater.so` ada di `jniLibs/<abi>/` yang sesuai.

**Patch applied tapi app masih pakai bundled libapp.so**
→ Lihat [../patchfly/docs/ANDROID_INTEGRATION.md](../patchfly/docs/ANDROID_INTEGRATION.md) § "What doesn't work" — perlu engine fork untuk swap yang benar-benar aktif.

## Status

🚧 Phase 1 (PoC) — bsdiff apply to dummy file. Lihat [../patchfly/PROJECT_STATUS.md](../patchfly/PROJECT_STATUS.md) untuk status lengkap.
