// Language (German/English) for the website.
// All source strings in code and HTML are English; German lives only in DE below,
// keyed by the English text. Without a stored choice the browser language decides.

const KEY = "ms:lang"; // JSON-encoded like every other ms:* value (see store in app.js)

const stored = (() => {
  try {
    return JSON.parse(localStorage.getItem(KEY));
  } catch {
    return null;
  }
})();
const browserLang = (globalThis.navigator?.languages?.[0] || globalThis.navigator?.language || "").toLowerCase();

/** "de" or "en" */
export const lang = stored === "de" || stored === "en" ? stored : browserLang.startsWith("de") ? "de" : "en";

/** Translates an English source string; replaces {name} placeholders from vars. */
export function t(en, vars) {
  const s = (lang === "de" && DE[en]) || en;
  return vars ? s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)) : s;
}

export function setLang(l) {
  try {
    localStorage.setItem(KEY, JSON.stringify(l));
  } catch {}
  location.reload();
}

/**
 * Translates static HTML: text nodes and title/placeholder/aria-label attributes whose
 * trimmed value is a key of DE. Also sets <html lang> and wires the
 * footer language menu ([data-lang-menu]).
 */
export function translateDom(root = document) {
  document.documentElement.lang = lang;
  if (lang === "de") {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    for (let n; (n = walk.nextNode()); ) {
      const k = n.nodeValue.trim();
      if (DE[k]) n.nodeValue = n.nodeValue.replace(k, () => DE[k]);
    }
    for (const a of ["title", "placeholder", "aria-label"])
      root.querySelectorAll(`[${a}]`).forEach((el) => {
        const v = DE[el.getAttribute(a).trim()];
        if (v) el.setAttribute(a, v);
      });
  }
  root.querySelectorAll("[data-lang-menu]").forEach(langMenu);
}

// Footer dropdown: button shows the current language, the panel lists both
function langMenu(menu) {
  const btn = menu.querySelector(".langbtn");
  const pop = menu.querySelector(".langpop");
  btn.textContent = lang === "de" ? "Deutsch" : "English";
  btn.setAttribute("aria-label", t("Language"));
  const open = (on) => {
    pop.hidden = !on;
    btn.setAttribute("aria-expanded", on);
  };
  btn.addEventListener("click", () => open(pop.hidden));
  pop.querySelectorAll("[data-lang]").forEach((b) => {
    b.setAttribute("aria-checked", b.dataset.lang === lang);
    b.addEventListener("click", () => (b.dataset.lang === lang ? open(false) : setLang(b.dataset.lang)));
  });
  document.addEventListener("click", (e) => !menu.contains(e.target) && open(false));
  document.addEventListener("keydown", (e) => e.key === "Escape" && open(false));
}

