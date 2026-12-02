#!/bin/sh
# YouTube ändert oft etwas, yt-dlp zieht schnell nach. Deshalb bei jedem Start
# yt-dlp und das bgutil-Plugin aktualisieren (Neustart des Containers = Update).
# Mit YTDLP_AUTO_UPDATE=0 abschaltbar.
if [ "${YTDLP_AUTO_UPDATE:-1}" = "1" ]; then
  echo "Aktualisiere yt-dlp und bgutil-Plugin ..."
  timeout 120 pip install --no-cache-dir -q -U "yt-dlp[default]" bgutil-ytdlp-pot-provider \
    || echo "Update fehlgeschlagen, nutze vorhandene Version"
fi
echo "yt-dlp $(yt-dlp --version 2>/dev/null || echo '?')"
exec "$@"
