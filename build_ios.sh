#!/bin/bash
# Build patchfly_updater for iOS (device + simulator)
#
# Usage: ./build_ios.sh [release|debug]
#
# Output: dist/ios/
#   ├── iphoneos/libpatchfly_updater.a      (arm64 device)
#   ├── iphonesimulator/libpatchfly_updater.a (arm64 + x86_64 sim)
#   └── libpatchfly_updater.xcframework      (universal)
#
# Prerequisites:
#   1. Rust toolchain: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
#   2. iOS targets:
#      rustup target add aarch64-apple-ios x86_64-apple-ios aarch64-apple-ios-sim
#   3. Xcode Command Line Tools: xcode-select --install

set -e

PROFILE="${1:-release}"
DIST="dist/ios"

echo "=== Build patchfly-updater for iOS ($PROFILE) ==="

# ── Step 1: Build for iOS device (arm64) ──────────────────────────────
echo ""
echo ">> Building for iOS device (aarch64-apple-ios)..."
cargo build --target aarch64-apple-ios --$PROFILE

# ── Step 2: Build for iOS simulator (arm64) ───────────────────────────
echo ""
echo ">> Building for iOS simulator - arm64 (aarch64-apple-ios-sim)..."
cargo build --target aarch64-apple-ios-sim --$PROFILE

# ── Step 3: Build for iOS simulator (x86_64) ──────────────────────────
echo ""
echo ">> Building for iOS simulator - x86_64 (x86_64-apple-ios)..."
cargo build --target x86_64-apple-ios --$PROFILE

# ── Step 4: Create fat library for simulator (arm64 + x86_64) ─────────
echo ""
echo ">> Creating fat library for simulator..."
mkdir -p "$DIST/iphoneos" "$DIST/iphonesimulator"

SIM_ARM64="target/aarch64-apple-ios-sim/$PROFILE/libpatchfly_updater.a"
SIM_X86="target/x86_64-apple-ios/$PROFILE/libpatchfly_updater.a"
FAT_SIM="$DIST/iphonesimulator/libpatchfly_updater.a"

lipo -create "$SIM_ARM64" "$SIM_X86" -output "$FAT_SIM"
echo "   Simulator fat lib: $(lipo -info "$FAT_SIM")"

# ── Step 5: Copy device library ───────────────────────────────────────
echo ""
echo ">> Copying device library..."
cp "target/aarch64-apple-ios/$PROFILE/libpatchfly_updater.a" "$DIST/iphoneos/"

# ── Step 6: Create xcframework ────────────────────────────────────────
echo ""
echo ">> Creating xcframework..."
XCFRAMEWORK="$DIST/libpatchfly_updater.xcframework"
rm -rf "$XCFRAMEWORK"
xcodebuild -create-xcframework \
    -library "$DIST/iphoneos/libpatchfly_updater.a" \
    -library "$DIST/iphonesimulator/libpatchfly_updater.a" \
    -output "$XCFRAMEWORK"

echo ""
echo "=== Done ==="
echo ""
echo "Output:"
echo "  $DIST/libpatchfly_updater.xcframework/"
ls -la "$XCFRAMEWORK/"*/
echo ""
echo "Header: include/patchfly_updater.h"
echo ""
echo "Usage in Xcode:"
echo "  1. Drag libpatchfly_updater.xcframework into your project"
echo "  2. In Build Phases → Link Binary With Libraries, add the xcframework"
echo "  3. Add include/patchfly_updater.h to your Bridging Header"
echo "  4. Ensure 'Embed & Sign' is set for the xcframework in General → Frameworks"
