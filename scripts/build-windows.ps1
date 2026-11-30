param([string] $PublishDirectory)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$target = 'x86_64-pc-windows-msvc'
$project = Join-Path $repo 'apps/windows/PdfStamp/PdfStamp.csproj'
$publish = if ($PublishDirectory) { $PublishDirectory } else { Join-Path $repo 'build/windows' }

Push-Location $repo
try {
    $metadataJson = cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed.' }
    $metadata = $metadataJson | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'pdfstamp').version

    cargo build --locked --workspace --release --target $target
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed.' }
    $products = Join-Path $metadata.target_directory "$target/release"

    dotnet publish $project -c Release -p:Platform=x64 "-p:Version=$version" "-p:CargoProducts=$products" -o $publish
    if ($LASTEXITCODE -ne 0) { throw 'dotnet publish failed.' }
}
finally {
    Pop-Location
}
