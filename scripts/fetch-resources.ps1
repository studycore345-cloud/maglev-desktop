param(
    [string]$BinDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'resources\bin'),
    [switch]$SkipYtDlp,
    [switch]$SkipFfmpeg
)
# Downloads the external helper programs that Maglev Desktop bundles at runtime:
#   - yt-dlp.exe  (site video extraction)
#   - ffmpeg.exe, ffprobe.exe and the FFmpeg shared DLLs (stream merging / remuxing)
# They are not stored in git because they are large third-party binaries.
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $BinDir | Out-Null

if (-not $SkipYtDlp) {
    $ytdlp = Join-Path $BinDir 'yt-dlp.exe'
    Write-Output "Downloading yt-dlp.exe ..."
    curl.exe -sS -L --retry 3 -m 900 -o $ytdlp 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe'
    if ($LASTEXITCODE -ne 0) { throw "yt-dlp download failed (curl exit $LASTEXITCODE)" }
    Write-Output ("yt-dlp.exe  {0:N1} MB" -f ((Get-Item $ytdlp).Length / 1MB))
}

if (-not $SkipFfmpeg) {
    $zip = Join-Path $env:TEMP 'maglev-ffmpeg-win64-gpl-shared.zip'
    $extract = Join-Path $env:TEMP 'maglev-ffmpeg-extract'
    $url = 'https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl-shared.zip'
    Write-Output "Downloading FFmpeg (win64-gpl-shared) ..."
    curl.exe -sS -L --retry 3 -m 1800 -o $zip $url
    if ($LASTEXITCODE -ne 0) { throw "FFmpeg download failed (curl exit $LASTEXITCODE)" }
    if (Test-Path $extract) { Remove-Item $extract -Recurse -Force }
    Expand-Archive -Path $zip -DestinationPath $extract -Force
    foreach ($name in @('ffmpeg.exe', 'ffprobe.exe')) {
        $src = Get-ChildItem $extract -Recurse -Filter $name -File | Select-Object -First 1
        if (-not $src) { throw "$name was not found in the FFmpeg archive" }
        Copy-Item $src.FullName (Join-Path $BinDir $name) -Force
    }
    $dlls = Get-ChildItem $extract -Recurse -Filter '*.dll' -File | Where-Object { $_.Name -match '^(av|sw)[a-z]+-\d+\.dll$' }
    foreach ($dll in $dlls) { Copy-Item $dll.FullName (Join-Path $BinDir $dll.Name) -Force }
    Remove-Item $extract -Recurse -Force
    Write-Output ("Copied {0} FFmpeg files to {1}" -f ($dlls.Count + 2), $BinDir)
}

$filters = Join-Path (Split-Path -Parent $BinDir) 'filters'
if (-not (Test-Path (Join-Path $filters 'ublock-filters.txt'))) {
    Write-Warning "Filter lists are missing from $filters; the built-in browser ad blocker needs them."
}
Get-ChildItem $BinDir -File | Sort-Object Name | ForEach-Object { "{0,10:N1} MB  {1}" -f ($_.Length / 1MB), $_.Name }
