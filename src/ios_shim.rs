//! iOS shim — helpers specific to iOS platform.
//!
//! On iOS, the Rust library is compiled as a static library (.a) and linked
//! into the host app. Swift code calls the C API via a bridging header.
//!
//! This module provides:
//! - iOS-specific path resolution for Flutter engine (App.framework/App)
//! - No JNI needed — pure C API exposed via `#[no_mangle] extern "C"`

// Nothing extra needed for now — the C API in lib.rs is already accessible
// from Swift/ObjC via the bridging header. Platform-specific logic
// (Mach-O verification, iOS path resolution) is handled in lib.rs via
// #[cfg(target_os = "ios")].

// Future: could add iOS-specific helpers here like:
// - NSFileManager-based file operations
// - Keychain storage for patch metadata
// - Background task handling for large patches
