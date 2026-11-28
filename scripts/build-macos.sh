#!/bin/sh
set -eu

repo=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
macos="$repo/apps/macos"
version=$("$macos/Scripts/workspace-version.sh")
xcodebuild -project "$macos/PDF Stamp.xcodeproj" -scheme "PDF Stamp" \
    -configuration Release -destination "platform=macOS,arch=arm64" \
    -derivedDataPath "$macos/DerivedData" MARKETING_VERSION="$version" build
