$ErrorActionPreference = 'Stop'

Push-Location (Join-Path $PSScriptRoot '..')
try {
    cargo build --locked --workspace --features pdfstamp/test-hooks
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed.' }

    cargo test --locked --workspace --features pdfstamp/test-hooks
    if ($LASTEXITCODE -ne 0) { throw 'cargo test failed.' }
}
finally {
    Pop-Location
}
