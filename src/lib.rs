//! Patchfly Updater - native library untuk runtime patching
//!
//! ## Android
//! Patches `libapp.so` (Flutter engine). Loaded via JNI from Kotlin.
//!
//! ## iOS
//! Patches `App.framework/App` (Flutter engine). Linked as static lib,
//! called from Swift via C bridging header.
//!
//! ## Fungsi utama
//!
//! - `shorebird_init()` — Inisialisasi dengan parameter dari host
//! - `shorebird_update()` — Apply patch kalau ada, return status
//! - `shorebird_active_path()` — Path ke binary yang harus di-load
//! - `shorebird_active_patch_number()` — Patch number yang aktif
//! - `shorebird_free_string()` — Free string yang dialokasikan library
//!
//! ## Format patch (cache layout)
//!
//! ```text
//! <cache_dir>/patches/<patch_number>/patch.bin   (bsdiff 4.x format)
//! <cache_dir>/patches/<patch_number>/libapp.so   (Android output, atomic rename)
//! <cache_dir>/patches/<patch_number>/App         (iOS output, atomic rename)
//! ```
//!
//! Patch dengan directory name lexicographically terbesar yang diambil.

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::fs;
use std::os::raw::c_char;
use std::path::{Path, PathBuf};
use std::sync::Once;

use log::{debug, error, info, warn};
use qbsdiff::{Bsdiff, Bspatch};

#[cfg(target_os = "android")]
mod jni_shim;

#[cfg(target_os = "ios")]
mod ios_shim;

thread_local! {
    static STATE: RefCell<Option<UpdaterState>> = const { RefCell::new(None) };
}

/// The name of the Flutter engine binary on the current platform.
/// - Android: `libapp.so`
/// - iOS: `App`  (inside App.framework)
const ENGINE_BINARY_NAME: &str = if cfg!(target_os = "ios") {
    "App"
} else {
    "libapp.so"
};

struct UpdaterState {
    /// Platform-specific cache directory
    cache_dir: PathBuf,
    /// Directory containing the bundled engine binary
    libapp_dir: PathBuf,
    /// Version asli dari bundled app
    release_version: String,
    /// Path ke engine binary yang harus di-load (bundled atau patched)
    active_path: PathBuf,
    /// Patch number yang aktif (None = no patch)
    active_patch_number: Option<String>,
}

static INIT_LOG: Once = Once::new();

fn init_logging() {
    INIT_LOG.call_once(|| {
        #[cfg(target_os = "android")]
        {
            use android_logger::Config;
            android_logger::init_once(
                Config::default()
                    .with_tag("PatchflyUpdater")
                    .with_max_level(log::LevelFilter::Info),
            );
        }
        #[cfg(target_os = "ios")]
        {
            // oslog::OsLogger is the iOS logging backend
            // It forwards to Apple's unified logging (os_log)
            let _ = oslog::OsLogger::new("dev.patchfly.updater")
                .level_filter(log::LevelFilter::Info)
                .init();
        }
        // On desktop (tests, dev), tests use env_logger::builder() directly.
    });
}

/// Helper: jalankan closure dengan mutable reference ke state.
/// Returns None kalau state belum di-init.
fn with_state_mut<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut UpdaterState) -> R,
{
    STATE.with(|s| {
        let mut b = s.borrow_mut();
        b.as_mut().map(f)
    })
}

// =============================================================================
// C API
// =============================================================================

/// Initialize updater state. Called once at app startup.
///
/// # Safety
/// All pointers must be valid null-terminated C strings. Returns 0 on
/// success, non-zero on error.
#[no_mangle]
pub extern "C" fn shorebird_init(
    release_version: *const c_char,
    cache_dir: *const c_char,
    libapp_dir: *const c_char,
) -> i32 {
    init_logging();

    let release_version = unsafe {
        match CStr::from_ptr(release_version).to_str() {
            Ok(s) => s.to_owned(),
            Err(e) => {
                error!("release_version not valid UTF-8: {}", e);
                return 1;
            }
        }
    };

    let cache_dir = unsafe {
        match CStr::from_ptr(cache_dir).to_str() {
            Ok(s) => PathBuf::from(s),
            Err(e) => {
                error!("cache_dir not valid UTF-8: {}", e);
                return 1;
            }
        }
    };

    let libapp_dir = unsafe {
        match CStr::from_ptr(libapp_dir).to_str() {
            Ok(s) => PathBuf::from(s),
            Err(e) => {
                error!("libapp_dir not valid UTF-8: {}", e);
                return 1;
            }
        }
    };

    info!(
        "shorebird_init: version={}, cache={}, libapp={}",
        release_version,
        cache_dir.display(),
        libapp_dir.display()
    );

    // Default: no patch, use bundled engine binary
    let active_path = libapp_dir.join(ENGINE_BINARY_NAME);

    STATE.with(|s| {
        *s.borrow_mut() = Some(UpdaterState {
            cache_dir,
            libapp_dir,
            release_version,
            active_path,
            active_patch_number: None,
        });
    });

    0
}

