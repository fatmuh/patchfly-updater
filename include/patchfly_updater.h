/**
 * patchfly_updater.h — C bridging header for Patchfly Updater (iOS)
 *
 * Add this file to your Xcode project's Bridging Header:
 *   $(PROJECT_DIR)/path/to/patchfly_updater.h
 *
 * Or import directly in ObjC:
 *   #import "patchfly_updater.h"
 *
 * Usage from Swift:
 *   let rc = shorebird_init(version, cacheDir, libappDir)
 *   shorebird_update()
 *   let path = shorebird_active_path()
 *   let patchNum = shorebird_active_patch_number()
 *   shorebird_free_string(path)
 */

#ifndef PATCHFLY_UPDATER_H
#define PATCHFLY_UPDATER_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Initialize the updater. Call once at app startup.
 *
 * @param release_version  The app's version string (e.g. "1.0.0+1")
 * @param cache_dir        Platform-specific cache directory
 *                         iOS: NSFileManager.default.urls(for: .cachesDirectory, ...)
 *                              .path + "/shorebird_updater"
 * @param libapp_dir       Directory containing the bundled engine binary
 *                         iOS: Bundle.main.bundlePath (contains App.framework/)
 * @return 0 on success, non-zero on error
 */
int shorebird_init(const char *release_version,
                   const char *cache_dir,
                   const char *libapp_dir);

/**
 * Check for pending patch and apply if found.
 *
 * Patch layout: <cache_dir>/patches/<patch_number>/patch.bin
 * Output: <cache_dir>/patches/<patch_number>/App  (iOS)
 *
 * @return 0 on success (whether or not a patch was applied),
 *         non-zero on error
 */
int shorebird_update(void);

/**
 * Get the path to the engine binary that should be loaded.
 *
 * Returns either the bundled path or the patched path.
 * Caller must free with shorebird_free_string().
 *
 * @return Path string (caller must free), or NULL on error
 */
const char *shorebird_active_path(void);

/**
 * Get the patch number of the currently active patch.
 *
 * @return Patch number string (caller must free), or NULL if no patch active
 */
const char *shorebird_active_patch_number(void);

/**
 * Free a string returned by shorebird_active_path() or
 * shorebird_active_patch_number().
 *
 * @param s  Pointer to free (NULL is safe)
 */
void shorebird_free_string(char *s);

#ifdef __cplusplus
}
#endif

#endif /* PATCHFLY_UPDATER_H */
