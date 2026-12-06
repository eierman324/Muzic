#!/bin/sh
# YouTube changes often and yt-dlp follows quickly. So on every start, update
# yt-dlp and the bgutil plugin (restarting the container = update).
# Turn off with YTDLP_AUTO_UPDATE=0.
if [ "${YTDLP_AUTO_UPDATE:-1}" = "1" ]; then
  echo "Updating yt-dlp and the bgutil plugin ..."
  timeout 120 pip install --no-cache-dir -q -U "yt-dlp[default]" bgutil-ytdlp-pot-provider \
    || echo "Update failed, using the installed version"
fi
echo "yt-dlp $(yt-dlp --version 2>/dev/null || echo '?')"
exec "$@"
