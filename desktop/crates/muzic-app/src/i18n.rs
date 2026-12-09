//! UI language. Texts are written in English in the code; `tr` looks up the
//! German translation at render time, so switching takes effect immediately.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use muzic_core::Store;

const KEY_LANG: &str = "lang";
static GERMAN: AtomicBool = AtomicBool::new(false);

/// Saved language, otherwise the system language.
pub fn init(store: &Store) {
    let de = match store.get::<String>(KEY_LANG) {
        Some(l) => l == "de",
        None => sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("de")),
    };
    GERMAN.store(de, Ordering::Relaxed);
}

pub fn is_german() -> bool {
    GERMAN.load(Ordering::Relaxed)
}

pub fn set_german(store: &Store, de: bool) {
    GERMAN.store(de, Ordering::Relaxed);
    let _ = store.set(KEY_LANG, if de { "de" } else { "en" });
}

/// The text in the current language (falls back to English).
pub fn tr(en: &str) -> &str {
    if !is_german() {
        return en;
    }
    static MAP: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    MAP.get_or_init(|| DE.iter().copied().collect()).get(en).copied().unwrap_or(en)
}

/// `tr` with `{}` placeholders filled in order: `t!("{} songs", n)`.
#[macro_export]
macro_rules! t {
    ($s:literal) => {
        $crate::i18n::tr($s)
    };
    ($s:literal, $($a:expr),+ $(,)?) => {{
        let mut s = $crate::i18n::tr($s).to_string();
        $( s = s.replacen("{}", &$a.to_string(), 1); )+
        s
    }};
}

