# MuzicStream source "YouTube Music": Rust server + yt-dlp
# (with the plugin bgutil-ytdlp-pot-provider and Deno as JavaScript runtime for yt-dlp)
FROM rust:1-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock youtube-music.rs ./
RUN cargo build --release --locked --bin muzic-youtube-music

FROM denoland/deno:bin-2.4.5 AS deno

FROM debian:bookworm-slim

RUN apt-get update \
 && apt-get install -y --no-install-recommends python3 python3-venv ca-certificates tini \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --create-home --uid 1000 muzic

# yt-dlp lives in its own venv so it can be updated on start
ENV VENV=/opt/ytdlp PATH=/opt/ytdlp/bin:$PATH
RUN python3 -m venv $VENV \
 && $VENV/bin/pip install --no-cache-dir -U "yt-dlp[default]" bgutil-ytdlp-pot-provider \
 && chown -R muzic:muzic $VENV

COPY --from=deno /deno /usr/local/bin/deno
COPY --from=build /src/target/release/muzic-youtube-music /usr/local/bin/muzic-youtube-music
COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh
RUN chmod +x /usr/local/bin/docker-entrypoint.sh

USER muzic
ENV PORT=8080
EXPOSE 8080
ENTRYPOINT ["/usr/bin/tini", "--", "docker-entrypoint.sh"]
CMD ["muzic-youtube-music"]
