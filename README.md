# Patchfly Updater

Native updater library untuk Patchfly. Handles runtime patching of Flutter engine binary via bsdiff.

**Supported platforms:**
- 🤖 **Android** — patches `libapp.so` → compiled as `.so` (JNI)
- 🍎 **iOS** — patches `App.framework/App` → compiled as `.xcframework` (static lib + C header)

## Cara kerja

### Android
```
[APK boot]
  └─ PatchflyApplication.attachBaseContext()
       └─ Java: shorebird_init()           ← set cache dir
       └─ Java: shorebird_update()         ← apply bsdiff patch
       └─ Java: shorebird_active_path()    ← get path to patched libapp.so
       └─ Java: set application_library_path
       └─ Engine loads patched libapp.so
```

### iOS
```
[App boot]
  └─ AppDelegate.didFinishLaunchingWithOptions()
       └─ Swift: shorebird_init()          ← set cache dir + bundle path
       └─ Swift: shorebird_update()        ← apply bsdiff patch
       └─ Swift: shorebird_active_path()   ← get path to patched App
       └─ Custom FlutterViewController     ← loads patched App.framework
```

## Prerequisites

### Common
```bash
# Rust toolchain (kalau belum)
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

### Android
```bash
# cargo-ndk (cross-compile helper)
cargo install cargo-ndk

# Android NDK (install via Android Studio SDK Manager)
export ANDROID_NDK_HOME="/path/to/ndk/XX.X.XXXXXXX"

# Rust targets untuk Android (4 ABI)
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android i686-linux-android
```

### iOS
```bash
# Xcode Command Line Tools
xcode-select --install

# Rust targets untuk iOS
rustup target add aarch64-apple-ios x86_64-apple-ios aarch64-apple-ios-sim
```

## Build

### Android

#### Opsi A — pakai script (recommended)
```bash
./build.sh release
```

Output: `dist/lib/<abi>/libpatchfly_updater.so`

#### Opsi B — manual
```bash
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64-linux-android -t i686-linux-android build --release
```

### iOS

#### Opsi A — pakai script (recommended)
```bash
./build_ios.sh release
```

Output:
```
dist/ios/
├── iphoneos/libpatchfly_updater.a              (arm64 device)
├── iphonesimulator/libpatchfly_updater.a        (arm64 + x86_64 sim)
└── libpatchfly_updater.xcframework              (universal)
```

#### Opsi B — manual
```bash
# Device (arm64)
cargo build --target aarch64-apple-ios --release

# Simulator (arm64)
cargo build --target aarch64-apple-ios-sim --release

# Simulator (x86_64)
cargo build --target x86_64-apple-ios --release

# Create fat lib for simulator
lipo -create \
  target/aarch64-apple-ios-sim/release/libpatchfly_updater.a \
  target/x86_64-apple-ios/release/libpatchfly_updater.a \
  -output dist/ios/iphonesimulator/libpatchfly_updater.a

# Create xcframework
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/libpatchfly_updater.a \
  -library dist/ios/iphonesimulator/libpatchfly_updater.a \
  -output dist/ios/libpatchfly_updater.xcframework
```

## Integrasi ke Flutter App

### Android

Taruh `.so` di `jniLibs/<abi>/`:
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

### iOS

1. Drag `dist/ios/libpatchfly_updater.xcframework` ke Xcode project
2. Di **Build Phases → Link Binary With Libraries**, add xcframework
3. Di **General → Frameworks, Libraries, and Embedded Content**, set "Embed & Sign"
4. Add `include/patchfly_updater.h` ke **Bridging Header**:
   ```objc
   // Runner-Bridging-Header.h
   #import "patchfly_updater.h"
   ```
5. Copy `ios/PatchflyUpdater.swift` ke `ios/Runner/`
6. Di `AppDelegate.swift`, call updater BEFORE Flutter engine starts:
   ```swift
   let updater = PatchflyUpdater.shared
   let version = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "0"
   updater.initialize(version: version)
   updater.update()
   if let path = updater.activePath {
       print("[Patchfly] Active engine: \(path)")
   }
   ```

## API

```c
// Init dengan parameter aplikasi
int shorebird_init(const char* release_version,
                   const char* cache_dir,
                   const char* libapp_dir);

