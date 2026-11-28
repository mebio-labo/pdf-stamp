#!/bin/sh
set -eu

repo=$(CDPATH='' cd "$(dirname "$0")/../../.." && pwd)
version=$(awk '
    /^\[/ { workspace = $0 == "[workspace.package]" }
    workspace && $1 == "version" && $2 == "=" {
        gsub(/"/, "", $3)
        print $3
        exit
    }
' "$repo/Cargo.toml")
if [ -z "$version" ]; then
    echo "Cargo.toml からアプリの版を取得できません。" >&2
    exit 1
fi
printf '%s\n' "$version"
