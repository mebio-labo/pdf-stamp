#!/bin/sh
set -eu

repo=$(CDPATH='' cd "$SRCROOT/../.." && pwd)
version=$("$SRCROOT/Scripts/workspace-version.sh")
if [ -n "${MARKETING_VERSION:-}" ] && [ "$MARKETING_VERSION" != "$version" ]; then
    echo "Xcode と Cargo の版が一致しません。" >&2
    exit 1
fi

case "$CONFIGURATION" in
    Release) profile=release; set -- --release ;;
    *) profile=debug; set -- ;;
esac

export PATH="$PATH:$HOME/.cargo/bin"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}"
export MACOSX_DEPLOYMENT_TARGET
cd "$repo"
cargo build --locked --workspace --target aarch64-apple-darwin "$@"

products="$CARGO_TARGET_DIR/aarch64-apple-darwin/$profile"
frameworks="$TARGET_BUILD_DIR/$FRAMEWORKS_FOLDER_PATH"
executables="$TARGET_BUILD_DIR/$EXECUTABLE_FOLDER_PATH"
mkdir -p "$frameworks" "$executables" "$DERIVED_FILE_DIR"
cp "$products/libpdfstamp.dylib" "$frameworks/libpdfstamp.dylib"
cp "$products/pdf-stamp" "$executables/pdf-stamp"
/usr/bin/codesign --force --sign - "$frameworks/libpdfstamp.dylib"
/usr/bin/codesign --force --sign - "$executables/pdf-stamp"

# Generate the bundle metadata before Xcode processes it so IDE builds use the Cargo version too.
plist="$DERIVED_FILE_DIR/PdfStamp-Info.plist"
cp "$SRCROOT/Info.plist" "$plist"
/usr/bin/plutil -replace CFBundleShortVersionString -string "$version" "$plist"
/usr/bin/plutil -replace CFBundleVersion -string "$version" "$plist"
/usr/bin/plutil -replace LSMinimumSystemVersion -string "$MACOSX_DEPLOYMENT_TARGET" "$plist"
