**English** | [Deutsch](BACKEND-API.de.md)

# MuzicStream Backend API – Version 1 (draft)

A **backend** gives the players accounts and sync of the library, and recognizes opened audio files. It plays no music: search, metadata, lyrics and playback come from the [sources](SOURCE-API.md). The official instance is **MuzicStream Hub** at `https://hub.muzic.stream`; anyone can run their own (see [`backend/`](../backend/)).

Songs use the format of [SONG-FORMAT.md](SONG-FORMAT.md).

All answers are JSON, CORS is open. Errors: `{"error": "…"}` with status 400 (wrong input), 401 (not logged in), 404 (not found) or 429 (more than 60 requests per minute, see `Retry-After`).

---

## `GET /`

```json
{ "muzicBackend": 1, "name": "MuzicStream Hub", "version": "0.2.0", "features": ["accounts", "sync"], "contact": "https://…" }
```

`features` lists what the backend offers: `accounts` and `sync` only with a database, `identify` only with an AcoustID key (see below). `contact` may be `null`.

## Song recognition

Only when `features` contains `identify`.

**`POST /v1/identify`** `{"fingerprint": "AQAD…", "duration": 215}` → `{"match": {"title": "…", "artist": "…"}}` or `{"match": null}`. `fingerprint` is the compressed [Chromaprint](https://acoustid.org/chromaprint) of the first two minutes, `duration` the length of the whole file in seconds. The backend asks [AcoustID](https://acoustid.org) with its own key and stores nothing. Without a key: 501.

## Accounts

Only when `features` contains `accounts` (the backend has a database). Login is with a 6-digit code sent by mail; there are no passwords. Other login methods (Discord, Google) may follow.

**`POST /v1/auth/email/start`** `{"email": "…"}` → `{"ok": true}`. Sends a code that is valid for 10 minutes. The answer is the same whether an account exists or not. At most 5 mails per address and hour (then 429).

**`POST /v1/auth/email/verify`** `{"email": "…", "code": "123456", "device": "Firefox on Windows"}` → `{"token": "…", "user": {"id": "…", "email": "…"}}`. Creates the account the first time. A code works once; after 5 wrong tries a new one is needed (400 `invalid code`).

Everything below needs `Authorization: Bearer <token>` (401 without a valid one). The backend stores only a hash of the token. A session ends after a year without use.

- `POST /v1/auth/logout`: ends this session.
- `GET /v1/me` → `{"id", "email", "created"}`
- `DELETE /v1/me` `{"code": "…"}`: deletes the account with all its data. Needs a fresh code: first `POST /v1/auth/email/start` with the account's address.
- `GET /v1/sessions` → `[{"id", "device", "created", "seen", "current"}]`, `DELETE /v1/sessions/{id}` logs a device out.
- `GET /v1/export` → `{"user": {…}, "records": [ … ], "sources": [ … ]}`: all data of the account.

Times are Unix time in **milliseconds**.

## Sync

Only when `features` contains `sync`. The library stays in the player; the backend keeps a copy as **records**:

```json
{ "collection": "favorites", "id": "b3Blbi5zcG90aWZ5…", "updated": 1765190000000, "data": { "song": { }, "at": 1765190000 } }
```

| `collection` | `id` | `data` |
|---|---|---|
| `favorites` | song ID | entry of `favorites` in the [library file](SONG-FORMAT.md#3-library-file) |
| `saved` | `ref` of the page | entry of `saved` |
| `playlists` | `uid` | entry of `playlists`, with all songs |
| `history` | `<song ID>~<at>` | entry of `history` |
| `sources` | address of the source | `{"url", "name", "enabled", "order"}`, a password only if the user turns that on |
| `settings` | name of the setting | its value; an own equalizer preset is `eqPreset:<name>` → `{"name", "eq": [10 gains in dB]}` |

A deleted record is `{"collection", "id", "updated", "deleted": true}` without `data`.

**`POST /v1/sync`** `{"changes": [record, …]}` → `{"seq": 42, "applied": 3}`. At most 500 changes and 1.5 MB per call (else 400 or 413). Per record the change with the larger `updated` wins; older ones are ignored (`applied` counts the accepted ones). `updated` more than a day in the future is cut to a day. The backend keeps the newest 2000 history entries and at most 50,000 records per account.

**`GET /v1/sync?since=<seq>`** → `{"seq": 42, "more": false, "changes": [record, …]}`: every record changed after `seq`, oldest first, at most 500. With `more: true`, ask again with the returned `seq`. A player remembers the last `seq`; `since=0` gets everything.

How a player syncs: at login it sends its whole library (nothing is deleted, as with the import of a library file) and then fetches everything. After that it sends each change as it happens and fetches with `since` at start and every few minutes.

## Fixed addresses for hosted sources

Only with accounts. A player that hosts a source on the user's device and shares it through a tunnel whose address changes on every start (Cloudflare quick tunnel) reports the current address; the source then keeps a fixed address `<index>/user/<user id>/<source id>/`. The backend is only an index: audio and API traffic go straight to the tunnel. `<index>` is the setting `SOURCE_INDEX_URL` (`https://source.muzic.stream` for MuzicStream Hub), otherwise the backend's own address.

- **`PUT /v1/source-index/{id}`** `{"url": "https://….trycloudflare.com"}` → `{"url": "<fixed address>"}`. `id` is chosen by the player, 6–32 letters and digits, different per device and source. Only quick-tunnel addresses are accepted. A player repeats it every 5 minutes while the source runs; a report older than 15 minutes counts as offline.
- **`DELETE /v1/source-index/{id}`**: the source went offline.
- **`<fixed address><path>`** (any method) → `307` to `<tunnel address><path>` with the same query, or `503 {"error": "the source is offline"}`. A 307 keeps method and body; preflights are answered by the index itself. Browsers and HTTP libraries drop the `Authorization` header when a redirect leads to another host, so players look up the tunnel address first for sources with a password: they load `muzic.json` at the fixed address (no password needed) and use the address the redirect led to.
