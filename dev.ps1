# Start the app in development mode (cargo may not be on PATH in an old shell).
# The dev build keeps its data (DB, thumbnails, cache, WebView2 profile) in .devdata.
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:MIKURA_DATA_DIR = Join-Path $PSScriptRoot '.devdata'
Set-Location $PSScriptRoot
npm run tauri dev