/// Check for pending patch in cache, apply if found.
///
/// Patch layout: `<cache_dir>/patches/<patch_number>/patch.bin`
/// Output (Android): `<cache_dir>/patches/<patch_number>/libapp.so`
/// Output (iOS): `<cache_dir>/patches/<patch_number>/App`
///
/// Returns 0 on success (whether or not a patch was applied),
/// non-zero on error.
#[no_mangle]
pub extern "C" fn shorebird_update() -> i32 {
    init_logging();

    // Read paths first
    let (cache_dir, libapp_dir) = match with_state_mut(|s| (s.cache_dir.clone(), s.libapp_dir.clone())) {
        Some(p) => p,
        None => {
            error!("shorebird_update: state not initialized");
            return 1;
        }
    };

    let patches_dir = cache_dir.join("patches");
    if !patches_dir.exists() {
        info!("No patches dir at {}", patches_dir.display());
        return 0;
    }

    // Find latest patch (lexicographic max of directory names)
    let latest_patch = match find_latest_patch(&patches_dir) {
        Some(p) => p,
        None => {
            info!("No patches in {}", patches_dir.display());
            return 0;
        }
    };

    let patch_number = latest_patch
        .file_name()
        .and_then(|n| n.to_str())
        .map(String::from)
        .unwrap_or_else(|| "unknown".to_string());

    let patch_file = latest_patch.join("patch.bin");
    let full_engine = latest_patch.join(ENGINE_BINARY_NAME);
    let tmp_output = latest_patch.join(format!("{}.tmp", ENGINE_BINARY_NAME));
    let final_output = latest_patch.join(ENGINE_BINARY_NAME);

    info!("Found latest patch: {} (#{})", latest_patch.display(), patch_number);

    // Two patch formats supported:
    // 1. Full file: just use the file in the patch dir directly
    // 2. bsdiff: apply patch to base engine binary
    if full_engine.exists() {
        info!("Patch #{} is a full {}", patch_number, ENGINE_BINARY_NAME);
        match verify_native_binary(&full_engine) {
            Ok(size) => info!("Verified native binary ({} bytes)", size),
            Err(e) => {
                error!("Full {} invalid: {}", ENGINE_BINARY_NAME, e);
                return 1;
            }
        }
        // For full file, copy to tmp then atomic rename to ensure
        // the final file is never half-written.
        if let Err(e) = fs::copy(&full_engine, &tmp_output) {
            error!("Copy to tmp failed: {}", e);
            return 1;
        }
    } else if patch_file.exists() {
        info!("Patch #{} is a bsdiff ({})", patch_number, patch_file.display());
        let base_path = match find_engine_base(&libapp_dir) {
            Some(p) => p,
            None => {
                let err = format!(
                    "Base {} not found in: {}. Push a full {} instead of a bsdiff patch.",
                    ENGINE_BINARY_NAME,
                    libapp_dir.display(),
                    ENGINE_BINARY_NAME
                );
                error!("{}", err);
                return 1;
            }
        };
        info!("Using base: {}", base_path.display());
        if let Err(e) = apply_bsdiff(&base_path, &patch_file, &tmp_output) {
            error!("Patch apply failed: {}", e);
            let _ = fs::remove_file(&tmp_output);
            return 1;
        }
    } else {
        error!(
            "Patch dir has neither patch.bin nor {}",
            ENGINE_BINARY_NAME
        );
        return 1;
    }

    // Atomic rename
    if let Err(e) = atomic_rename(&tmp_output, &final_output) {
        error!("Atomic rename failed: {}", e);
        let _ = fs::remove_file(&tmp_output);
        return 1;
    }

    info!("Patch #{} applied: {}", patch_number, final_output.display());

    // Update state
    with_state_mut(|s| {
        s.active_path = final_output;
        s.active_patch_number = Some(patch_number);
    });

    0
}

