param(
    [string]$OutZip = "$env:TEMP\opencode\ffmpeg-shared.zip",
    [int]$Parts = 12
)
$ErrorActionPreference = 'Stop'
$url = 'https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl-shared.zip'
$dir = "$env:TEMP\opencode\ffmpeg-shared-parts"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$head = curl.exe -sS -I -L -m 30 $url
$lenLine = $head | Where-Object { $_ -match '^Content-Length:\s*(\d+)' } | Select-Object -Last 1
$loc = ($head | Where-Object { $_ -match '^Location:\s*(https://release-assets)' } | Select-Object -Last 1)
if (-not $lenLine -or -not $loc) { throw "Could not resolve release headers" }
$len = [int64]($lenLine -replace '^Content-Length:\s*', '').Trim()
$direct = ($loc -replace '^Location:\s*', '').Trim()
Write-Output "Size: $len"
$chunk = [math]::Ceiling($len / $Parts)
$procs = @()
for ($i = 0; $i -lt $Parts; $i++) {
    $s = $i * $chunk
    $e = [Math]::Min($len - 1, ($i + 1) * $chunk - 1)
    if ($s -gt $e) { continue }
    $out = Join-Path $dir ("part{0:D2}" -f $i)
    Remove-Item $out -ErrorAction SilentlyContinue
    $procs += Start-Process -FilePath 'curl.exe' -ArgumentList @('-sS', '-L', '-m', '900', '--retry', '2', '-r', "$s-$e", '-o', $out, $direct) -PassThru -WindowStyle Hidden
}
$procs | Wait-Process
foreach ($p in $procs) {
    if ($p.ExitCode -ne 0) { Write-Output "curl exit $($p.Id): $($p.ExitCode)" }
}
$fs = [System.IO.File]::Create($OutZip)
$total = 0
foreach ($p in (Get-ChildItem $dir | Sort-Object Name)) {
    $bytes = [System.IO.File]::ReadAllBytes($p.FullName)
    $fs.Write($bytes, 0, $bytes.Length)
    $total += $bytes.Length
}
$fs.Dispose()
Write-Output "Wrote $OutZip ($total bytes, expected $len)"