// Apply patch + check active
int shorebird_update(void);

// Get path ke patched engine binary
const char* shorebird_active_path(void);
const char* shorebird_active_patch_number(void);

// Free string yang di-return oleh active_path/active_patch_number
void shorebird_free_string(char* s);
```

## Cache layout

Android (di-write oleh Android plugin saat apply):
```
<cacheDir>/patches/
└── <patchNumber>/
    ├── libapp.so            (full file — hasil extract/copy)
    └── libapp.so.sha256     (optional sidecar)
```

atau bsdiff delta:
```
<cacheDir>/patches/
└── <patchNumber>/
    └── patch.bin            (bsdiff 4.x format)
```

iOS:
```
<Caches>/shorebird_updater/patches/
└── <patchNumber>/
    ├── App                  (full file — hasil extract/copy)
    └── patch.bin            (bsdiff 4.x format)
```

`shorebird_update()` otomatis pilih yang terbaru (lexicographically max patch number).

## JNI binding (Android only)

Lihat `src/jni_shim.rs` untuk exported functions:
```
Java_dev_patchfly_PatchflyNative_nativeShorebirdInit
Java_dev_patchfly_PatchflyNative_nativeShorebirdUpdate
Java_dev_patchfly_PatchflyNative_nativeShorebirdActivePath
Java_dev_patchfly_PatchflyNative_nativeShorebirdActivePatchNumber
```

Sisi Kotlin ada di `../patchfly/sdk/android/src/main/kotlin/dev/patchfly/PatchflyNative.kt`.

## iOS Swift binding

Lihat `ios/PatchflyUpdater.swift` untuk Swift wrapper class.
Header C: `include/patchfly_updater.h`.

## Platform Differences

| Aspek | Android | iOS |
|-------|---------|-----|
| Build output | `.so` (cdylib) | `.xcframework` (static lib) |
| Engine binary | `libapp.so` | `App` (in App.framework) |
| Binary format | ELF | Mach-O |
| Logging | android_logger → logcat | oslog → Console.app |
| Bridging | JNI (jni crate) | C header → Swift bridging |
| Build tool | cargo-ndk | cargo + xcodebuild |

## Test

```bash
# Unit tests (Rust — run on desktop)
cargo test

# Build verify (Android)
cargo check --target aarch64-linux-android

# Build verify (iOS)
cargo check --target aarch64-apple-ios
```

## Troubleshooting

### Android

**`error: failed to find NDK`**
→ `export ANDROID_NDK_HOME=/path/to/ndk/XX.X.XXXXXXX`

**`cargo-ndk: command not found`**
→ `cargo install cargo-ndk`

**App crash: `UnsatisfiedLinkError: libpatchfly_updater.so`**
→ File .so belum di-bundle. Pastikan `jniLibs/<abi>/libpatchfly_updater.so` ada.

**Patch applied tapi app masih pakai bundled libapp.so**
→ Perlu engine fork untuk swap yang benar-benar aktif.

### iOS

**`error: failed to find aarch64-apple-ios`**
→ `rustup target add aarch64-apple-ios`

**Build error: `oslog` crate not found**
→ `cargo build` will auto-fetch. Pastikan internet available.

**`Unsupported architecture` dari xcframework**
→ Pastikan semua 3 target ter-build: `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `x86_64-apple-ios`.

**Patched App tidak di-load oleh Flutter**
→ Standard FlutterAppDelegate always loads from bundle. Perlu custom FlutterViewController untuk redirect engine path — lihat `ios/PatchflyUpdater.swift` bagian "Custom Engine Loading".

## Status

🚧 Phase 1 (PoC) — bsdiff apply to dummy file. Lihat [../patchfly/PROJECT_STATUS.md](../patchfly/PROJECT_STATUS.md) untuk status lengkap.
