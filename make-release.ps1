# Package the release build into release\MikuraVideoLibrary-<version>-win-x64.zip.
# Run `npm run tauri build` first.
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$version = (Get-Content (Join-Path $root 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
$bin = Join-Path $root 'src-tauri\target\release'
$files = @(
    (Join-Path $bin 'mikura-video-library.exe'),
    (Join-Path $bin 'ffmpeg.exe'),
    (Join-Path $bin 'ffprobe.exe'),
    (Join-Path $bin 'FFMPEG-LICENSE.txt'),
    (Join-Path $root 'README.md'),
    (Join-Path $root 'LICENSE')
)
foreach ($f in $files) { if (-not (Test-Path $f)) { throw "missing: $f" } }

$outDir = Join-Path $root 'release'
New-Item -ItemType Directory -Force $outDir | Out-Null
$stage = Join-Path $outDir "MikuraVideoLibrary-$version"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory $stage | Out-Null
Copy-Item $files $stage
# Screenshots referenced by README.md
$shots = Join-Path $root 'docs\screenshots'
if (Test-Path $shots) {
    $shotDst = Join-Path $stage 'docs\screenshots'
    New-Item -ItemType Directory -Force $shotDst | Out-Null
    Copy-Item (Join-Path $shots '*') $shotDst
}

$zip = Join-Path $outDir "MikuraVideoLibrary-$version-win-x64.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $stage -DestinationPath $zip -CompressionLevel Optimal
Remove-Item $stage -Recurse -Force
Get-Item $zip | Select-Object FullName, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } }
