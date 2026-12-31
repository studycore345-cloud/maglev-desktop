param(
    [string]$Configuration = 'release',
    [switch]$NoZip
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$targetDir = Join-Path $root "target\$Configuration"
$exe = Join-Path $targetDir 'maglev-desktop.exe'
if (-not (Test-Path $exe)) { throw "Build output not found: $exe. Run 'cargo build --$Configuration' first." }
$dll = Join-Path $targetDir 'WebView2Loader.dll'
if (-not (Test-Path $dll)) { throw "WebView2Loader.dll was not copied next to the executable: $dll" }

$distRoot = Join-Path $root 'dist'
$out = Join-Path $distRoot 'Maglev Desktop'
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force -Path $out | Out-Null

Copy-Item $exe (Join-Path $out 'maglev-desktop.exe')
Copy-Item $dll (Join-Path $out 'WebView2Loader.dll')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $out 'LICENSE')
Copy-Item (Join-Path $root 'README.md') (Join-Path $out 'README.md')
Copy-Item (Join-Path $root 'THIRD_PARTY.md') (Join-Path $out 'THIRD_PARTY.md')

foreach ($sub in @('bin', 'filters')) {
    $src = Join-Path $root "resources\$sub"
    $dst = Join-Path $out "resources\$sub"
    New-Item -ItemType Directory -Force -Path $dst | Out-Null
    Get-ChildItem $src -File | ForEach-Object { Copy-Item $_.FullName (Join-Path $dst $_.Name) }
}

$ver = (Get-Content (Join-Path $root 'Cargo.toml') -Raw | Select-String -Pattern '(?m)^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$zip = Join-Path $distRoot "Maglev-Desktop-$ver-windows-x64.zip"
if (-not $NoZip) {
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path $out -DestinationPath $zip -CompressionLevel Optimal
}

$files = Get-ChildItem $out -Recurse -File
$bytes = ($files | Measure-Object Length -Sum).Sum
"Staged {0} files, {1:N1} MB -> {2}" -f $files.Count, ($bytes / 1MB), $out
if (-not $NoZip) { "Zip {0:N1} MB -> {1}" -f ((Get-Item $zip).Length / 1MB), $zip }
