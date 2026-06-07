// PatchflyUpdater.swift — iOS integration example
//
// This file shows how to call the Patchfly updater from a Flutter iOS app.
// Copy this into your ios/Runner/ directory and adapt as needed.
//
// IMPORTANT: Add include/patchfly_updater.h to your Bridging Header:
//   Runner-Bridging-Header.h:
//     #import "patchfly_updater.h"

import Foundation

/// Wrapper around the Patchfly native updater C API.
/// Handles initialization, patch application, and path resolution.
class PatchflyUpdater {

    /// Shared instance (singleton pattern)
    static let shared = PatchflyUpdater()

    private init() {}

    /// Initialize the updater. Call once at app startup, before Flutter
    /// engine loads.
    ///
    /// - Parameters:
    ///   - version: The app's release version string (e.g. "1.0.0+1")
    ///   - cacheDir: Custom cache directory for patches. If nil, uses
    ///               the default shorebird_updater cache subdirectory.
    ///   - libappDir: Directory containing App.framework. If nil, uses
    ///                the main bundle path.
    /// - Returns: 0 on success, non-zero on error
    func initialize(
        version: String,
        cacheDir: String? = nil,
        libappDir: String? = nil
    ) -> Int32 {
        let cache = cacheDir ?? defaultCacheDir
        let libapp = libappDir ?? defaultLibappDir

        return version.withCString { v in
            cache.withCString { c in
                libapp.withCString { l in
                    shorebird_init(v, c, l)
                }
            }
        }
    }

    /// Check for and apply pending patches.
    /// - Returns: 0 on success, non-zero on error
    func update() -> Int32 {
        return shorebird_update()
    }

    /// Get the path to the engine binary that should be loaded.
    /// Returns nil if the updater is not initialized.
    var activePath: String? {
        guard let ptr = shorebird_active_path() else { return nil }
        defer { shorebird_free_string(UnsafeMutablePointer(mutating: ptr)) }
        return String(cString: ptr)
    }

    /// Get the active patch number, or nil if no patch is active.
    var activePatchNumber: String? {
        guard let ptr = shorebird_active_patch_number() else { return nil }
        defer { shorebird_free_string(UnsafeMutablePointer(mutating: ptr)) }
        return String(cString: ptr)
    }

    // MARK: - Default paths

    /// Default cache directory:
    /// `<Caches>/shorebird_updater`
    private var defaultCacheDir: String {
        let caches = FileManager.default.urls(
            for: .cachesDirectory,
            in: .userDomainMask
        ).first!.path
        return (caches as NSString).appendingPathComponent("shorebird_updater")
    }

    /// Default engine directory:
    /// `Bundle.main.bundlePath` (contains `Frameworks/App.framework/App`)
    private var defaultLibappDir: String {
        Bundle.main.bundlePath
    }
}

// MARK: - Flutter Integration Example
//
// In your AppDelegate.swift, add this BEFORE the Flutter engine starts:
//
// ```
// import UIKit
//
// @UIApplicationMain
// class AppDelegate: FlutterAppDelegate {
//     override func application(
//         _ application: UIApplication,
//         didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
//     ) -> Bool {
//         // ── Patchfly Updater ──
//         let updater = PatchflyUpdater.shared
//
//         // 1. Initialize
//         let version = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "0"
//         let rc = updater.initialize(version: version)
//         if rc != 0 {
//             print("[Patchfly] shorebird_init failed: \(rc)")
//         }
//
//         // 2. Apply patch (if any)
//         let urc = updater.update()
//         if urc != 0 {
//             print("[Patchfly] shorebird_update failed: \(urc)")
//         }
//
//         // 3. Get patched engine path
//         if let patchedPath = updater.activePath {
//             print("[Patchfly] Active engine path: \(patchedPath)")
//             // NOTE: On iOS, you need a custom Flutter engine to redirect
//             // the library path. Standard FlutterAppDelegate always loads
//             // from the bundle. See CustomFlutterViewController below.
//         }
//
//         // ── Standard Flutter setup ──
//         GeneratedPluginRegistrant.register(with: self)
//         return super.application(application, didFinishLaunchingWithOptions: launchOptions)
//     }
// }
// ```
//
// MARK: - Custom Engine Loading (Advanced)
//
// To actually load the patched App.framework instead of the bundled one,
// you need a custom FlutterViewController that overrides the engine
// library path. This requires a custom Flutter engine shell.
//
// Example:
// ```
// class CustomFlutterViewController: FlutterViewController {
//     override func loadView() {
//         let updater = PatchflyUpdater.shared
//         if let patchedPath = updater.activePath,
//            updater.activePatchNumber != nil {
//             // Point to patched engine
//             // This is a simplified example — actual implementation
//             // depends on your Flutter engine customization.
//             print("[Patchfly] Loading patched engine from: \(patchedPath)")
//         }
//         super.loadView()
//     }
// }
// ```
