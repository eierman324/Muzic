# MuzicStream backend with Bun. Build in this folder: docker build -t muzic-backend .
FROM oven/bun:1-alpine
WORKDIR /app
COPY package.json bun.lock ./
RUN bun install --production --frozen-lockfile
COPY src src
ENV PORT=8790 DB_PATH=/data/muzic.db
RUN mkdir /data && chown bun /data
VOLUME /data
EXPOSE 8790
USER bun
CMD ["bun", "src/server.ts"]
