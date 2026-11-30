# Run on a disposable Windows x64 test machine with administrative access.
param(
    [string] $Distribution = (Join-Path $PSScriptRoot '../build/distribution'),
    [string] $PreviousDistribution
)

$ErrorActionPreference = 'Stop'
$Distribution = (Resolve-Path -LiteralPath $Distribution).Path
$uninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\PDF Stamp'
$userKey = "HKCU:\$uninstallKey"
$systemKey = "HKLM:\$uninstallKey"
if ((Test-Path $userKey) -or (Test-Path $systemKey)) {
    throw 'Run these checks on a machine without an existing PDF Stamp installation.'
}
$work = New-Item -ItemType Directory (Join-Path $env:TEMP "PDF Stamp test $([guid]::NewGuid())")
$userRoot = Join-Path $work.FullName '利用者 installation'
$systemRoot = Join-Path $work.FullName 'system installation'
$outside = New-Item -ItemType Directory (Join-Path $work.FullName 'outside')
$outsideFile = Join-Path $outside.FullName 'keep.txt'
Set-Content -LiteralPath $outsideFile -Value 'outside' -NoNewline
$environment = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
$machineEnvironment = [Microsoft.Win32.Registry]::LocalMachine.OpenSubKey('SYSTEM\CurrentControlSet\Control\Session Manager\Environment')
$expand = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
$oldPath = $environment.GetValue('Path', $null, $expand)
$oldKind = if ($null -ne $oldPath) { $environment.GetValueKind('Path') }
$syntheticPath = '%USERPROFILE%\bin;;' + ((1..72 | ForEach-Object { "C:\fixture\directory-$($_)\bin" }) -join ';') + ';'
$userBin = Join-Path $userRoot 'bin'
$systemBin = Join-Path $systemRoot 'bin'
$baselineSystemPath = $machineEnvironment.GetValue('Path', $null, $expand)
$versionPattern = '^pdf-stamp-(.+)-windows-x64-user-setup\.exe$'
$userInstaller = @(Get-ChildItem $Distribution '*-user-setup.exe')
if ($userInstaller.Count -ne 1 -or $userInstaller[0].Name -notmatch $versionPattern) {
    throw 'Expected exactly one user installer.'
}
$version = $Matches[1]
$userInstaller = $userInstaller[0].FullName
$systemInstaller = Join-Path $Distribution "pdf-stamp-$version-windows-x64-system-setup.exe"

function Assert([bool] $Expected, [string] $Check) {
    if (!$Expected) { throw "Failed: $Check" }
}
function Invoke-Setup([string] $Exe, [string] $Options, [bool] $Success = $true) {
    $process = Start-Process -FilePath $Exe -ArgumentList $Options -PassThru -Wait
    Assert (($process.ExitCode -eq 0) -eq $Success) "$Exe $Options (exit $($process.ExitCode))"
}
function Install-PreviousVersion([string] $Scope, [string] $Root, [string] $RegistrationKey) {
    if (!$PreviousDistribution) { return }
    $previous = @(Get-ChildItem -LiteralPath $PreviousDistribution -File -Filter "*-$Scope-setup.exe")
    Assert ($previous.Count -eq 1) "one previous $Scope installer"
    Invoke-Setup $previous[0].FullName "/S /D=$Root"
    $previousVersion = (Get-ItemProperty $RegistrationKey).DisplayVersion
    Assert ($previous[0].Name -ceq "pdf-stamp-$previousVersion-windows-x64-$Scope-setup.exe") 'previous version registered'
    Assert ($previousVersion -ne $version) 'upgrade uses a different version'
}
function Assert-InstalledHelp([string] $Cli) {
    $versionText = & $Cli --version
    Assert ($LASTEXITCODE -eq 0 -and $versionText -ceq "pdf-stamp $version") 'installed CLI version'
    $rootHelp = (& $Cli --help) -join "`n"
    Assert ($LASTEXITCODE -eq 0) 'installed CLI help exit code'
    $applyHelp = (& $Cli apply --help) -join "`n"
    Assert ($LASTEXITCODE -eq 0) 'installed apply help exit code'
    $fontsHelp = (& $Cli fonts --help) -join "`n"
    Assert ($LASTEXITCODE -eq 0) 'installed fonts help exit code'
    Assert ($applyHelp.Contains('pdf-stamp apply <INPUT> -o <OUTPUT> --text <TEXT> --font <POSTSCRIPT_NAME>')) 'required apply arguments in help'
    Assert ($applyHelp.Contains('PDF_STAMP_OWNER_PASSWORD') -and $applyHelp.Contains('#000000')) 'password and default in help'
    Assert ($fontsHelp.Contains('pdf-stamp fonts [--all] [--json]')) 'fonts flags in help'
    Assert ($rootHelp.Contains($applyHelp.Trim()) -and $rootHelp.Contains($fontsHelp.Trim())) 'top-level help includes both commands'
}
function Assert-UserPath([string] $Expected) {
    Assert ($environment.GetValue('Path', $null, $expand) -ceq $Expected) 'exact user PATH'
    Assert ($environment.GetValueKind('Path') -eq 'ExpandString') 'REG_EXPAND_SZ retained'
}
function Add-ManifestLines([string[]] $Lines) {
    [IO.File]::AppendAllLines($manifest, $Lines, [Text.Encoding]::Unicode)
}