const DE: &[(&str, &str)] = &[
    // Updates
    ("Updates", "Updates"),
    ("Check for updates when MuzicStream starts", "Beim Start nach Updates suchen"),
    ("Check now", "Jetzt prüfen"),
    ("Version {} is available.", "Version {} ist verfügbar."),
    ("Download", "Herunterladen"),
    ("MuzicStream {} is available – see Settings", "MuzicStream {} ist verfügbar – siehe Einstellungen"),
    ("Update available", "Update verfügbar"),
    ("MuzicStream {} is available. Install it now? MuzicStream restarts afterwards.", "MuzicStream {} ist verfügbar. Jetzt installieren? MuzicStream startet danach neu."),
    ("Update", "Aktualisieren"),
    ("Later", "Später"),
    ("Updating… {}%", "Wird aktualisiert … {} %"),
    ("What's new", "Neuerungen"),
    ("Update failed: {}", "Update fehlgeschlagen: {}"),
    ("MuzicStream is up to date", "MuzicStream ist aktuell"),
    ("Update check failed: {}", "Update-Prüfung fehlgeschlagen: {}"),
    // Navigation and title bar
    ("Close (Esc)", "Schließen (Esc)"),
    ("Back (Alt+←)", "Zurück (Alt+←)"),
    ("Forward (Alt+→)", "Vor (Alt+→)"),
    ("Home", "Start"),
    ("Search (Ctrl+K)", "Suchen (Strg+K)"),
    ("Sources", "Quellen"),
    ("Host sources", "Quellen hosten"),
    ("Saved", "Gespeichert"),
    ("Recently played", "Zuletzt gehört"),
    ("About MuzicStream", "Über MuzicStream"),
    ("Search songs, albums, artists", "Songs, Alben, Künstler suchen"),
    // About
    ("UI framework by Zed Industries", "UI-Framework von Zed Industries"),
    ("UI components by Longbridge", "UI-Bausteine von Longbridge"),
    ("Icons", "Symbole"),
    ("Playback, loaded dynamically and replaceable (Linux, macOS: from the system)", "Wiedergabe, dynamisch geladen und austauschbar (Linux, macOS: vom System)"),
    ("Quick Tunnel for “Host sources”", "Quick Tunnel für „Quellen hosten“"),
    ("All license texts", "Alle Lizenztexte"),
    ("Storage", "Speicher"),
    ("Networking", "Netzwerk"),
    ("Cover colors", "Cover-Farben"),
    ("QR code for sharing a hosted source", "QR-Code zum Teilen einer gehosteten Quelle"),
    ("Media keys and Now Playing", "Medientasten und Now-Playing"),
    ("Tray icon", "Tray-Symbol"),
    ("Version {} · MIT license · github.com/eierman324/MuzicStream", "Version {} · MIT-Lizenz · github.com/eierman324/MuzicStream"),
    ("Language", "Sprache"),
    ("Open source software used", "Verwendete Open-Source-Software"),
    // Pages
    ("For you", "Für dich"),
    ("Loading …", "Lädt …"),
    ("That didn't work", "Das hat nicht geklappt"),
    ("Welcome to MuzicStream", "Willkommen bei MuzicStream"),
    ("MuzicStream doesn't come with music of its own. Add a source or host your own music.", "MuzicStream bringt keine eigene Musik mit. Füge eine Quelle hinzu oder hoste deine eigene Musik."),
    ("Add sources", "Quellen hinzufügen"),
    ("Host your own music", "Eigene Musik hosten"),
    ("Nothing found", "Nichts gefunden"),
    ("No active source had anything for this.", "Keine aktive Quelle hatte etwas dazu."),
    ("Show all ({} more)", "Alle anzeigen ({} weitere)"),
    ("Remove from Saved", "Aus Gespeichert entfernen"),
    ("Save", "Speichern"),
    ("Settings", "Einstellungen"),
    ("Rename", "Umbenennen"),
    ("Clear history", "Verlauf leeren"),
    ("Accounts need a backend (below).", "Konten brauchen ein Backend (unten)."),
    ("Log in once the backend is reachable.", "Anmelden geht, sobald das Backend erreichbar ist."),
    ("Email address", "E-Mail-Adresse"),
    ("Code from the mail", "Code aus der Mail"),
    ("Albums & artists", "Alben & Künstler"),
    ("Album, artist and playlist pages have a “Save” button.", "Album-, Künstler- und Playlist-Seiten haben einen „Speichern“-Knopf."),
    ("Wrong or expired code", "Falscher oder abgelaufener Code"),
    ("Too many tries, please wait a bit", "Zu viele Versuche, bitte kurz warten"),
    ("This is not an email address", "Das ist keine E-Mail-Adresse"),
    ("That didn't work: {}", "Das hat nicht geklappt: {}"),
    ("Account deleted", "Konto gelöscht"),
    ("Logged in. Your library is synced.", "Angemeldet. Deine Bibliothek wird synchronisiert."),
    ("Logged out. Your library stays on this device.", "Abgemeldet. Deine Bibliothek bleibt auf diesem Gerät."),
    ("Syncing …", "Wird synchronisiert …"),
    ("Synced just now", "Gerade synchronisiert"),
    ("Synced {} min ago", "Vor {} Min. synchronisiert"),
    ("Sync failed: {}", "Sync fehlgeschlagen: {}"),
    ("Account", "Konto"),
    ("Signed in as {}. Your library is synced with this backend.", "Angemeldet als {}. Deine Bibliothek wird mit diesem Backend synchronisiert."),
    ("We sent a code to {}. Enter it to delete the account and all data stored with it at the backend.", "Wir haben einen Code an {} geschickt. Gib ihn ein, um das Konto und alle dazu im Backend gespeicherten Daten zu löschen."),
    ("Delete account", "Konto löschen"),
    ("Cancel", "Abbrechen"),
    ("Sync now", "Jetzt synchronisieren"),
    ("Log out", "Abmelden"),
    ("Accounts need a backend (above).", "Konten brauchen ein Backend (oben)."),
    ("This backend has no accounts.", "Dieses Backend bietet keine Konten an."),
    ("We sent a code to {}.", "Wir haben einen Code an {} geschickt."),
    ("Log in", "Anmelden"),
    ("Other address", "Andere Adresse"),
    ("Favorites, saved pages, playlists and history on all your devices. No password: you get a code by mail.", "Favoriten, gespeicherte Seiten, Playlists und Verlauf auf allen deinen Geräten. Kein Passwort: Du bekommst einen Code per Mail."),
    ("Send code", "Code schicken"),
    ("Backend", "Backend"),
    ("{} now plays in another player", "{} spielt jetzt in einem anderen Player"),
    ("Backend address (empty = off)", "Backend-Adresse (leer = aus)"),
    ("Finds songs and their data on Spotify; the sources then only play them. Without a backend, everything comes from the sources.", "Findet Songs und ihre Daten über Spotify; die Quellen spielen sie dann nur ab. Ohne Backend kommt alles aus den Quellen."),
    ("Off – search and song data come from the sources", "Aus – Suche und Songdaten kommen aus den Quellen"),
    ("Checking …", "Wird geprüft …"),
    ("online", "online"),
    ("Not reachable", "Nicht erreichbar"),
    ("Play next", "Als Nächstes spielen"),
    ("{} songs", "{} Songs"),
    ("{} hr {} min", "{} Std. {} Min."),
    ("{} min", "{} Min."),
    ("Album", "Album"),
    ("Artist", "Künstler"),
    ("Playlist", "Playlist"),
    ("Play", "Abspielen"),
    ("Shuffle play", "Zufällig abspielen"),
    ("Nothing saved yet. Tap the heart on a song.", "Noch nichts gespeichert. Tippe bei einem Song auf das Herz."),
    ("Nothing played yet.", "Noch nichts gehört."),
    ("Library", "Bibliothek"),
    ("Empty", "Leer"),
    // Sources
    ("reachable · {} ms", "erreichbar · {} ms"),
    ("checking …", "wird geprüft …"),
    ("Check again", "Erneut prüfen"),
    ("Remove", "Entfernen"),
    ("Add", "Hinzufügen"),
    ("MuzicStream doesn't come with music. Each source is hosted by its operator, who is responsible for its content. The order decides which source is preferred – drag or use the arrows to change it.", "MuzicStream bringt keine Musik mit. Jede Quelle wird von ihrem Betreiber gehostet, der für die Inhalte verantwortlich ist. Die Reihenfolge bestimmt, welche Quelle bevorzugt wird – zum Ändern ziehen oder die Pfeile nutzen."),
    ("Add source", "Quelle hinzufügen"),
    // From muzic-core: mode labels and section titles
    ("Ranking", "Rangfolge"),
    ("Fastest source", "Schnellste Quelle"),
    ("Best quality", "Beste Qualität"),
    ("Artists", "Künstler"),
    ("Albums", "Alben"),
    // Section titles sent by the bundled sources
    ("Trending now", "Gerade angesagt"),
    ("Discover something new", "Entdecke etwas Neues"),
    ("Popular songs", "Beliebte Songs"),
    ("Random from the archive", "Zufällig aus dem Archiv"),
    ("From the Musopen archive", "Aus dem Musopen-Archiv"),
    ("Recently added", "Zuletzt hinzugefügt"),
    ("Your albums", "Deine Alben"),
    ("Top result", "Top-Ergebnis"),
    ("Results", "Ergebnisse"),
    // Suggested sources (web/suggested-sources.json)
    ("Classical music, folk songs and historical recordings from Wikimedia Commons", "Klassik, Volkslieder und historische Aufnahmen von Wikimedia Commons"),
    ("Studio recordings of classical music by the non-profit organization Musopen", "Studio-Aufnahmen klassischer Musik der gemeinnützigen Organisation Musopen"),
    ("Current music by independent artists via the open Audius API", "Aktuelle Musik unabhängiger Künstler über die offene Audius-API"),
    ("How is the source chosen?", "Wie wird die Quelle gewählt?"),
    ("No sources yet", "Noch keine Quellen"),
    ("Add a source above or pick one of the suggestions.", "Füge oben eine Quelle hinzu oder wähle eine der Vorschläge."),
    ("Suggestions", "Vorschläge"),
    ("Source address, e.g. music.example.org", "Adresse der Quelle, z. B. music.example.org"),
    ("Password (if needed)", "Passwort (falls nötig)"),
    ("Run any source from the repo on this device with one click, without Docker or a terminal. With a tunnel and a password it is reachable from anywhere. You are responsible for the content you share.", "Jede Quelle aus dem Repo mit einem Klick auf diesem Gerät betreiben, ohne Docker oder Terminal. Mit Tunnel und Passwort ist sie auch von unterwegs erreichbar. Du bist für die Inhalte verantwortlich, die du teilst."),
    // Queue and player
    ("Up next", "Als Nächstes"),
    ("Queue", "Warteschlange"),
    ("Close", "Schließen"),
    ("Now playing", "Läuft gerade"),
    ("Repeat: off", "Wiederholen: aus"),
    ("Repeat: all", "Wiederholen: alle"),
    ("Repeat: this song", "Wiederholen: dieser Song"),
    ("Shuffle", "Zufallswiedergabe"),
    ("Previous (Ctrl+←)", "Zurück (Strg+←)"),
    ("Next (Ctrl+→)", "Weiter (Strg+→)"),
    ("Nothing selected", "Nichts ausgewählt"),
    ("Via {}", "Über {}"),
    ("After this the queue is empty.", "Danach ist die Warteschlange leer."),
    // Notifications
    ("Saving failed: {}", "Speichern fehlgeschlagen: {}"),
    ("Favorites, playlists and history as a file, e.g. to move them to another device or to the web player.", "Favoriten, Playlists und Verlauf als Datei, zum Beispiel für ein anderes Gerät oder den Web-Player."),
    ("Export", "Exportieren"),
    ("Library saved to {}", "Bibliothek gespeichert unter {}"),
    ("Imported: {} favorites, {} playlists, {} playlist songs, {} plays", "Importiert: {} Favoriten, {} Playlists, {} Playlist-Songs, {} Wiedergaben"),
    ("Import failed: {}", "Import fehlgeschlagen: {}"),
    ("No player available", "Kein Player verfügbar"),
    ("Playback failed: {}", "Wiedergabe fehlgeschlagen: {}"),
    ("{}: {} – trying next source", "{}: {} – versuche nächste Quelle"),
    ("Set up …", "Einrichten …"),
    ("Recorded in real time: this can take as long as the song", "Wird in Echtzeit aufgenommen: Das kann so lange dauern wie der Song"),
    ("Several songs in a row failed – check your sources", "Mehrere Songs hintereinander fehlgeschlagen – prüfe deine Quellen"),
    ("Added “{}”", "„{}“ hinzugefügt"),
    ("Copied", "Kopiert"),
    // Host sources
    ("Password (recommended for the tunnel)", "Passwort (empfohlen für den Tunnel)"),
    ("No folder chosen yet", "Noch kein Ordner gewählt"),
    ("{} stopped. {}", "{} wurde beendet. {}"),
    ("Choose folder", "Ordner wählen"),
    ("Note: without a password, anyone with the address can stream over your connection.", "Hinweis: Ohne Passwort kann jeder mit der Adresse über deinen Anschluss streamen."),
    ("Could not load the sources, check the internet connection and restart the app. ({})", "Die Quellen konnten nicht geladen werden. Prüfe die Internetverbindung und starte die App neu. ({})"),
    ("Starting …", "Startet …"),
    ("Running · {}", "Läuft · {}"),
    ("Stopped", "Gestoppt"),
    ("Choose folder …", "Ordner wählen …"),
    ("Publicly reachable (Cloudflare tunnel, no port forwarding)", "Öffentlich erreichbar (Cloudflare-Tunnel, ohne Portfreigabe)"),
    ("Copy", "Kopieren"),
    ("Add this address as a source in the web app or another MuzicStream app, with the password above. It changes every time the tunnel starts.", "Diese Adresse in der Web-App oder einer anderen MuzicStream-App als Quelle hinzufügen, mit dem Passwort von oben. Sie ändert sich bei jedem Start des Tunnels."),
    ("Warning: without a password, anyone who knows the address can use this source.", "Achtung: Ohne Passwort kann jeder, der die Adresse kennt, diese Quelle nutzen."),
    // Playlists
    ("Playlists", "Playlists"),
    ("New playlist", "Neue Playlist"),
    ("New playlist …", "Neue Playlist …"),
    ("Name of the new playlist", "Name der neuen Playlist"),
    ("Create", "Erstellen"),
    ("Import from Spotify", "Von Spotify importieren"),
    ("Link or copied songs", "Link oder kopierte Songs"),
    ("Volume", "Lautstärke"),
    ("Up to 1000 %", "Bis 1000 %"),
    ("Apply current equalizer and effects (FLAC)", "Aktuellen Equalizer und Effekte anwenden (FLAC)"),
    ("Download failed: {}", "Download fehlgeschlagen: {}"),
    ("Download …", "Herunterladen …"),
    ("Preparing download …", "Download wird vorbereitet …"),
    ("Saved as the source delivers it, without re-encoding.", "Wird so gespeichert, wie die Quelle es liefert, ohne neu zu kodieren."),
    ("Saved to {}", "Gespeichert unter {}"),
    ("Import", "Importieren"),
    ("Paste a playlist link (up to 100 songs) or, for long playlists, all songs copied in the Spotify app (Ctrl+A, Ctrl+C). The name comes from “New playlist”. MuzicStream only takes title, artist and length and finds the songs in your sources. Not affiliated with Spotify.", "Füge einen Playlist-Link ein (bis zu 100 Songs) oder, bei langen Playlists, alle in der Spotify-App kopierten Songs (Strg+A, Strg+C). Der Name kommt aus „Neue Playlist“. MuzicStream übernimmt nur Titel, Künstler und Länge und sucht die Songs in deinen Quellen. Nicht mit Spotify verbunden."),
    ("No playlists yet", "Noch keine Playlists"),
    ("Create one above or import a playlist from Spotify.", "Erstelle oben eine oder importiere eine Playlist von Spotify."),
    ("This playlist no longer exists.", "Diese Playlist gibt es nicht mehr."),
    ("Open on Spotify", "Auf Spotify öffnen"),
    ("Delete playlist", "Playlist löschen"),
    ("Add songs with the + next to a song.", "Füge Songs mit dem + neben einem Song hinzu."),
    ("Add to playlist", "Zur Playlist hinzufügen"),
    ("Remove from this playlist", "Aus dieser Playlist entfernen"),
    ("Already in “{}”", "Schon in „{}“"),
    ("Added to “{}”", "Zu „{}“ hinzugefügt"),
    ("Imported “{}” with {} songs", "„{}“ mit {} Songs importiert"),
    ("Spotify only shows the first {} songs of a playlist. For all songs: in the Spotify app select all songs (Ctrl+A), copy them (Ctrl+C) and paste them here.", "Spotify zeigt nur die ersten {} Songs einer Playlist. Für alle Songs: In der Spotify-App alle Songs markieren (Strg+A), kopieren (Strg+C) und hier einfügen."),
    ("This is not a Spotify playlist link", "Das ist kein Link zu einer Spotify-Playlist"),
    ("Spotify is not reachable", "Spotify ist nicht erreichbar"),
    ("Playlist not found. Is it public?", "Playlist nicht gefunden. Ist sie öffentlich?"),
    ("Spotify is limiting requests. Try again in a minute.", "Spotify bremst gerade Anfragen. Versuch es in einer Minute noch mal."),
    ("Couldn't read the playlist (Spotify changed the page?)", "Playlist konnte nicht gelesen werden (hat Spotify die Seite geändert?)"),
    ("The playlist is empty or couldn't be read", "Die Playlist ist leer oder konnte nicht gelesen werden"),
    ("Search in playlist", "In der Playlist suchen"),
    ("Spotify import", "Spotify-Import"),
    ("{} songs couldn't be read.", "{} Songs konnten nicht gelesen werden."),
    ("Couldn't read the songs from Spotify", "Die Songs konnten nicht von Spotify gelesen werden"),
    ("Custom order", "Eigene Reihenfolge"),
    ("Title", "Titel"),
    ("Length", "Länge"),
    ("Finding the songs in your sources …", "Suche die Songs in deinen Quellen …"),
    ("No song in this playlist matches the search.", "Kein Song in dieser Playlist passt zur Suche."),
    // Import, lyrics, effects, host sources (0.1.5)
    ("No saved albums yet. Album pages have a “Save” button.", "Noch keine Alben gespeichert. Albumseiten haben einen „Speichern“-Button."),
    ("No saved artists yet. Artist pages have a “Save” button.", "Noch keine Künstler gespeichert. Künstlerseiten haben einen „Speichern“-Button."),
    ("Songs", "Songs"),
    ("Copy address", "Adresse kopieren"),
    ("Create one with + or import a playlist from another service.", "Erstelle eine mit + oder importiere eine Playlist von einem anderen Dienst."),
    ("Crossfade", "Überblenden"),
    ("Custom", "Eigene"),
    ("Delete preset", "Voreinstellung löschen"),
    ("Distortion", "Verzerrung"),
    ("Echo", "Echo"),
    ("Equalizer & effects", "Equalizer & Effekte"),
    ("Folder", "Ordner"),
    ("From file (M3U, CSV)", "Aus Datei (M3U, CSV)"),
    ("Going public …", "Wird öffentlich …"),
    ("Import playlist", "Playlist importieren"),
    ("Import playlist …", "Playlist importieren …"),
    ("Importing needs a backend (Settings)", "Importieren braucht ein Backend (Einstellungen)"),
    ("Link to a playlist, album or song from Spotify, YouTube Music, Apple Music, Deezer or SoundCloud, or songs copied in the Spotify app (Ctrl+A, Ctrl+C). MuzicStream only takes title, artist and length and finds the songs in your sources.", "Link zu einer Playlist, einem Album oder Song von Spotify, YouTube Music, Apple Music, Deezer oder SoundCloud, oder in der Spotify-App kopierte Songs (Strg+A, Strg+C). MuzicStream übernimmt nur Titel, Künstler und Länge und sucht die Songs in deinen Quellen."),
    ("Loading lyrics …", "Songtext wird geladen …"),
    ("Lyrics need a backend (Settings)", "Songtexte brauchen ein Backend (Einstellungen)"),
    ("Make public", "Öffentlich machen"),
    ("Mono", "Mono"),
    ("Name (optional)", "Name (optional)"),
    ("Name of the preset", "Name der Voreinstellung"),
    ("Needed to add the source elsewhere. Empty = anyone with the address can listen.", "Wird gebraucht, um die Quelle woanders hinzuzufügen. Leer = jeder mit der Adresse kann hören."),
    ("New playlist or import", "Neue Playlist oder importieren"),
    ("No lyrics available", "Kein Songtext verfügbar"),
    ("Normalize volume", "Lautstärke angleichen"),
    ("Off", "Aus"),
    ("On, only in this app", "An, nur in dieser App"),
    ("Password", "Passwort"),
    ("Password (empty = none)", "Passwort (leer = keins)"),
    ("Pitch", "Tonhöhe"),
    ("Public", "Öffentlich"),
    ("Public (internet)", "Öffentlich (Internet)"),
    ("QR code for the phone", "QR-Code fürs Handy"),
    ("Reset", "Zurücksetzen"),
    ("Reverb", "Hall"),
    ("Run any source from the repo on this device with one click, without Docker or a terminal. Switched on, it plays in this app; made public, it is reachable from anywhere. You are responsible for the content you share.", "Starte jede Quelle aus dem Repo mit einem Klick auf diesem Gerät, ohne Docker oder Terminal. Eingeschaltet spielt sie in dieser App, öffentlich gemacht ist sie von überall erreichbar. Für geteilte Inhalte bist du selbst verantwortlich."),
    ("Save as preset", "Als Voreinstellung speichern"),
    ("Scan with the phone camera: the web player opens and adds the source, with the password.", "Mit der Handykamera scannen: Der Web-Player öffnet sich und fügt die Quelle mit Passwort hinzu."),
    ("Speed", "Tempo"),
    ("The source will be reachable from the internet. With a password only people who know it can listen. Leave it empty for no password.", "Die Quelle wird aus dem Internet erreichbar. Mit Passwort können nur Leute hören, die es kennen. Leer lassen für kein Passwort."),
    ("Without a password, anyone who knows the address can use this source.", "Ohne Passwort kann jeder, der die Adresse kennt, diese Quelle nutzen."),
    ("This address changes every time the tunnel starts. Sign in to get one that stays.", "Diese Adresse ändert sich bei jedem Start des Tunnels. Melde dich an, um eine feste zu bekommen."),
    ("Wrong lyrics? Show other ones", "Falscher Songtext? Andere zeigen"),
    ("Lyrics", "Songtext"),
    ("Lyrics: {}", "Songtext: {}"),
    ("Discography", "Diskografie"),
    ("Fans also like", "Fans gefällt auch"),
    ("No songs found in it", "Keine Songs darin gefunden"),
    ("None of the songs were found on Spotify", "Keiner der Songs wurde bei Spotify gefunden"),
    ("Nothing found behind this link", "Hinter diesem Link wurde nichts gefunden"),
    ("No link found", "Kein Link gefunden"),
    ("Effects need sources that allow CORS. Saved in this browser only.", "Effekte brauchen Quellen, die CORS erlauben. Nur in diesem Browser gespeichert."),
    ("Preset", "Voreinstellung"),
    ("Flat", "Neutral"),
    ("Bass boost", "Bass-Boost"),
    ("Treble boost", "Höhen-Boost"),
    ("Vocal", "Gesang"),
    ("Speech", "Sprache"),
    ("Rock", "Rock"),
    ("Pop", "Pop"),
    ("Electronic", "Elektronisch"),
    ("Classical", "Klassik"),
    ("Jazz", "Jazz"),
    ("Hip-hop", "Hip-Hop"),
    ("Loudness", "Loudness"),
];

#[cfg(test)]
mod tests {
    use super::DE;

    #[test]
    fn translations_are_consistent() {
        let mut seen = std::collections::HashSet::new();
        for (en, de) in DE {
            assert!(seen.insert(en), "duplicate key {en:?}");
            assert_eq!(en.matches("{}").count(), de.matches("{}").count(), "placeholders differ in {en:?}");
        }
    }
}
