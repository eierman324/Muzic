#!/usr/bin/env bash
# Writes a THIRD-PARTY.txt: MuzicStream's LICENSE, the given notices (local file or URL), then the
# license texts of all Rust crates the given Cargo.toml uses (cargo-about, see about.toml).
# Usage: third-party.sh <Cargo.toml> <output> ["Title=path-or-url" ...]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
manifest="$1" out="$2"
shift 2
mkdir -p "$(dirname "$out")"
{
  printf 'MuzicStream - licenses and third-party notices\n========================================\n\n'
  cat "$here/../../LICENSE"
  for item in "$@"; do
    title="${item%%=*}" src="${item#*=}"
    printf '\n\n========================================================================\n%s\n========================================================================\n\n' "$title"
    if [[ "$src" == http* ]]; then curl -fsSL "$src"; else cat "$src"; fi
  done
  printf '\n\n========================================================================\n'
  cargo about generate --locked -c "$here/about.toml" -m "$manifest" "$here/third-party.hbs"
} > "$out"
echo "wrote $out ($(wc -c < "$out") bytes)"
