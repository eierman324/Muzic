# Downloads the desktop app's runtime files to desktop/vendor/ (not in Git):
#   - libmpv-2.dll  (playback, LGPL)  from github.com/shinchiro/mpv-winbuild-cmake
#   - cloudflared.exe (Quick Tunnel, Apache-2.0) from github.com/cloudflare/cloudflared
#   - deno.exe (MIT) for the bgutil server and yt-dlp (YouTube Music source)
#   - yt-dlp.exe (Unlicense) + bgutil-ytdlp-pot-provider (GPL-3.0) for YouTube Music
# Versions are pinned so builds stay reproducible.

$ErrorActionPreference = 'Stop'
# x64 or ARM64 (Windows on ARM); cloudflared has no ARM64 build and runs emulated
$arm = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64'
$MpvTag = '20261204'
$MpvAsset = if ($arm) { 'mpv-dev-aarch64-20261204-git-97f1d50712.7z' } else { 'mpv-dev-x86_64-20261204-git-97f1d50712.7z' }
$DenoTarget = if ($arm) { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$YtDlpAsset = if ($arm) { 'yt-dlp_arm64.exe' } else { 'yt-dlp.exe' }
$CloudflaredTag = '2026.12.0'
$DenoTag = 'v2.9.8'
$YtDlpTag = '2026.11.23'
$BgutilTag = '2.0.2'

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

# One-click repo sources (sources/): YouTube Music needs Deno for bgutil and yt-dlp.
if (-not (Test-Path (Join-Path $vendor 'deno.exe'))) {
    Write-Host "Downloading Deno $DenoTag ..."
    $zip = Join-Path $tmp 'deno.zip'
    Invoke-WebRequest "https://github.com/denoland/deno/releases/download/$DenoTag/deno-$DenoTarget.zip" -OutFile $zip -UseBasicParsing
    Expand-Archive $zip -DestinationPath $vendor -Force
    Write-Host 'deno.exe ready'
}

# YouTube Music: yt-dlp + bgutil (PO token). The plugin lives in the plugin folder next to yt-dlp.
if (-not (Test-Path (Join-Path $vendor 'yt-dlp.exe'))) {
    Write-Host "Downloading yt-dlp $YtDlpTag ..."
    Invoke-WebRequest "https://github.com/yt-dlp/yt-dlp/releases/download/$YtDlpTag/$YtDlpAsset" -OutFile (Join-Path $vendor 'yt-dlp.exe') -UseBasicParsing
}
$plugins = Join-Path $vendor 'yt-dlp-plugins'
if (-not (Test-Path (Join-Path $plugins 'bgutil-ytdlp-pot-provider.zip'))) {
    New-Item -ItemType Directory -Force $plugins | Out-Null
    Invoke-WebRequest "https://github.com/Brainicism/bgutil-ytdlp-pot-provider/releases/download/$BgutilTag/bgutil-ytdlp-pot-provider.zip" -OutFile (Join-Path $plugins 'bgutil-ytdlp-pot-provider.zip') -UseBasicParsing
}
$bgutil = Join-Path $vendor 'bgutil'
if (-not (Test-Path (Join-Path $bgutil 'node_modules\.deno-ready'))) {
    Write-Host "Downloading bgutil server $BgutilTag ..."
    $tgz = Join-Path $tmp 'bgutil.tar.gz'
    Invoke-WebRequest "https://github.com/Brainicism/bgutil-ytdlp-pot-provider/archive/refs/tags/$BgutilTag.tar.gz" -OutFile $tgz -UseBasicParsing
    tar -xzf $tgz -C $tmp
    if (Test-Path $bgutil) { Remove-Item -Recurse -Force $bgutil }
    Move-Item (Join-Path $tmp "bgutil-ytdlp-pot-provider-$BgutilTag\server") $bgutil
    Push-Location $bgutil
    # Deno writes progress to stderr, that is not an error
    $ErrorActionPreference = 'Continue'
    & (Join-Path $vendor 'deno.exe') install --allow-scripts=npm:canvas --frozen 2>&1 | Out-Null
    $ok = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    Pop-Location
    if ($ok -ne 0) { throw 'deno install for bgutil failed' }
    New-Item -ItemType File (Join-Path $bgutil 'node_modules\.deno-ready') | Out-Null
    Write-Host 'bgutil server ready'
}

Remove-Item -Recurse -Force $tmp
Get-ChildItem $vendor | Select-Object Name, Length
