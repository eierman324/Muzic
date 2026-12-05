#!/usr/bin/env bash
# Lädt die Laufzeit-Dateien der Desktop-App für macOS/Linux nach desktop/vendor/ (nicht im Git).
#   - cloudflared (Quick Tunnel, Apache-2.0) aus github.com/cloudflare/cloudflared
#   - deno, yt-dlp, bgutil-ytdlp-pot-provider für die Quellen aus sources/
# libmpv kommt hier aus dem System: macOS `brew install mpv`, Linux `apt install libmpv2`
# (bzw. libmpv-dev zum Bauen). Windows: scripts/fetch-vendor.ps1.
set -euo pipefail

CLOUDFLARED_TAG="2026.12.0"
VENDOR="$(cd "$(dirname "$0")/.." && pwd)/vendor"
mkdir -p "$VENDOR"
BASE="https://github.com/cloudflare/cloudflared/releases/download/$CLOUDFLARED_TAG"

if [ ! -f "$VENDOR/cloudflared" ]; then
  case "$(uname -s)-$(uname -m)" in
    Darwin-arm64)  curl -fsSL "$BASE/cloudflared-darwin-arm64.tgz" | tar -xz -C "$VENDOR" ;;
    Darwin-x86_64) curl -fsSL "$BASE/cloudflared-darwin-amd64.tgz" | tar -xz -C "$VENDOR" ;;
    Linux-x86_64)  curl -fsSL -o "$VENDOR/cloudflared" "$BASE/cloudflared-linux-amd64" ;;
    Linux-aarch64) curl -fsSL -o "$VENDOR/cloudflared" "$BASE/cloudflared-linux-arm64" ;;
    *) echo "Nicht unterstützt: $(uname -s)-$(uname -m)" >&2; exit 1 ;;
  esac
  chmod +x "$VENDOR/cloudflared"
  echo "cloudflared bereit"
fi
# Quellen aus dem Repo: Deno, yt-dlp + bgutil (wie fetch-vendor.ps1)
DENO_TAG="v2.9.8"
YTDLP_TAG="2026.11.23"
BGUTIL_TAG="2.0.2"
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)  DENO_TARGET="aarch64-apple-darwin";      YTDLP_ASSET="yt-dlp_macos" ;;
  Darwin-x86_64) DENO_TARGET="x86_64-apple-darwin";       YTDLP_ASSET="yt-dlp_macos" ;;
  Linux-x86_64)  DENO_TARGET="x86_64-unknown-linux-gnu";  YTDLP_ASSET="yt-dlp_linux" ;;
  Linux-aarch64) DENO_TARGET="aarch64-unknown-linux-gnu"; YTDLP_ASSET="yt-dlp_linux_aarch64" ;;
esac
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

if [ ! -f "$VENDOR/deno" ]; then
  curl -fsSL -o "$TMP/deno.zip" "https://github.com/denoland/deno/releases/download/$DENO_TAG/deno-$DENO_TARGET.zip"
  unzip -o -q "$TMP/deno.zip" -d "$VENDOR"
  chmod +x "$VENDOR/deno"
  echo "deno bereit"
fi
if [ ! -f "$VENDOR/yt-dlp" ]; then
  curl -fsSL -o "$VENDOR/yt-dlp" "https://github.com/yt-dlp/yt-dlp/releases/download/$YTDLP_TAG/$YTDLP_ASSET"
  chmod +x "$VENDOR/yt-dlp"
fi
mkdir -p "$VENDOR/yt-dlp-plugins"
[ -f "$VENDOR/yt-dlp-plugins/bgutil-ytdlp-pot-provider.zip" ] || curl -fsSL -o "$VENDOR/yt-dlp-plugins/bgutil-ytdlp-pot-provider.zip" \
  "https://github.com/Brainicism/bgutil-ytdlp-pot-provider/releases/download/$BGUTIL_TAG/bgutil-ytdlp-pot-provider.zip"
if [ ! -f "$VENDOR/bgutil/node_modules/.deno-ready" ]; then
  curl -fsSL "https://github.com/Brainicism/bgutil-ytdlp-pot-provider/archive/refs/tags/$BGUTIL_TAG.tar.gz" | tar -xz -C "$TMP"
  rm -rf "$VENDOR/bgutil"
  mv "$TMP/bgutil-ytdlp-pot-provider-$BGUTIL_TAG/server" "$VENDOR/bgutil"
  (cd "$VENDOR/bgutil" && "$VENDOR/deno" install --allow-scripts=npm:canvas --frozen)
  touch "$VENDOR/bgutil/node_modules/.deno-ready"
  echo "bgutil-Server bereit"
fi
ls -l "$VENDOR"
