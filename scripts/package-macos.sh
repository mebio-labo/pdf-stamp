#!/bin/sh
set -eu

repo=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
cd "$repo"
version=$("$repo/apps/macos/Scripts/workspace-version.sh")
"$repo/scripts/build-macos.sh"

app="$repo/apps/macos/DerivedData/Build/Products/Release/PDF Stamp.app"
output="$repo/build/distribution"
archive="$output/pdf-stamp-$version-macos-arm64.zip"
stage=$(mktemp -d "${TMPDIR:-/tmp}/pdf-stamp.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/payload/licenses" "$output"
codesign --verify --deep --strict "$app"
ditto "$app" "$stage/payload/PDF Stamp.app"
cp "$repo/LICENSE" "$repo/THIRD_PARTY_NOTICES.md" "$stage/payload/"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$stage/payload/licenses/rust-library.html"
ditto "$repo/docs" "$stage/payload/docs"
ditto -c -k --sequesterRsrc "$stage/payload" "$stage/package.zip"
mv -f "$stage/package.zip" "$archive"
printf '%s\n' "$archive"
