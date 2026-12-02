# Muzic-Quelle „YouTube Music“: Node-Server + yt-dlp
# (mit dem Plugin bgutil-ytdlp-pot-provider und Deno als JavaScript-Laufzeit für yt-dlp)
FROM denoland/deno:bin-2.4.5 AS deno

FROM node:22-bookworm-slim

RUN apt-get update \
 && apt-get install -y --no-install-recommends python3 python3-venv ca-certificates tini \
 && rm -rf /var/lib/apt/lists/*

# yt-dlp läuft in einem eigenen venv, damit es beim Start aktualisiert werden kann
ENV VENV=/opt/ytdlp PATH=/opt/ytdlp/bin:$PATH
RUN python3 -m venv $VENV \
 && $VENV/bin/pip install --no-cache-dir -U "yt-dlp[default]" bgutil-ytdlp-pot-provider \
 && chown -R node:node $VENV

COPY --from=deno /deno /usr/local/bin/deno

WORKDIR /app
COPY --chown=node:node package.json ./
COPY --chown=node:node server ./server
COPY --chown=node:node docker-entrypoint.sh ./
RUN chmod +x docker-entrypoint.sh

USER node
ENV NODE_ENV=production PORT=8080
EXPOSE 8080
ENTRYPOINT ["/usr/bin/tini", "--", "./docker-entrypoint.sh"]
CMD ["node", "server/index.js"]
