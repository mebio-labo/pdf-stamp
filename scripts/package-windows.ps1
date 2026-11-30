param([string] $MakeNsis)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$installer = Join-Path $repo 'installer/windows'
$generated = Join-Path $installer 'generated'
$payload = Join-Path $generated 'payload'
$project = Join-Path $repo 'apps/windows/PdfStamp'

if (!$MakeNsis) {
    $command = Get-Command makensis.exe -ErrorAction SilentlyContinue
    $MakeNsis = if ($command) { $command.Source } else {
        Join-Path ${env:ProgramFiles(x86)} 'NSIS/makensis.exe'
    }
}
if (!(Test-Path -LiteralPath $MakeNsis -PathType Leaf)) {
    throw 'NSIS is required. Install it or pass the path to makensis.exe with -MakeNsis.'
}
$MakeNsis = (Resolve-Path -LiteralPath $MakeNsis).Path

Push-Location $repo
try {
    $version = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages |
        Where-Object name -eq 'pdfstamp' | Select-Object -ExpandProperty version
    if ($LASTEXITCODE -ne 0 -or !$version) { throw 'cargo metadata failed.' }
    if (Test-Path -LiteralPath $generated) { Remove-Item -LiteralPath $generated -Recurse -Force }
    New-Item -ItemType Directory -Force $payload, 'build/distribution' | Out-Null
    & "$PSScriptRoot/build-windows.ps1" -PublishDirectory $payload
    Get-ChildItem -LiteralPath $payload -File -Filter '*.pdb' -Recurse | Remove-Item

    Copy-Item -LiteralPath 'LICENSE', 'THIRD_PARTY_NOTICES.md', 'docs' -Destination $payload -Recurse
    $licenseDirectory = New-Item -ItemType Directory (Join-Path $payload 'licenses')
    $rust = rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'rustc did not report its sysroot.' }
    Copy-Item -LiteralPath (Join-Path $rust 'share/doc/rust/COPYRIGHT-library.html') -Destination (Join-Path $licenseDirectory.FullName 'rust-library.html')
    $assets = Get-Content -Raw (Join-Path $project 'obj/project.assets.json') | ConvertFrom-Json
    $published = Get-Content -Raw (Join-Path $payload 'PdfStamp.deps.json') | ConvertFrom-Json
    $runtime = $published.libraries.PSObject.Properties.Name |
        Where-Object { $_ -match '^(runtimepack\.)?Microsoft\.NETCore\.App\.Runtime\.win-x64/' } |
        ForEach-Object { $_ -replace '^runtimepack\.' } |
        Select-Object -First 1
    $winAppSdk = $assets.libraries.PSObject.Properties.Name |
        Where-Object { $_ -like 'Microsoft.WindowsAppSDK/*' } |
        Select-Object -First 1

    function Copy-PackageNotices([string] $Id, [hashtable] $Names) {
        if (!$Id) { throw 'The published runtime package was not found.' }
        $packagePath = $assets.packageFolders.PSObject.Properties.Name |
            ForEach-Object { Join-Path $_ $Id.ToLowerInvariant() } |
            Where-Object { Test-Path -LiteralPath $_ -PathType Container } |
            Select-Object -First 1
        if (!$packagePath) { throw "NuGet package files not found: $Id" }
        foreach ($name in $Names.Keys) {
            $source = Join-Path $packagePath $name
            Copy-Item -LiteralPath $source -Destination (Join-Path $licenseDirectory.FullName $Names[$name])
        }
        Add-Content -LiteralPath (Join-Path $licenseDirectory.FullName 'versions.txt') -Value $Id -Encoding utf8
    }

    Copy-PackageNotices $runtime @{
        'LICENSE.TXT' = 'dotnet-LICENSE.txt'
        'THIRD-PARTY-NOTICES.TXT' = 'dotnet-THIRD-PARTY-NOTICES.txt'
    }
    Copy-PackageNotices $winAppSdk @{
        'license.txt' = 'windows-app-sdk-LICENSE.txt'
        'NOTICE.txt' = 'windows-app-sdk-NOTICE.txt'
    }

    rustc --edition 2024 --target x86_64-pc-windows-msvc -C opt-level=2 -C target-feature=+crt-static -o (Join-Path $generated 'setup.exe') (Join-Path $installer 'setup.rs')
    if ($LASTEXITCODE -ne 0) { throw 'Building the setup helper failed.' }

    $files = @(Get-ChildItem -LiteralPath $payload -File -Recurse | Sort-Object FullName)
    $estimated = [Math]::Ceiling(($files | Measure-Object -Sum Length).Sum / 1KB)
    $include = [System.Collections.Generic.List[string]]::new()
    $include.Add("!define ESTIMATED_KIB $estimated")
    $include.Add('!macro StageFiles')
    $manifest = [System.Collections.Generic.List[string]]::new()
    $manifest.Add('!macro WriteManifest HANDLE')
    $currentDirectory = $null
    foreach ($file in $files) {
        $relative = $file.FullName.Substring($payload.Length + 1)
        $relative = $relative.Replace('$', '$$')
        $directory = [IO.Path]::GetDirectoryName($relative)
        if ($directory -ne $currentDirectory) {
            $include.Add(('  SetOutPath "$PLUGINSDIR\payload\{0}"' -f $directory))
            $currentDirectory = $directory
        }
        $include.Add(('  File "generated\payload\{0}"' -f $relative))
        $manifest.Add(('  FileWriteUTF16LE ${{HANDLE}} "{0}$\r$\n"' -f $relative))
    }
    $include.Add('!macroend')
    $manifest.Add('!macroend')
    $include.AddRange($manifest)
    [IO.File]::WriteAllLines((Join-Path $generated 'files.nsh'), $include, [Text.UTF8Encoding]::new($true))

    Push-Location $installer
    try {
        foreach ($scope in 'user', 'system') {
            & $MakeNsis /WX /INPUTCHARSET UTF8 "/DSCOPE=$scope" "/DVERSION=$version" 'pdf-stamp.nsi'
            if ($LASTEXITCODE -ne 0) { throw "Creating the $scope installer failed." }
        }
    }
    finally { Pop-Location }
}
finally {
    Pop-Location
}
