#!/usr/bin/env bash
# Downloads the desktop app's runtime files for macOS/Linux to desktop/vendor/ (not in Git).
#   - cloudflared (Quick Tunnel, Apache-2.0) from github.com/cloudflare/cloudflared
# Deno, yt-dlp and bgutil (YouTube Music source) are downloaded by the app on first use.
# libmpv comes from the system here: macOS `brew install mpv`, Linux `apt install libmpv2`
# (or libmpv-dev for building). Windows: scripts/fetch-vendor.ps1.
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
    *) echo "Not supported: $(uname -s)-$(uname -m)" >&2; exit 1 ;;
  esac
  chmod +x "$VENDOR/cloudflared"
  echo "cloudflared ready"
fi
ls -l "$VENDOR"