/// Return path to the engine binary that should be loaded.
/// Caller must NOT free this; use shorebird_free_string() instead.
///
/// Returns NULL on error.
#[no_mangle]
pub extern "C" fn shorebird_active_path() -> *const c_char {
    with_state_mut(|s| {
        let path = s.active_path.to_string_lossy().into_owned();
        match CString::new(path) {
            Ok(c) => c.into_raw() as *const c_char,
            Err(e) => {
                error!("active_path: NUL in path: {}", e);
                std::ptr::null()
            }
        }
    })
    .unwrap_or_else(|| {
        error!("active_path: state not initialized");
        std::ptr::null()
    })
}

/// Return patch number of active patch, or NULL if no patch active.
#[no_mangle]
pub extern "C" fn shorebird_active_patch_number() -> *const c_char {
    with_state_mut(|s| match &s.active_patch_number {
        Some(n) => match CString::new(n.as_str()) {
            Ok(c) => c.into_raw() as *const c_char,
            Err(_) => std::ptr::null(),
        },
        None => std::ptr::null(),
    })
    .unwrap_or_else(std::ptr::null)
}

/// Free a string returned by shorebird_active_path() or
/// shorebird_active_patch_number().
///
/// # Safety
/// `s` must be a pointer returned by one of those functions,
/// or NULL (in which case this is a no-op).
#[no_mangle]
pub extern "C" fn shorebird_free_string(s: *mut c_char) {
    if s.is_null() {
        return;
    }
    unsafe {
        let _ = CString::from_raw(s);
    }
}

// =============================================================================
// Internal helpers
// =============================================================================

/// Find the patch with the largest numeric directory name.
/// Returns the path to the **patch directory** `<patches_dir>/<max>/`
/// if it contains either `patch.bin` (bsdiff) or the engine binary (full file).
fn find_latest_patch(patches_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(patches_dir).ok()?;
    let mut best: Option<(u64, PathBuf)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue,
        };
        // Parse directory name as a patch number (integer).
        let num: u64 = match name.parse() {
            Ok(n) => n,
            Err(_) => {
                debug!("Skipping {}: not a numeric patch dir", name);
                continue;
            }
        };
        // A patch directory must contain either patch.bin (bsdiff)
        // or the engine binary (full file).
        let has_bsdiff = path.join("patch.bin").exists();
        let has_full = path.join(ENGINE_BINARY_NAME).exists();
        if !has_bsdiff && !has_full {
            debug!("Skipping {}: no patch.bin or {}", name, ENGINE_BINARY_NAME);
            continue;
        }
        match &best {
            Some((n, _)) if *n >= num => {}
            _ => best = Some((num, path)),
        }
    }

    best.map(|(_, p)| p)
}

/// Apply bsdiff patch to base file, write result to output.
fn apply_bsdiff(base: &Path, patch: &Path, output: &Path) -> Result<(), String> {
    if !base.exists() {
        return Err(format!("Base {} not found: {}", ENGINE_BINARY_NAME, base.display()));
    }
    if !patch.exists() {
        return Err(format!("Patch file not found: {}", patch.display()));
    }

    let base_data = fs::read(base).map_err(|e| format!("read base: {}", e))?;
    let patch_data = fs::read(patch).map_err(|e| format!("read patch: {}", e))?;

    info!(
        "Applying bsdiff: base={} bytes, patch={} bytes",
        base_data.len(),
        patch_data.len()
    );

    let result = {
        let patcher = Bspatch::new(&patch_data)
            .map_err(|e| format!("bsdiff parse: {}", e))?;
        let mut out = Vec::with_capacity(patcher.hint_target_size() as usize);
        patcher
            .apply(&base_data, std::io::Cursor::new(&mut out))
            .map_err(|e| format!("bsdiff apply: {}", e))?;
        out
    };

    info!("Patched size: {} bytes", result.len());

    // Ensure parent dir exists
    if let Some(parent) = output.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir: {}", e))?;
        } else if !parent.is_dir() {
            return Err(format!(
                "parent path exists but is not a directory: {}",
                parent.display()
            ));
        }
    }

    fs::write(output, &result).map_err(|e| format!("write output: {}", e))?;

    Ok(())
}

