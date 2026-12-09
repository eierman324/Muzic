// Spotify web-player token and search, taken from idonthavespotify
// (https://github.com/sjdonado/idonthavespotify, src/adapters/spotify.ts, src/utils/access-token.ts).
//
// MIT License, Copyright (c) 2024 Juan Rodriguez Donado. Full text: LICENSE in this folder.
//
// Changes: no logger, cache, service guard or HttpClient (plain fetch with the User-Agent of
// src/utils/http-backend-fetch.ts); the token lives in memory;
// search returns Spotify's raw answer instead of picking one best match; `pathfinder` runs any persisted query.
//
// This is not Spotify's official API: it uses the token of the open.spotify.com web player.
// Spotify can change or block it at any time.

const BASE_URL = "https://open.spotify.com";
const API_URL = "https://api-partner.spotify.com/pathfinder/v1";
const SEARCH_DESKTOP_HASH = "75bbf6bfcfdf85b8fc828417bfad92b7cd66bf7f556d85670f4da8292373ebec";
// Not from idonthavespotify: hashes of the persisted queries in the web-player JS bundle
// (`"getAlbum","query","<hash>"`); they change when Spotify changes the query.
export const GET_ALBUM_HASH = "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f";
export const ARTIST_OVERVIEW_HASH = "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7";
const PLAYER_JS_REGEX = /"(https:\/\/[^" ]+\/(?:mobile-)?web-player\.[0-9a-f]+\.js)"/;
const SECRETS_REGEX = /\{\s*secret\s*:\s*["']([^"']+)["']\s*,\s*version\s*:\s*(\d+)\s*\}/g;
const TIMEOUT = 10_000;
// From src/utils/http-backend-fetch.ts: Spotify answers the search with 403 without a browser User-Agent.
const CHROME_UA =
  "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

async function get(url: string, init: RequestInit = {}): Promise<Response> {
  const headers = { "User-Agent": CHROME_UA, ...(init.headers as Record<string, string>) };
  const res = await fetch(url, { ...init, headers, signal: AbortSignal.timeout(TIMEOUT) });
  if (!res.ok) throw new Error(`Spotify: HTTP ${res.status} for ${url.split("?")[0]}`);
  return res;
}

let token: { value: string; until: number } | undefined;
let pending: Promise<string> | undefined;

/** Token of the web player; renewed in the background when less than 3 hours are left. */
export async function accessToken(): Promise<string> {
  const now = Date.now() / 1000;
  if (token && token.until - now > 3 * 3600) return token.value;
  pending ??= fetchToken().finally(() => (pending = undefined));
  if (token && token.until > now) {
    pending.catch(() => {});
    return token.value;
  }
  return pending;
}

async function fetchToken(): Promise<string> {
  const { serverTime } = (await (await get(`${BASE_URL}/api/server-time`)).json()) as { serverTime: number };
  const html = await (await get(BASE_URL)).text();
  const js = html.match(PLAYER_JS_REGEX)?.[1];
  if (!js) throw new Error("Spotify: web player JS bundle not found");
  const source = await (await get(js)).text();

  let version = 0;
  let secret = "";
  for (const m of source.matchAll(SECRETS_REGEX)) {
    if (Number(m[2]) > version) {
      version = Number(m[2]);
      secret = m[1];
    }
  }
  if (!secret) throw new Error("Spotify: TOTP secret not found");

  const url = new URL(`${BASE_URL}/api/token`);
  url.searchParams.set("reason", "init");
  url.searchParams.set("productType", "web-player");
  url.searchParams.set("totp", await generateTotp(serverTime, secret));
  url.searchParams.set("totpVer", String(version));
  url.searchParams.set("ts", String(serverTime));
  const data = (await (
    await get(url.toString(), { headers: { Accept: "application/json", Referer: `${BASE_URL}/`, Origin: BASE_URL } })
  ).json()) as { accessToken?: string; accessTokenExpirationTimestampMs: number };
  if (!data.accessToken) throw new Error("Spotify: no access token");

  token = { value: data.accessToken, until: data.accessTokenExpirationTimestampMs / 1000 };
  return token.value;
}

/** TOTP via WebCrypto (Bun, Node and Workers). */
export async function generateTotp(serverTime: number, secret: string): Promise<string> {
  const transformed = Array.from(secret, (c, i) => c.charCodeAt(0) ^ ((i % 33) + 9));
  // Historical quirk, kept byte-identical: the key is the UTF-8 of the decimal numbers joined.
  const secretBytes = new TextEncoder().encode(transformed.join(""));
  const counter = new ArrayBuffer(8);
  new DataView(counter).setBigUint64(0, BigInt(Math.floor(serverTime / 30)));
  const key = await crypto.subtle.importKey("raw", secretBytes, { name: "HMAC", hash: "SHA-1" }, false, ["sign"]);
  const hmac = new Uint8Array(await crypto.subtle.sign("HMAC", key, counter));
  const o = hmac[hmac.length - 1] & 0xf;
  const code = ((hmac[o] & 0x7f) << 24) | ((hmac[o + 1] & 0xff) << 16) | ((hmac[o + 2] & 0xff) << 8) | (hmac[o + 3] & 0xff);
  return String(code % 10 ** 6).padStart(6, "0");
}

/** Raw `data` of a persisted query of the web player (pathfinder GraphQL). */
export async function pathfinder(operationName: string, hash: string, variables: object): Promise<any> {
  const url = new URL(`${API_URL}/query`);
  url.searchParams.set("operationName", operationName);
  url.searchParams.set("variables", JSON.stringify(variables));
  url.searchParams.set("extensions", JSON.stringify({ persistedQuery: { version: 1, sha256Hash: hash } }));
  const res = await get(url.toString(), {
    headers: { Authorization: `Bearer ${await accessToken()}`, "app-platform": "WebPlayer" },
  });
  return ((await res.json()) as { data?: unknown }).data;
}

/** Raw answer of the web player's `searchDesktop` query (`data.searchV2`). */
export async function searchDesktop(query: string, limit: number): Promise<any> {
  const data = await pathfinder("searchDesktop", SEARCH_DESKTOP_HASH, { searchTerm: query, offset: 0, limit, numberOfTopResults: 5 });
  const search = data?.searchV2 ?? data?.search;
  if (!search) throw new Error("Spotify: no search results in the answer");
  return search;
}
