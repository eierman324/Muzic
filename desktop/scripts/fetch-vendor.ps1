# Downloads the desktop app's runtime files to desktop/vendor/ (not in Git):
#   - libmpv-2.dll  (playback, LGPL)  from github.com/shinchiro/mpv-winbuild-cmake
#   - cloudflared.exe (Quick Tunnel, Apache-2.0) from github.com/cloudflare/cloudflared
# Deno, yt-dlp and bgutil (YouTube Music source) are downloaded by the app on first use.
# Versions are pinned so builds stay reproducible.

$ErrorActionPreference = 'Stop'
# x64 or ARM64 (Windows on ARM); cloudflared has no ARM64 build and runs emulated
$arm = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64'
$MpvTag = '20261204'
$MpvAsset = if ($arm) { 'mpv-dev-aarch64-20261204-git-97f1d50712.7z' } else { 'mpv-dev-x86_64-20261204-git-97f1d50712.7z' }
$CloudflaredTag = '2026.12.0'

$vendor = Join-Path $PSScriptRoot '..\vendor'
New-Item -ItemType Directory -Force $vendor | Out-Null
$vendor = (Resolve-Path $vendor).Path
$tmp = Join-Path $vendor '_download'
New-Item -ItemType Directory -Force $tmp | Out-Null

if (-not (Test-Path (Join-Path $vendor 'libmpv-2.dll'))) {
    $archive = Join-Path $tmp $MpvAsset
    Write-Host "Downloading $MpvAsset ..."
    Invoke-WebRequest "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/$MpvTag/$MpvAsset" -OutFile $archive -UseBasicParsing
    $extract = Join-Path $tmp 'mpv'
    New-Item -ItemType Directory -Force $extract | Out-Null
    tar -xf $archive -C $extract
    if ($LASTEXITCODE -ne 0) { throw "Extracting $MpvAsset failed (tar without 7z support?)" }
    $dll = Get-ChildItem $extract -Recurse -Filter 'libmpv-2.dll' | Select-Object -First 1
    if (-not $dll) { throw 'libmpv-2.dll not found in the archive' }
    Copy-Item $dll.FullName $vendor
    Write-Host 'libmpv-2.dll ready'
}

if (-not (Test-Path (Join-Path $vendor 'cloudflared.exe'))) {
    Write-Host "Downloading cloudflared $CloudflaredTag ..."
    Invoke-WebRequest "https://github.com/cloudflare/cloudflared/releases/download/$CloudflaredTag/cloudflared-windows-amd64.exe" -OutFile (Join-Path $vendor 'cloudflared.exe') -UseBasicParsing
    Write-Host 'cloudflared.exe ready'
}

Remove-Item -Recurse -Force $tmp
Get-ChildItem $vendor | Select-Object Name, Length