const DE = {
  // Desktop app download
  "Desktop app": "Desktop-App",
  "MuzicStream for your desktop": "MuzicStream für deinen Computer",
  "The desktop app plays from the same sources as this website, natively and with little memory. It can also run sources on your own computer. Your library, playlists and settings stay on your device.":
    "Die Desktop-App spielt aus denselben Quellen wie diese Website, nativ und mit wenig Arbeitsspeicher. Sie kann auch Quellen auf deinem eigenen Computer betreiben. Deine Mediathek, Playlists und Einstellungen bleiben auf deinem Gerät.",
  "Beta: the installers are not signed yet, so Windows and macOS may warn before the first start. On macOS and Linux, playback uses mpv from your system (macOS: <code>brew install mpv</code>, Linux: package <code>libmpv2</code>).":
    "Beta: Die Installer sind noch nicht signiert, daher können Windows und macOS vor dem ersten Start warnen. Unter macOS und Linux nutzt die Wiedergabe mpv aus deinem System (macOS: <code>brew install mpv</code>, Linux: Paket <code>libmpv2</code>).",
  "Version {v}": "Version {v}",
  "Release notes": "Versionshinweise",
  "No desktop release yet": "Noch keine Desktop-Version veröffentlicht",
  "Downloads on GitHub": "Downloads auf GitHub",
  // Language switch
  Language: "Sprache",

  // Header, navigation, footer (also on the legal pages)
  "Search (/ or Ctrl+K)": "Suchen (/ oder Strg+K)",
  Home: "Startseite",
  Library: "Bibliothek",
  Sources: "Quellen",
  Menu: "Menü",
  "No source": "Keine Quelle",
  Music: "Musik",
  "Favorite songs": "Lieblingssongs",
  Artists: "Künstler",
  History: "Verlauf",
  Discover: "Entdecken",
  "Create your own source": "Eigene Quelle erstellen",
  "Source code": "Quellcode",
  About: "Über uns",
  "Legal notice": "Impressum",
  Privacy: "Datenschutz",
  "Legal notice – MuzicStream": "Impressum – MuzicStream",
  "Privacy policy – MuzicStream": "Datenschutz – MuzicStream",
  "Copyright – MuzicStream": "Urheberrecht – MuzicStream",

  // Queue, player, full-screen player, search dialog
  Queue: "Warteschlange",
  Clear: "Leeren",
  Close: "Schließen",
  "Close (Esc)": "Schließen (Esc)",
  "Full-screen player": "Vollbild-Player",
  "Nothing playing": "Nichts läuft",
  "Pick a song": "Such dir einen Song aus",
  Like: "Merken",
  Shuffle: "Zufällig",
  Previous: "Zurück",
  Back: "Zurück",
  Next: "Weiter",
  "Play (Space)": "Abspielen (Leertaste)",
  Repeat: "Wiederholen",
  "Choose source": "Quelle wählen",
  Mute: "Stumm",
  Playback: "Wiedergabe",
  "Now playing": "Läuft gerade",
  "Up next": "Als Nächstes",
  Earlier: "Zuvor",
  Search: "Suche",
  "Search for…": "Suchen nach…",

  // Library
  "Removed from library": "Aus der Bibliothek entfernt",
  "Added to library": "Zur Bibliothek hinzugefügt",
  "show more": "mehr anzeigen",
  "Not available in any active source": "In keiner aktiven Quelle verfügbar",
  "Available in:": "Verfügbar in:",
  Remove: "Entfernen",
  "Add to queue": "Zur Warteschlange",
  "That didn't work": "Das hat nicht geklappt",
  "Try again": "Nochmal versuchen",
  "{n} sources did not respond": "{n} Quellen haben nicht geantwortet",
  Today: "Heute",
  Yesterday: "Gestern",
  "Nothing played yet": "Noch nichts gehört",
  "Search for a song above or start a playlist.": "Such oben nach einem Song oder starte eine Playlist.",
  "Suggested sources": "Vorgeschlagene Quellen",
  "MuzicStream runs these sources itself. Like any other source, you can remove them at any time.":
    "Diese Quellen betreibt MuzicStream selbst. Du kannst sie wie jede andere Quelle jederzeit wieder entfernen.",
  Add: "Hinzufügen",
  "“{name}” added": "„{name}“ hinzugefügt",
  "Welcome to MuzicStream": "Willkommen bei MuzicStream",
  "Songs come from <b>sources</b>. To get started, you can add one of the suggested sources with one click. Or you add your own sources or sources from other people; those are run by someone else, who is responsible for their content.":
    "Die Songs kommen aus <b>Quellen</b>. Zum Start kannst du mit einem Klick eine der vorgeschlagenen Quellen hinzufügen. Oder du fügst eigene Quellen oder Quellen von anderen hinzu; die betreibt dann jemand anderes, der für ihre Inhalte verantwortlich ist.",
  "Add another source": "Andere Quelle hinzufügen",
  "Recently played": "Zuletzt gehört",
  Featured: "Empfohlen",
  "Listen now": "Jetzt anhören",
  "Your sources have no home page": "Deine Quellen haben keine Startseite",
  "Use the search above to find songs.": "Nutze die Suche oben, um Songs zu finden.",
  "Keep listening": "Weiterhören",
  Trending: "Angesagt",
  "Your favorite songs": "Deine Lieblingssongs",
  "No favorites yet": "Noch keine Favoriten",
  "Click the heart on a song.": "Klick bei einem Song auf das Herz.",
  "View all saved songs": "Alle gespeicherten Songs anzeigen",
  "Search: {q}": "Suche: {q}",
  "No results": "Keine Treffer",
  "Your active sources have nothing for this.": "In deinen aktiven Quellen gibt es dazu nichts.",
  Artist: "Künstler",
  "Source: {name}": "Quelle: {name}",
  "Play top songs": "Top-Songs abspielen",
  Play: "Abspielen",
  Saved: "Gespeichert",
  Save: "Speichern",
  "Albums ({n})": "Alben ({n})",
  "Artists ({n})": "Künstler ({n})",
  "Play all": "Alle abspielen",
  "No favorite songs yet": "Noch keine Lieblingssongs",
  "Click the heart on a song and it lands here. It is only saved in this browser.":
    "Klick bei einem Song auf das Herz, dann landet er hier. Gespeichert wird nur in diesem Browser.",
  "No saved albums yet": "Noch keine Alben gespeichert",
  "No saved artists yet": "Noch keine Künstler gespeichert",
  "Album pages have a “Save” button.": "Auf Albumseiten gibt es den Button „Speichern“.",
  "Artist pages have a “Save” button.": "Auf Künstlerseiten gibt es den Button „Speichern“.",
  "Clear history": "Verlauf löschen",
  "Favorites, saved pages and history as a file, e.g. for another browser or the desktop app.":
    "Favoriten, gespeicherte Seiten und Verlauf als Datei, zum Beispiel für einen anderen Browser oder die Desktop-App.",
  Export: "Exportieren",
  Import: "Importieren",
  "Imported: {f} favorites, {s} saved pages, {h} plays": "Importiert: {f} Favoriten, {s} gespeicherte Seiten, {h} Wiedergaben",
  "({n} playlists skipped: the web player has no playlists yet)": "({n} Playlists übersprungen: Der Web-Player hat noch keine Playlists)",
  "This is not a MuzicStream library file": "Das ist keine MuzicStream-Bibliotheksdatei",
  "Really clear history?": "Verlauf wirklich löschen?",

  // Sources page
  disabled: "deaktiviert",
  "checking …": "prüfe …",
  "Home page": "Startseite",
  Albums: "Alben",
  Matching: "Abgleich",
  "Drag to reorder": "Ziehen zum Sortieren",
  "Password protected": "Mit Passwort",
  Contact: "Kontakt",
  "Move up": "Nach oben",
  "Move down": "Nach unten",
  "Change password": "Passwort ändern",
  Disable: "Deaktivieren",
  Enable: "Aktivieren",
  "No sources yet": "Noch keine Quellen",
  "Paste the address of a MuzicStream source above.": "Füge oben die Adresse einer MuzicStream-Quelle ein.",
  "Add the addresses of sources here – your own or other people's. Each source is hosted by its operator, who is responsible for its content. Sources must be reachable over <b>HTTPS</b>.":
    "Füge hier die Adressen von Quellen hinzu – eigene oder von anderen. Jede Quelle wird von ihrem Betreiber gehostet, der für ihre Inhalte verantwortlich ist. Quellen müssen über <b>HTTPS</b> erreichbar sein.",
  "https://source.example.org": "https://quelle.example.org",
  Password: "Passwort",
  "Your sources": "Deine Quellen",
  "top = preferred, drag to reorder": "oben = bevorzugt, per Ziehen sortieren",
  "Which source to play from?": "Welche Quelle beim Abspielen?",
  "Takes the top source that has the song.": "Nimmt die oberste Quelle, die den Song hat.",
  "Asks all sources at once and takes the one that delivers audio first.": "Fragt alle Quellen gleichzeitig und nimmt die, die zuerst Audio liefert.",
  "Takes the source with the highest audio quality. On a tie, the ranking decides.":
    "Nimmt die Quelle mit der höchsten Audioqualität. Bei Gleichstand zählt die Rangfolge.",
  "While a song is playing, you can switch to another source manually via the source tag in the player.":
    "Während ein Song läuft, kannst du im Player über das Quellen-Kennzeichen manuell zu einer anderen Quelle wechseln.",
  "Checking source …": "Prüfe Quelle …",
  "Mode: {name}": "Modus: {name}",
  "Remove source “{name}”?": "Quelle „{name}“ entfernen?",
  "Password for “{name}”": "Passwort für „{name}“",
  "{n} source": "{n} Quelle",
  "{n} sources": "{n} Quellen",

  // Search dialog
  "No source active": "Keine Quelle aktiv",
  'Add a source first, below with one click or under <a href="#/sources" data-sclose>Sources</a>.':
    'Füge zuerst eine Quelle hinzu, unten mit einem Klick oder unter <a href="#/sources" data-sclose>Quellen</a>.',
  "Search for songs, artists, albums and playlists.": "Suche nach Songs, Künstlern, Alben und Playlists.",
  All: "Alle",
  "Nothing for “{term}” in your active sources.": "Zu „{term}“ gibt es in deinen aktiven Quellen nichts.",
  "Show all results for “{term}”": "Alle Ergebnisse für „{term}“ anzeigen",
  "Search failed": "Suche fehlgeschlagen",
  "This song is not available in any active source": "Dieser Song ist in keiner aktiven Quelle verfügbar",

  // Player
  "“{title}”: {why}": "„{title}“: {why}",
  "could not be loaded": "konnte nicht geladen werden",
  "Recorded in real time: this can take as long as the song": "Wird in Echtzeit aufgenommen: Das kann so lange dauern wie der Song",
  "Several songs in a row failed – check your sources": "Mehrere Songs hintereinander fehlgeschlagen – prüfe deine Quellen",
  "Pick a song first": "Wähle zuerst einen Song aus",
  "“{title}” plays next": "„{title}“ wird als Nächstes gespielt",
  "Source for this song": "Quelle für diesen Song",
  "(error)": "(Fehler)",
  "Search all sources …": "In allen Quellen suchen …",
  "Searching …": "Suche …",
  "Nothing left in the queue after this song.": "Nach diesem Song ist nichts mehr in der Warteschlange.",
  Empty: "Leer",
  "Play a song and the queue fills up automatically with similar music.":
    "Spiel einen Song ab, dann füllt sich die Warteschlange automatisch mit ähnlicher Musik.",
  "Repeat: off": "Wiederholen: aus",
  "Repeat all": "Alle wiederholen",
  "Repeat one song": "Einen Song wiederholen",
  "Shuffle on": "Zufallswiedergabe an",
  "Shuffle off": "Zufallswiedergabe aus",
  "{from} stopped, switching to {to}": "{from} hat abgebrochen, wechsle zu {to}",
  "{src} now plays in another player": "{src} spielt jetzt in einem anderen Player",
  "no source could play it": "keine Quelle konnte ihn abspielen",

  // sources.js
  Ranking: "Rangfolge",
  "Fastest source": "Schnellste Quelle",
  "Best quality": "Beste Qualität",
  Source: "Quelle",
  "Please enter an address": "Bitte eine Adresse eingeben",
  "Only HTTPS sources are allowed (the browser blocks http://)": "Nur HTTPS-Quellen sind erlaubt (http:// wird vom Browser blockiert)",
  ".onion sources are not supported": ".onion-Quellen werden nicht unterstützt",
  "timed out": "Zeitüberschreitung",
  unreachable: "nicht erreichbar",
  "No MuzicStream source answers at this address (or CORS is missing)": "Unter dieser Adresse antwortet keine MuzicStream-Quelle (oder CORS fehlt)",
  "Source uses version {v}, version 1 is supported": "Quelle nutzt Version {v}, unterstützt wird 1",
  "This is not a MuzicStream source (muzic.json is missing or invalid)": "Das ist keine MuzicStream-Quelle (muzic.json fehlt oder ist ungültig)",
  "The source does not offer search": "Die Quelle bietet keine Suche an",
  "This source has already been added": "Diese Quelle ist schon hinzugefügt",
  "This source needs a password": "Diese Quelle braucht ein Passwort",
  "Wrong password": "Passwort falsch",
  "This source is no longer added": "Diese Quelle ist nicht mehr hinzugefügt",
  "The source “{name}” is disabled": "Die Quelle „{name}“ ist deaktiviert",
  "“{name}” does not offer albums": "„{name}“ bietet keine Alben an",
  "“{name}” does not offer artist pages": "„{name}“ bietet keine Künstlerseiten an",
  "“{name}” does not offer playlists": "„{name}“ bietet keine Playlists an",
  "{n} tracks": "{n} Titel",
  "does not return an HTTPS audio URL": "liefert keine HTTPS-Audio-URL",
  "No source could deliver the song": "Keine Quelle konnte den Song liefern",

  // Section titles sent by the bundled sources (translated in sources.js)
  "Trending now": "Gerade angesagt",
  "Discover something new": "Entdecke etwas Neues",
  "Popular songs": "Beliebte Songs",
  "Random from the archive": "Zufällig aus dem Archiv",
  "From the Musopen archive": "Aus dem Musopen-Archiv",
  "Recently added": "Zuletzt hinzugefügt",
  "Your albums": "Deine Alben",
  "Top result": "Top-Ergebnis",
  Results: "Ergebnisse",

  // suggested-sources.json
  "Classical music, folk songs and historical recordings from Wikimedia Commons":
    "Klassik, Volkslieder und historische Aufnahmen von Wikimedia Commons",
  "Studio recordings of classical music by the non-profit organization Musopen":
    "Studio-Aufnahmen klassischer Musik der gemeinnützigen Organisation Musopen",
  "Current music by independent artists via the open Audius API": "Aktuelle Musik unabhängiger Künstler über die offene Audius-API",
  "public domain / CC0": "gemeinfrei / CC0",
  "not public domain, rights remain with the artists": "nicht gemeinfrei, Rechte bei den Künstlern",

  // Backend (backend.js, Sources page)
  "The source is chosen when the song is played": "Die Quelle wird beim Abspielen gewählt",
  "Spotify pages need a backend (Sources page)": "Spotify-Seiten brauchen ein Backend (Seite „Quellen“)",
  "Spotify does not know this page": "Spotify kennt diese Seite nicht",
  "search and song data from Spotify": "Suche und Songdaten von Spotify",
  "empty = off": "leer = aus",
  "With a backend, search, albums, artists and playlists come from Spotify, and your sources only play the songs. Sources without Spotify songs (e.g. Wikimedia Commons) are still searched. Default: {url}":
    "Mit Backend kommen Suche, Alben, Künstler und Playlists von Spotify, deine Quellen spielen die Songs nur ab. Quellen ohne Spotify-Songs (z. B. Wikimedia Commons) werden weiter durchsucht. Standard: {url}",
  online: "online",
  "No MuzicStream backend answers at this address. Search uses your sources.": "Unter dieser Adresse antwortet kein MuzicStream-Backend. Die Suche nutzt deine Quellen.",
  "Off: search uses your sources.": "Aus: Die Suche nutzt deine Quellen.",
  "Only HTTPS addresses are allowed": "Nur HTTPS-Adressen sind erlaubt",
  "Checking …": "Prüfe …",
  // Playlists
  "Add to playlist": "Zur Playlist hinzufügen",
  "New playlist …": "Neue Playlist …",
  "Name of the new playlist": "Name der neuen Playlist",
  "Added {n} songs to “{name}”": "{n} Songs zu „{name}“ hinzugefügt",
  "Already in “{name}”": "Schon in „{name}“",
  "Remove from playlist": "Aus der Playlist entfernen",
  "New playlist": "Neue Playlist",
  "Spotify playlist link or copied songs": "Spotify-Playlist-Link oder kopierte Songs",
  "Import from Spotify": "Aus Spotify importieren",
  "{n} songs": "{n} Songs",
  "No playlists yet": "Noch keine Playlists",
  "Create one, or add songs with the list button next to a song.": "Leg eine an oder füge Songs mit dem Listen-Knopf neben einem Song hinzu.",
  "Favorites, playlists, saved pages and history as a file, e.g. for another browser or the desktop app.": "Favoriten, Playlists, gespeicherte Seiten und Verlauf als Datei, z. B. für einen anderen Browser oder die Desktop-App.",
  "Playlist not found": "Playlist nicht gefunden",
  "To your playlists": "Zu deinen Playlists",
  "Own order": "Eigene Reihenfolge",
  Title: "Titel",
  Length: "Länge",
  Original: "Original",
  Rename: "Umbenennen",
  Delete: "Löschen",
  "Search in playlist": "In der Playlist suchen",
  Sort: "Sortierung",
  "This playlist is empty": "Diese Playlist ist leer",
  "Add songs with the list button next to a song.": "Füge Songs mit dem Listen-Knopf neben einem Song hinzu.",
  "No Spotify link found": "Kein Spotify-Link gefunden",
  "Importing from Spotify needs a backend (Sources page)": "Der Import aus Spotify braucht ein Backend (Seite Quellen)",
  "Importing …": "Wird importiert …",
  "Spotify knows no songs for this link": "Spotify kennt zu diesem Link keine Songs",
  "Imported “{name}” with {n} songs": "„{name}“ mit {n} Songs importiert",
  "Spotify only shows the first songs of a playlist. For all songs: in the Spotify app select all songs (Ctrl+A), copy them (Ctrl+C) and paste them here.": "Spotify zeigt nur die ersten Songs einer Playlist. Für alle Songs: in der Spotify-App alle Songs markieren (Strg+A), kopieren (Strg+C) und hier einfügen.",
  "Spotify import": "Spotify-Import",
  "Spotify knows none of these songs": "Spotify kennt keinen dieser Songs",
  "{n} songs couldn't be read.": "{n} Songs ließen sich nicht lesen.",
  "Import failed: {e}": "Import fehlgeschlagen: {e}",
  "New name": "Neuer Name",
  "Delete the playlist “{name}”?": "Playlist „{name}“ löschen?",
  "Imported: {f} favorites, {p} playlists ({n} songs), {s} saved pages, {h} plays": "Importiert: {f} Favoriten, {p} Playlists ({n} Songs), {s} gespeicherte Seiten, {h} Wiedergaben",
  // Account and sync
  Account: "Konto",
  "favorites, playlists and history on all your devices": "Favoriten, Playlists und Verlauf auf allen deinen Geräten",
  "Syncing …": "Wird synchronisiert …",
  "Sync failed: {e}": "Sync fehlgeschlagen: {e}",
  "Synced at {t}": "Synchronisiert um {t}",
  "Signed in as <b>{email}</b>. Your library is synced with this backend.": "Angemeldet als <b>{email}</b>. Deine Bibliothek wird mit diesem Backend synchronisiert.",
  "Sync now": "Jetzt synchronisieren",
  "Log out": "Abmelden",
  "Delete account": "Konto löschen",
  "Accounts need a backend (above).": "Konten brauchen ein Backend (oben).",
  "This backend has no accounts.": "Dieses Backend bietet keine Konten an.",
  "Code from the mail": "Code aus der Mail",
  "Log in": "Anmelden",
  "Other address": "Andere Adresse",
  "We sent a code to {email}.": "Wir haben einen Code an {email} geschickt.",
  "Email address": "E-Mail-Adresse",
  "Send code": "Code schicken",
  "No password: you get a code by mail. Without an account, everything stays in this browser only.": "Kein Passwort: Du bekommst einen Code per Mail. Ohne Konto bleibt alles nur in diesem Browser.",
  "Logging in …": "Wird angemeldet …",
  "Logged in. Your library is synced.": "Angemeldet. Deine Bibliothek wird synchronisiert.",
  "Wrong or expired code": "Falscher oder abgelaufener Code",
  "Too many tries, please wait a bit": "Zu viele Versuche, bitte kurz warten",
  "That didn't work: {e}": "Das hat nicht geklappt: {e}",
  "Logged out. Your library stays in this browser.": "Abgemeldet. Deine Bibliothek bleibt in diesem Browser.",
  "Delete your account and all data stored with it at the backend? Your library stays in this browser.": "Dein Konto und alle dazu im Backend gespeicherten Daten löschen? Deine Bibliothek bleibt in diesem Browser.",
  "We sent a code to {email}. Enter it to delete the account:": "Wir haben einen Code an {email} geschickt. Gib ihn ein, um das Konto zu löschen:",
  "Account deleted": "Konto gelöscht",
  Settings: "Einstellungen",
  "Accounts need a backend (below).": "Konten brauchen ein Backend (unten).",
  "Log in once the backend is reachable.": "Anmelden geht, sobald das Backend erreichbar ist.",
  "The web player is always up to date; there is nothing to install.": "Der Web-Player ist immer aktuell, es gibt nichts zu installieren.",
  // Import, lyrics, effects (0.1.5)
  "Album pages have a “Save” button.": "Albumseiten haben einen „Speichern“-Button.",
  "Artist pages have a “Save” button.": "Künstlerseiten haben einen „Speichern“-Button.",
  "Copy address": "Adresse kopieren",
  "Create one with + or import a playlist from another service.": "Erstelle eine mit + oder importiere eine Playlist von einem anderen Dienst.",
  "Crossfade": "Überblenden",
  "Custom": "Eigene",
  "Delete preset": "Voreinstellung löschen",
  "Distortion": "Verzerrung",
  "Echo": "Echo",
  "Equalizer & effects": "Equalizer & Effekte",
  "Folder": "Ordner",
  "From file (M3U, CSV)": "Aus Datei (M3U, CSV)",
  "Going public …": "Wird öffentlich …",
  "Import playlist": "Playlist importieren",
  "Import playlist …": "Playlist importieren …",
  "Importing needs a backend (Settings)": "Importieren braucht ein Backend (Einstellungen)",
  "Link to a playlist, album or song from Spotify, YouTube Music, Apple Music, Deezer or SoundCloud, or songs copied in the Spotify app (Ctrl+A, Ctrl+C). MuzicStream only takes title, artist and length and finds the songs in your sources.": "Link zu einer Playlist, einem Album oder Song von Spotify, YouTube Music, Apple Music, Deezer oder SoundCloud, oder in der Spotify-App kopierte Songs (Strg+A, Strg+C). MuzicStream übernimmt nur Titel, Künstler und Länge und sucht die Songs in deinen Quellen.",
  "Loading lyrics …": "Songtext wird geladen …",
  "Lyrics need a backend (Settings)": "Songtexte brauchen ein Backend (Einstellungen)",
  "Make public": "Öffentlich machen",
  "Mono": "Mono",
  "Name (optional)": "Name (optional)",
  "Name of the preset": "Name der Voreinstellung",
  "Needed to add the source elsewhere. Empty = anyone with the address can listen.": "Wird gebraucht, um die Quelle woanders hinzuzufügen. Leer = jeder mit der Adresse kann hören.",
  "New playlist or import": "Neue Playlist oder importieren",
  "No lyrics available": "Kein Songtext verfügbar",
  "Normalize volume": "Lautstärke angleichen",
  "Off": "Aus",
  "On, only in this app": "An, nur in dieser App",
  "Password": "Passwort",
  "Password (empty = none)": "Passwort (leer = keins)",
  "Pitch": "Tonhöhe",
  "Public": "Öffentlich",
  "Public (internet)": "Öffentlich (Internet)",
  "QR code for the phone": "QR-Code fürs Handy",
  "Reset": "Zurücksetzen",
  "Reverb": "Hall",
  "Run any source from the repo on this device with one click, without Docker or a terminal. Switched on, it plays in this app; made public, it is reachable from anywhere. You are responsible for the content you share.": "Starte jede Quelle aus dem Repo mit einem Klick auf diesem Gerät, ohne Docker oder Terminal. Eingeschaltet spielt sie in dieser App, öffentlich gemacht ist sie von überall erreichbar. Für geteilte Inhalte bist du selbst verantwortlich.",
  "Save as preset": "Als Voreinstellung speichern",
  "Scan with the phone camera: the web player opens and adds the source, with the password.": "Mit der Handykamera scannen: Der Web-Player öffnet sich und fügt die Quelle mit Passwort hinzu.",
  "Speed": "Tempo",
  "The source will be reachable from the internet. With a password only people who know it can listen. Leave it empty for no password.": "Die Quelle wird aus dem Internet erreichbar. Mit Passwort können nur Leute hören, die es kennen. Leer lassen für kein Passwort.",
  "Without a password, anyone who knows the address can use this source.": "Ohne Passwort kann jeder, der die Adresse kennt, diese Quelle nutzen.",
  "Wrong lyrics? Show other ones": "Falscher Songtext? Andere zeigen",
  "Lyrics": "Songtext",
  "Lyrics: {name}": "Songtext: {name}",
  "Discography": "Diskografie",
  "Fans also like": "Fans gefällt auch",
  "No songs found in it": "Keine Songs darin gefunden",
  "None of the songs were found on Spotify": "Keiner der Songs wurde bei Spotify gefunden",
  "Nothing found behind this link": "Hinter diesem Link wurde nichts gefunden",
  "No link found": "Kein Link gefunden",
  "Add the source {url}?": "Die Quelle {url} hinzufügen?",
  "Create": "Erstellen",
  "Effects need sources that allow CORS. Saved in this browser only.": "Effekte brauchen Quellen, die CORS erlauben. Nur in diesem Browser gespeichert.",
  "Link or copied songs": "Link oder kopierte Songs",
  Volume: "Lautstärke",
  "Up to 1000 %": "Bis 1000 %",
  Download: "Herunterladen",
  "Download …": "Herunterladen …",
  "Preparing download …": "Download wird vorbereitet …",
  "Download failed: {why}": "Download fehlgeschlagen: {why}",
  "Saved as the source delivers it, without re-encoding.": "Wird so gespeichert, wie die Quelle es liefert, ohne neu zu kodieren.",
  "Apply current equalizer and effects (WAV)": "Aktuellen Equalizer und Effekte anwenden (WAV)",
  "Preset": "Voreinstellung",
  "Flat": "Neutral",
  "Bass boost": "Bass-Boost",
  "Treble boost": "Höhen-Boost",
  "Vocal": "Gesang",
  "Speech": "Sprache",
  "Rock": "Rock",
  "Pop": "Pop",
  "Electronic": "Elektronisch",
  "Classical": "Klassik",
  "Jazz": "Jazz",
  "Hip-hop": "Hip-Hop",
  "Loudness": "Loudness",
};
