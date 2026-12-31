param(
    [switch]$SkipStage,
    [switch]$NoZip
)
# Builds the Windows installer (Maglev-Desktop-Setup-<version>.exe) in dist\.
# Requires Inno Setup 6.3+ or 7 (ISCC.exe). Install it per-user with:
#   winget install --id JRSoftware.InnoSetup.7 -e
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$version = (Get-Content (Join-Path $root 'Cargo.toml') -Raw | Select-String -Pattern '(?m)^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value

if (-not $SkipStage) {
    & (Join-Path $PSScriptRoot 'stage-dist.ps1') -NoZip:$NoZip | Out-Host
    if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { throw "stage-dist.ps1 failed with exit code $LASTEXITCODE" }
}

$candidates = @(
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 7\ISCC.exe'),
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7\ISCC.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 7\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
)
$iscc = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) {
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd) { $iscc = $cmd.Source }
}
if (-not $iscc) {
    throw "Inno Setup compiler (ISCC.exe) was not found. Install Inno Setup 7 (winget install --id JRSoftware.InnoSetup.7 -e) and run this script again."
}

$iss = Join-Path $root 'installer\MaglevDesktop.iss'
& $iscc "/DAppVersion=$version" $iss
if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }

$setup = Join-Path $root "dist\Maglev-Desktop-Setup-$version.exe"
if (-not (Test-Path $setup)) { throw "The installer was not produced: $setup" }
$f = Get-Item $setup
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash
"Installer: {0} ({1:N1} MB)" -f $f.FullName, ($f.Length / 1MB)
"SHA256: $hash"
