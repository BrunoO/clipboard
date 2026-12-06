#!/usr/bin/env bash
set -euo pipefail

# Packages an already-built release binary into a macOS .app bundle,
# compressed .dmg installer (with Applications symlink), and .zip archive.

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${PROJECT_DIR}"

APP_NAME="CipherClipboard"
VERSION=""
ARCH=""
BINARY_PATH="target/release/${APP_NAME}"
OUT_DIR="dist"

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            VERSION="${2:?--version requires a value}"
            shift 2
            ;;
        --arch)
            ARCH="${2:?--arch requires a value}"
            shift 2
            ;;
        --binary)
            BINARY_PATH="${2:?--binary requires a value}"
            shift 2
            ;;
        --out-dir)
            OUT_DIR="${2:?--out-dir requires a value}"
            shift 2
            ;;
        *)
            echo "Unknown argument: $1" >&2
            exit 1
            ;;
    esac
done

if [ -z "${VERSION}" ]; then
    VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/')"
    VERSION="${VERSION:-0.1.0}"
fi

if [ -z "${ARCH}" ]; then
    case "$(uname -m)" in
        arm64|aarch64) ARCH="arm64" ;;
        x86_64)        ARCH="x64" ;;
        *)             ARCH="$(uname -m)" ;;
    esac
fi

if [ ! -f "${BINARY_PATH}" ]; then
    echo "Release binary not found at ${BINARY_PATH}" >&2
    exit 1
fi

if [ ! -f "assets/icon.icns" ]; then
    echo "Application icon not found at assets/icon.icns" >&2
    exit 1
fi

mkdir -p "${OUT_DIR}"

STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/cipherclipboard-macos-pkg.XXXXXX")"
trap 'rm -rf "${STAGE_DIR}"' EXIT

APP_BUNDLE="${STAGE_DIR}/${APP_NAME}.app"
mkdir -p "${APP_BUNDLE}/Contents/MacOS"
mkdir -p "${APP_BUNDLE}/Contents/Resources"

cp "${BINARY_PATH}" "${APP_BUNDLE}/Contents/MacOS/${APP_NAME}"
chmod +x "${APP_BUNDLE}/Contents/MacOS/${APP_NAME}"
cp "assets/icon.icns" "${APP_BUNDLE}/Contents/Resources/icon.icns"

cat << EOF > "${APP_BUNDLE}/Contents/Info.plist"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key>
    <string>CipherClipboard</string>
    <key>CFBundleIdentifier</key>
    <string>com.cipherclipboard.app</string>
    <key>CFBundleName</key>
    <string>CipherClipboard</string>
    <key>CFBundleDisplayName</key>
    <string>CipherClipboard</string>
    <key>CFBundleIconFile</key>
    <string>icon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key>
    <string>10.15</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSKeychainUsageDescription</key>
    <string>CipherClipboard stores your database encryption key securely in macOS Keychain so your clipboard history remains encrypted and accessible only to you.</string>
</dict>
</plist>
EOF

# Ad-hoc sign so Apple Silicon macOS can execute the bundle without a Developer ID certificate.
codesign --force --deep --sign - "${APP_BUNDLE}"
codesign --verify --deep --strict "${APP_BUNDLE}"

# Package macOS ZIP archive preserving bundle metadata and permissions.
ZIP_PATH="${OUT_DIR}/${APP_NAME}-${VERSION}-macos-${ARCH}.zip"
rm -f "${ZIP_PATH}"
ditto -c -k --sequesterRsrc --keepParent "${APP_BUNDLE}" "${ZIP_PATH}"

# Package compressed DMG installer with Applications symlink.
DMG_STAGE="${STAGE_DIR}/dmg"
mkdir -p "${DMG_STAGE}"
cp -R "${APP_BUNDLE}" "${DMG_STAGE}/${APP_NAME}.app"
ln -s /Applications "${DMG_STAGE}/Applications"
cp "README.md" "${DMG_STAGE}/"
cp "LICENSE" "${DMG_STAGE}/"

DMG_PATH="${OUT_DIR}/${APP_NAME}-${VERSION}-macos-${ARCH}.dmg"
rm -f "${DMG_PATH}"
# Retry hdiutil create a few times to guard against transient Spotlight "Resource busy" errors on CI runners.
for attempt in 1 2 3; do
    if hdiutil create \
        -volname "${APP_NAME} ${VERSION}" \
        -srcfolder "${DMG_STAGE}" \
        -ov \
        -format UDZO \
        "${DMG_PATH}"; then
        break
    fi
    if [ "${attempt}" -eq 3 ]; then
        echo "hdiutil create failed after 3 attempts" >&2
        exit 1
    fi
    echo "hdiutil create failed (attempt ${attempt}/3), retrying in 2s..." >&2
    rm -f "${DMG_PATH}"
    sleep 2
done

echo "Packaged macOS artifacts:"
echo "  - ${DMG_PATH}"
echo "  - ${ZIP_PATH}"