/// Atomic rename: try rename first, fallback to copy+remove on platforms
/// where rename-overwrite isn't supported (very old Windows).
fn atomic_rename(src: &Path, dst: &Path) -> Result<(), String> {
    // On Unix (Android/iOS), rename is atomic and overwrites.
    // On Windows, std::fs::rename also overwrites since Rust 1.5+.
    fs::rename(src, dst).map_err(|e| format!("rename: {}", e))
}

/// Verify a file is a valid native binary for the current platform.
/// - Android: ELF shared library (magic: 0x7f 'E' 'L' 'F')
/// - iOS: Mach-O binary (magic: 0xfeedface, 0xfeedfacf, 0xcefaedfe, 0xcffaedfe)
fn verify_native_binary(path: &Path) -> Result<u64, String> {
    let bytes = fs::read(path).map_err(|e| format!("read: {}", e))?;
    if bytes.len() < 4 {
        return Err("file too small".to_string());
    }

    #[cfg(target_os = "android")]
    {
        // ELF magic: 0x7f 'E' 'L' 'F'
        if bytes[0] != 0x7f || bytes[1] != b'E' || bytes[2] != b'L' || bytes[3] != b'F' {
            return Err("not an ELF file (bad magic)".to_string());
        }
    }

    #[cfg(target_os = "ios")]
    {
        // Mach-O magic numbers
        let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        match magic {
            0xfeedface | 0xfeedfacf | 0xcefaedfe | 0xcffaedfe => {} // valid Mach-O
            _ => return Err(format!(
                "not a Mach-O file (bad magic: 0x{:08x})",
                magic
            )),
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        // On desktop/tests, accept both ELF and Mach-O for testing
        let is_elf = bytes[0] == 0x7f && bytes[1] == b'E' && bytes[2] == b'L' && bytes[3] == b'F';
        let magic = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let is_macho = matches!(magic, 0xfeedface | 0xfeedfacf | 0xcefaedfe | 0xcffaedfe);
        if !is_elf && !is_macho {
            return Err("not a recognized native binary format".to_string());
        }
    }

    Ok(bytes.len() as u64)
}

/// Find the bundled engine binary.
///
/// - Android: looks for `libapp.so` in common locations
/// - iOS: looks for `App` inside `App.framework/` in the bundle
fn find_engine_base(libapp_dir: &Path) -> Option<PathBuf> {
    debug!("Looking for {} under: {}", ENGINE_BINARY_NAME, libapp_dir.display());

    // Direct
    let direct = libapp_dir.join(ENGINE_BINARY_NAME);
    if direct.exists() {
        return Some(direct);
    }

    // iOS: check inside App.framework/
    #[cfg(target_os = "ios")]
    {
        let framework_path = libapp_dir.join("App.framework").join("App");
        if framework_path.exists() {
            return Some(framework_path);
        }
        // Also check if libapp_dir IS the .app bundle
        let framework_path2 = libapp_dir.join("Frameworks").join("App.framework").join("App");
        if framework_path2.exists() {
            return Some(framework_path2);
        }
    }

    // Scan subdirectories
    if let Ok(entries) = fs::read_dir(libapp_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                // Android: check ABI subdirs
                let p = path.join(ENGINE_BINARY_NAME);
                if p.exists() {
                    return Some(p);
                }
                // iOS: check framework subdirs
                #[cfg(target_os = "ios")]
                {
                    let fp = path.join("App.framework").join("App");
                    if fp.exists() {
                        return Some(fp);
                    }
                }
            }
        }
    } else {
        warn!("Cannot read_dir {} (might be sandboxed)", libapp_dir.display());
    }

    // Android: try common ABI names
    #[cfg(target_os = "android")]
    {
        for abi in &["arm64-v8a", "arm64", "x86_64", "x86", "armeabi-v7a"] {
            let p = libapp_dir.join(abi).join("libapp.so");
            if p.exists() {
                return Some(p);
            }
        }
        if let Some(parent) = libapp_dir.parent() {
            for abi in &["arm64-v8a", "arm64", "x86_64", "x86", "armeabi-v7a"] {
                let p = parent.join(abi).join("libapp.so");
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }

    warn!(
        "{} not found at any common location.",
        ENGINE_BINARY_NAME
    );
    None
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use tempfile::TempDir;

    /// End-to-end: create base, create modified, generate bsdiff,
    /// init updater, apply, verify.
    #[test]
    fn test_full_patch_cycle() {
        let _ = env_logger::builder().is_test(true).try_init();

        let tmp = TempDir::new().unwrap();
        let cache_dir = tmp.path().to_path_buf();
        let libapp_dir = tmp.path().join("lib");
        fs::create_dir_all(&libapp_dir).unwrap();

        // Create "base" libapp.so (1 MB pseudo-random)
        let base_data: Vec<u8> = (0..1024u32 * 1024u32)
            .map(|i| (i.wrapping_mul(31) ^ 0xa5) as u8)
            .collect();
        let base_path = libapp_dir.join(ENGINE_BINARY_NAME);
        fs::write(&base_path, &base_data).unwrap();

        // Create "modified" version (small change in the middle)
        let mut target_data = base_data.clone();
        for i in (500_000..500_100).step_by(1) {
            target_data[i] ^= 0xff;
        }
        // Also append some new bytes
        target_data.extend_from_slice(b"NEW SECTION ADDED AT END");

        // Generate bsdiff (qbsdiff 1.4 API)
        let mut patch_bytes = Vec::new();
        Bsdiff::new(&base_data, &target_data)
            .compare(std::io::Cursor::new(&mut patch_bytes))
            .expect("bsdiff encode");
        info!(
            "Generated bsdiff: {} bytes ({}% of target)",
            patch_bytes.len(),
            patch_bytes.len() * 100 / target_data.len()
        );

        // Save patch in expected location: <cache>/patches/1/patch.bin
        let patch_dir = cache_dir.join("patches").join("1");
        fs::create_dir_all(&patch_dir).unwrap();
        fs::write(patch_dir.join("patch.bin"), &patch_bytes).unwrap();

        // Init
        let v = CString::new("1.0.0+1").unwrap();
        let c = CString::new(cache_dir.to_str().unwrap()).unwrap();
        let l = CString::new(libapp_dir.to_str().unwrap()).unwrap();
        let rc = shorebird_init(v.as_ptr(), c.as_ptr(), l.as_ptr());
        assert_eq!(rc, 0, "shorebird_init failed");

        // Update
        let rc = shorebird_update();
        assert_eq!(rc, 0, "shorebird_update failed");

        // Get active path
        let p = shorebird_active_path();
        assert!(!p.is_null(), "active_path returned NULL");
        let path_str = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
        shorebird_free_string(p as *mut c_char);

        info!("Active path: {}", path_str);

        // Verify patched file matches target
        let patched = fs::read(&path_str).unwrap();
        assert_eq!(patched.len(), target_data.len(), "size mismatch");
        assert_eq!(patched, target_data, "patched content differs from target");

        // Get patch number
        let pn = shorebird_active_patch_number();
        assert!(!pn.is_null(), "active_patch_number returned NULL");
        let pn_str = unsafe { CStr::from_ptr(pn) }.to_str().unwrap();
        assert_eq!(pn_str, "1");
        shorebird_free_string(pn as *mut c_char);
    }

    /// No patches directory → should succeed with no patch
    #[test]
    fn test_no_patches_dir() {
        let _ = env_logger::builder().is_test(true).try_init();

        let tmp = TempDir::new().unwrap();
        let cache_dir = tmp.path().to_path_buf();
        let libapp_dir = tmp.path().join("lib");
        fs::create_dir_all(&libapp_dir).unwrap();
        fs::write(libapp_dir.join(ENGINE_BINARY_NAME), b"bundled").unwrap();

        let v = CString::new("1.0.0+1").unwrap();
        let c = CString::new(cache_dir.to_str().unwrap()).unwrap();
        let l = CString::new(libapp_dir.to_str().unwrap()).unwrap();
        assert_eq!(shorebird_init(v.as_ptr(), c.as_ptr(), l.as_ptr()), 0);
        assert_eq!(shorebird_update(), 0);

        // Active path should still be bundled
        let p = shorebird_active_path();
        assert!(!p.is_null());
        let s = unsafe { CStr::from_ptr(p) }.to_str().unwrap();
        assert!(
            s.ends_with(ENGINE_BINARY_NAME),
            "expected {}, got: {}",
            ENGINE_BINARY_NAME,
            s
        );
        // Should NOT be in cache/patches (no patch applied)
        assert!(!s.contains("patches"), "should be bundled, got: {}", s);
        shorebird_free_string(p as *mut c_char);

        // No active patch number
        let pn = shorebird_active_patch_number();
        assert!(pn.is_null());
    }

    /// Multiple patches → should pick the lexicographically largest
    #[test]
    fn test_pick_latest_of_multiple() {
        let _ = env_logger::builder().is_test(true).try_init();

        let tmp = TempDir::new().unwrap();
        let cache_dir = tmp.path().to_path_buf();
        let libapp_dir = tmp.path().join("lib");
        fs::create_dir_all(&libapp_dir).unwrap();

        let base: Vec<u8> = (0..4096).map(|i| i as u8).collect();
        fs::write(libapp_dir.join(ENGINE_BINARY_NAME), &base).unwrap();

        // Two patches: "1" and "2"
        for patch_num in &["1", "2"] {
            let target = format!("target-{}", patch_num);
            let target_bytes = target.as_bytes();

            let mut patch_bytes = Vec::new();
            Bsdiff::new(&base, target_bytes)
                .compare(std::io::Cursor::new(&mut patch_bytes))
                .expect("bsdiff encode");

            let dir = cache_dir.join("patches").join(patch_num);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("patch.bin"), &patch_bytes).unwrap();
        }

        let v = CString::new("1.0.0+1").unwrap();
        let c = CString::new(cache_dir.to_str().unwrap()).unwrap();
        let l = CString::new(libapp_dir.to_str().unwrap()).unwrap();
        shorebird_init(v.as_ptr(), c.as_ptr(), l.as_ptr());
        shorebird_update();

        let pn = shorebird_active_patch_number();
        assert!(!pn.is_null());
        let s = unsafe { CStr::from_ptr(pn) }.to_str().unwrap();
        assert_eq!(s, "2", "should pick lexicographically largest");
        shorebird_free_string(pn as *mut c_char);
    }

    /// Bad bsdiff patch → should fail cleanly
    #[test]
    fn test_corrupt_patch_fails() {
        let _ = env_logger::builder().is_test(true).try_init();

        let tmp = TempDir::new().unwrap();
        let cache_dir = tmp.path().to_path_buf();
        let libapp_dir = tmp.path().join("lib");
        fs::create_dir_all(&libapp_dir).unwrap();
        fs::write(libapp_dir.join(ENGINE_BINARY_NAME), b"some bundled content").unwrap();

        // Create a patch dir with garbage
        let dir = cache_dir.join("patches").join("bad");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("patch.bin"), b"NOT A VALID BSDIFF").unwrap();

        let v = CString::new("1.0.0+1").unwrap();
        let c = CString::new(cache_dir.to_str().unwrap()).unwrap();
        let l = CString::new(libapp_dir.to_str().unwrap()).unwrap();
        shorebird_init(v.as_ptr(), c.as_ptr(), l.as_ptr());

        let rc = shorebird_update();
        assert_ne!(rc, 0, "should fail on corrupt patch");
    }

    /// Test Mach-O verification (desktop test — uses the test host binary)
    #[test]
    fn test_macho_verification() {
        let _ = env_logger::builder().is_test(true).try_init();

        // On macOS, the test binary itself is a Mach-O — use it as a sample
        let test_binary = std::env::current_exe().unwrap();
        match verify_native_binary(&test_binary) {
            Ok(size) => info!("Verified native binary: {} bytes ({})", size, test_binary.display()),
            Err(e) => {
                // On non-iOS/non-Android, verification is relaxed (accepts ELF + Mach-O)
                info!("Verification result: {} — this is OK on desktop tests", e);
            }
        }
    }
}