try {
    $environment.SetValue('Path', $syntheticPath, 'ExpandString')
    New-Item -ItemType Directory $userRoot | Out-Null
    $keep = Join-Path $userRoot 'keep.txt'
    Set-Content -LiteralPath $keep -Value 'existing' -NoNewline

    $setupMutex = [Threading.Mutex]::new($false, 'Global\MeBio.PDFStamp.Setup')
    try {
        Invoke-Setup $userInstaller "/S /D=$userRoot" $false
        Assert (!(Test-Path $userKey)) 'concurrent setup cannot register an installation'
    }
    finally { $setupMutex.Dispose() }

    $versionFile = Join-Path $userRoot 'LICENSE'
    Set-Content -LiteralPath $versionFile -Value 'collision' -NoNewline
    Invoke-Setup $userInstaller "/S /D=$userRoot" $false
    Assert ((Get-Content -Raw $versionFile) -ceq 'collision') 'silent collision preserves existing file'
    Assert (!(Test-Path $userKey)) 'failed installation has no uninstall registration'
    Remove-Item -LiteralPath $versionFile

    Install-PreviousVersion 'user' $userRoot $userKey
    Invoke-Setup $userInstaller "/S /D=$userRoot"
    Assert-UserPath "$syntheticPath;$userBin"
    $registration = Get-ItemProperty $userKey
    Assert ($registration.InstallLocation -ieq $userRoot) 'custom directory'
    Assert ($registration.PathAdded -eq 1) 'PATH ownership'
    Assert ($registration.DisplayVersion -eq $version) 'display version'
    $manifest = Join-Path $userRoot 'uninstall-files.txt'
    $manifestBytes = [IO.File]::ReadAllBytes($manifest)
    Assert ($manifestBytes[0] -eq 255 -and $manifestBytes[1] -eq 254) 'UTF-16LE BOM'
    # The managed GUI assembly is PdfStamp.dll. Check the native library's exact name.
    $nativeLibraries = @(Get-ChildItem -LiteralPath $userRoot -File -Filter pdfstamp.dll -Recurse |
        Where-Object Name -CEQ 'pdfstamp.dll')
    Assert ($nativeLibraries.Count -eq 1 -and $nativeLibraries[0].DirectoryName -ieq $userBin) 'single native shared library in bin'
    Assert (Test-Path (Join-Path $userRoot 'licenses/windows-app-sdk-NOTICE.txt')) 'Windows App SDK notice'
    Assert (Test-Path (Join-Path $userRoot 'licenses/dotnet-LICENSE.txt')) '.NET runtime notice'
    $cli = Join-Path $userBin 'pdf-stamp.exe'
    Assert-InstalledHelp $cli
    & $cli fonts | Out-Null
    Assert ($LASTEXITCODE -eq 0) 'installed CLI loads the common library'
    Assert (Test-Path (Join-Path $env:APPDATA 'Microsoft/Windows/Start Menu/Programs/PDF Stamp.lnk')) 'user shortcut'

    Invoke-Setup $systemInstaller "/S /D=$userRoot" $false
    Install-PreviousVersion 'system' $systemRoot $systemKey
    Invoke-Setup $systemInstaller "/S /D=$systemRoot"
    Assert (Test-Path $systemKey) 'system uninstall registration'
    Assert-InstalledHelp (Join-Path $systemBin 'pdf-stamp.exe')
    Assert ($machineEnvironment.GetValue('Path', $null, $expand).EndsWith(";$systemBin")) 'system PATH registration'
    Invoke-Setup (Join-Path $systemRoot 'uninstall.exe') '/S'
    Assert ($machineEnvironment.GetValue('Path', $null, $expand) -ceq $baselineSystemPath) 'system PATH restored'
    Assert (!(Test-Path $systemRoot)) 'system application directory removed'

    Invoke-Setup $userInstaller "/S /D=$systemRoot" $false
    Assert (!(Test-Path $systemRoot)) 'update cannot change directory'
    $previousVersion = '0.0.0'
    Set-ItemProperty $userKey 'DisplayVersion' $previousVersion
    $obsoleteFile = Join-Path $userRoot 'obsolete.txt'
    Set-Content -LiteralPath $obsoleteFile -Value 'old file' -NoNewline
    New-Item -ItemType Junction -Path (Join-Path $userRoot 'old-link') -Target $outside.FullName | Out-Null
    $untrusted = @('..\outside\keep.txt', $outsideFile, 'old-link\keep.txt', '*.txt', 'k?ep.txt', 'keep.txt:stream')
    Add-ManifestLines (@('obsolete.txt') + $untrusted)
    $previousHash = (Get-FileHash $manifest).Hash
    $lock = [IO.File]::Open($obsoleteFile, 'Open', 'Read', 'Read')
    try {
        Invoke-Setup $userInstaller '/S' $false
        Assert ((Get-FileHash $manifest).Hash -eq $previousHash) 'failed update retains manifest'
        Assert ((Get-ItemProperty $userKey).DisplayVersion -eq $previousVersion) 'failed update retains prior registration'
    }
    finally { $lock.Dispose() }

    Invoke-Setup $userInstaller '/S'
    Assert (!(Test-Path $obsoleteFile)) 'update removes only obsolete listed files'
    Assert ((Get-Content -Raw $outsideFile) -ceq 'outside') 'update ignored junction, absolute path and parent traversal'
    Assert ((Get-Content -Raw $keep) -ceq 'existing') 'update ignored wildcard entries'
    Assert ((Get-ItemProperty $userKey).DisplayVersion -eq $version) 'successful update registers new version'
    Assert-InstalledHelp $cli
    Assert-UserPath "$syntheticPath;$userBin"

    Rename-Item -LiteralPath $userBin -NewName 'saved-bin'
    New-Item -ItemType Junction -Path $userBin -Target $outside.FullName | Out-Null
    Invoke-Setup $userInstaller '/S' $false
    Assert (!(Test-Path (Join-Path $outside.FullName 'pdf-stamp.exe'))) 'update cannot write under a junction'
    Assert ((Get-Content -Raw $outsideFile) -ceq 'outside') 'junction target unchanged'
    (Get-Item -LiteralPath $userBin).Delete()
    Rename-Item -LiteralPath (Join-Path $userRoot 'saved-bin') -NewName 'bin'

    Add-ManifestLines $untrusted
    Invoke-Setup (Join-Path $userRoot 'uninstall.exe') '/S'
    Assert (!(Test-Path $userKey)) 'user registration removed'
    Assert (!(Test-Path $cli)) 'installed files removed'
    Assert ((Get-Content -Raw $outsideFile) -ceq 'outside') 'uninstall ignored out-of-root and junction entries'
    Assert ((Get-Content -Raw $keep) -ceq 'existing') 'uninstall preserves unlisted files'
    Assert-UserPath $syntheticPath

    $preexisting = "$syntheticPath;$userBin"
    $environment.SetValue('Path', $preexisting, 'ExpandString')
    Invoke-Setup $userInstaller "/S /D=$userRoot"
    Assert ((Get-ItemProperty $userKey).PathAdded -eq 0) 'does not claim an existing PATH entry'
    Invoke-Setup (Join-Path $userRoot 'uninstall.exe') '/S'
    Assert-UserPath $preexisting

    $environment.DeleteValue('Path', $false)
    Invoke-Setup $userInstaller '/S'
    $defaultRoot = Join-Path $env:LOCALAPPDATA 'Programs/PDF Stamp'
    Assert ((Get-ItemProperty $userKey).InstallLocation -ieq $defaultRoot) 'default user directory'
    Assert-UserPath (Join-Path $defaultRoot 'bin')
    Invoke-Setup (Join-Path $defaultRoot 'uninstall.exe') '/S'
    Assert ($null -eq $environment.GetValue('Path', $null, $expand)) 'originally absent PATH remains absent'
    'Passed Windows installer checks.'
}
finally {
    foreach ($registrationKey in $userKey, $systemKey) {
        if (Test-Path $registrationKey) {
            $remaining = Join-Path (Get-ItemProperty $registrationKey).InstallLocation 'uninstall.exe'
            if (Test-Path -LiteralPath $remaining) {
                Start-Process -FilePath $remaining -ArgumentList '/S' -Wait
            }
        }
    }
    if ($null -eq $oldPath) { $environment.DeleteValue('Path', $false) }
    else { $environment.SetValue('Path', $oldPath, $oldKind) }
    $environment.Dispose()
    $machineEnvironment.Dispose()
    Remove-Item -LiteralPath $work.FullName -Recurse -Force
}
