# Lädt die Laufzeit-Dateien der Desktop-App nach desktop/vendor/ (nicht im Git):
#   - libmpv-2.dll  (Wiedergabe, LGPL)  aus github.com/shinchiro/mpv-winbuild-cmake
#   - cloudflared.exe (Quick Tunnel, Apache-2.0) aus github.com/cloudflare/cloudflared
#   - deno.exe (MIT) für den bgutil-Server und yt-dlp (Quelle YouTube Music)
#   - yt-dlp.exe (Unlicense) + bgutil-ytdlp-pot-provider (GPL-3.0) für YouTube Music
# Versionen sind fest eingetragen, damit Builds reproduzierbar bleiben.

$ErrorActionPreference = 'Stop'
$MpvTag = '20261204'
$MpvAsset = 'mpv-dev-x86_64-20261204-git-97f1d50712.7z'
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
    Write-Host "Lade $MpvAsset ..."
    Invoke-WebRequest "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/$MpvTag/$MpvAsset" -OutFile $archive -UseBasicParsing
    $extract = Join-Path $tmp 'mpv'
    New-Item -ItemType Directory -Force $extract | Out-Null
    tar -xf $archive -C $extract
    if ($LASTEXITCODE -ne 0) { throw "Entpacken von $MpvAsset fehlgeschlagen (tar ohne 7z-Unterstützung?)" }
    $dll = Get-ChildItem $extract -Recurse -Filter 'libmpv-2.dll' | Select-Object -First 1
    if (-not $dll) { throw 'libmpv-2.dll nicht im Archiv gefunden' }
    Copy-Item $dll.FullName $vendor
    Write-Host 'libmpv-2.dll bereit'
}

if (-not (Test-Path (Join-Path $vendor 'cloudflared.exe'))) {
    Write-Host "Lade cloudflared $CloudflaredTag ..."
    Invoke-WebRequest "https://github.com/cloudflare/cloudflared/releases/download/$CloudflaredTag/cloudflared-windows-amd64.exe" -OutFile (Join-Path $vendor 'cloudflared.exe') -UseBasicParsing
    Write-Host 'cloudflared.exe bereit'
}

# Quellen aus dem Repo (sources/) per One-Click: YouTube Music braucht Deno für bgutil und yt-dlp.
if (-not (Test-Path (Join-Path $vendor 'deno.exe'))) {
    Write-Host "Lade Deno $DenoTag ..."
    $zip = Join-Path $tmp 'deno.zip'
    Invoke-WebRequest "https://github.com/denoland/deno/releases/download/$DenoTag/deno-x86_64-pc-windows-msvc.zip" -OutFile $zip -UseBasicParsing
    Expand-Archive $zip -DestinationPath $vendor -Force
    Write-Host 'deno.exe bereit'
}

# YouTube Music: yt-dlp + bgutil (PO-Token). Das Plugin liegt im Plugin-Ordner neben yt-dlp.
if (-not (Test-Path (Join-Path $vendor 'yt-dlp.exe'))) {
    Write-Host "Lade yt-dlp $YtDlpTag ..."
    Invoke-WebRequest "https://github.com/yt-dlp/yt-dlp/releases/download/$YtDlpTag/yt-dlp.exe" -OutFile (Join-Path $vendor 'yt-dlp.exe') -UseBasicParsing
}
$plugins = Join-Path $vendor 'yt-dlp-plugins'
if (-not (Test-Path (Join-Path $plugins 'bgutil-ytdlp-pot-provider.zip'))) {
    New-Item -ItemType Directory -Force $plugins | Out-Null
    Invoke-WebRequest "https://github.com/Brainicism/bgutil-ytdlp-pot-provider/releases/download/$BgutilTag/bgutil-ytdlp-pot-provider.zip" -OutFile (Join-Path $plugins 'bgutil-ytdlp-pot-provider.zip') -UseBasicParsing
}
$bgutil = Join-Path $vendor 'bgutil'
if (-not (Test-Path (Join-Path $bgutil 'node_modules\.deno-ready'))) {
    Write-Host "Lade bgutil-Server $BgutilTag ..."
    $tgz = Join-Path $tmp 'bgutil.tar.gz'
    Invoke-WebRequest "https://github.com/Brainicism/bgutil-ytdlp-pot-provider/archive/refs/tags/$BgutilTag.tar.gz" -OutFile $tgz -UseBasicParsing
    tar -xzf $tgz -C $tmp
    if (Test-Path $bgutil) { Remove-Item -Recurse -Force $bgutil }
    Move-Item (Join-Path $tmp "bgutil-ytdlp-pot-provider-$BgutilTag\server") $bgutil
    Push-Location $bgutil
    # Deno schreibt Fortschritt nach stderr, das ist kein Fehler
    $ErrorActionPreference = 'Continue'
    & (Join-Path $vendor 'deno.exe') install --allow-scripts=npm:canvas --frozen 2>&1 | Out-Null
    $ok = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    Pop-Location
    if ($ok -ne 0) { throw 'deno install für bgutil fehlgeschlagen' }
    New-Item -ItemType File (Join-Path $bgutil 'node_modules\.deno-ready') | Out-Null
    Write-Host 'bgutil-Server bereit'
}

Remove-Item -Recurse -Force $tmp
Get-ChildItem $vendor | Select-Object Name, Length
