#!/bin/sh
set -eu

repo=$(CDPATH='' cd "$(dirname "$0")/.." && pwd)
cd "$repo"
stage=$(mktemp -d "${TMPDIR:-/tmp}/pdf-stamp-notices.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
cargo about generate --workspace --locked --fail "$@" -o "$stage/rust.md" scripts/notices.hbs
awk '{ sub(/\r$/, ""); print }' "$stage/rust.md" licenses/native-notices.md > "$stage/THIRD_PARTY_NOTICES.md"
mv -f "$stage/THIRD_PARTY_NOTICES.md" THIRD_PARTY_NOTICES.md
