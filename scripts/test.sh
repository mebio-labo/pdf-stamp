#!/bin/sh
set -eu

CDPATH='' cd "$(dirname "$0")/.."
cargo build --workspace --features pdfstamp/test-hooks
cargo test --workspace --features pdfstamp/test-hooks
