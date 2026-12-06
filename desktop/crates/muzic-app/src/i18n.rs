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
    MAP.get_or_init(|| DE.iter().copied().collect())
        .get(en)
        .copied()
        .unwrap_or(en)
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
    ("About Muzic", "Über Muzic"),
    (
        "Search songs, albums, artists",
        "Songs, Alben, Künstler suchen",
    ),
    // About
    (
        "UI framework by Zed Industries",
        "UI-Framework von Zed Industries",
    ),
    ("UI components by Longbridge", "UI-Bausteine von Longbridge"),
    ("Icons", "Symbole"),
    (
        "Playback, loaded dynamically and replaceable",
        "Wiedergabe, dynamisch geladen und austauschbar",
    ),
    (
        "Quick Tunnel for “Host sources”",
        "Quick Tunnel für „Quellen hosten“",
    ),
    (
        "Runtime for the YouTube Music PO token server, separate process",
        "Laufzeit für den PO-Token-Server von YouTube Music, eigener Prozess",
    ),
    (
        "Audio URLs for YouTube Music, separate process",
        "Audio-Adressen für YouTube Music, eigener Prozess",
    ),
    (
        "PO tokens for yt-dlp, separate process",
        "PO-Token für yt-dlp, eigener Prozess",
    ),
    ("Storage", "Speicher"),
    (
        "Networking and built-in server",
        "Netzwerk und eingebauter Server",
    ),
    ("Cover colors", "Cover-Farben"),
    ("Reading music tags", "Musik-Tags lesen"),
    ("Media keys and Now Playing", "Medientasten und Now-Playing"),
    ("Tray icon", "Tray-Symbol"),
    (
        "Version {} · MIT license · github.com/eierman324/Muzic",
        "Version {} · MIT-Lizenz · github.com/eierman324/Muzic",
    ),
    ("Language", "Sprache"),
    (
        "Open source software used",
        "Verwendete Open-Source-Software",
    ),
    // Pages
    ("For you", "Für dich"),
    ("Loading …", "Lädt …"),
    ("That didn't work", "Das hat nicht geklappt"),
    ("Welcome to Muzic", "Willkommen bei Muzic"),
    (
        "Muzic doesn't come with music of its own. Add a source or host your own music.",
        "Muzic bringt keine eigene Musik mit. Füge eine Quelle hinzu oder hoste deine eigene Musik.",
    ),
    ("Add sources", "Quellen hinzufügen"),
    ("Host your own music", "Eigene Musik hosten"),
    ("Nothing found", "Nichts gefunden"),
    (
        "No active source had anything for this.",
        "Keine aktive Quelle hatte etwas dazu.",
    ),
    ("Show all ({} more)", "Alle anzeigen ({} weitere)"),
    ("Remove from Saved", "Aus Gespeichert entfernen"),
    ("Save", "Speichern"),
    ("Play next", "Als Nächstes spielen"),
    ("{} songs", "{} Songs"),
    ("{} hr {} min", "{} Std. {} Min."),
    ("{} min", "{} Min."),
    ("Album", "Album"),
    ("Artist", "Künstler"),
    ("Playlist", "Playlist"),
    ("Play", "Abspielen"),
    ("Shuffle play", "Zufällig abspielen"),
    (
        "Nothing saved yet. Tap the heart on a song.",
        "Noch nichts gespeichert. Tippe bei einem Song auf das Herz.",
    ),
    ("Nothing played yet.", "Noch nichts gehört."),
    ("Library", "Bibliothek"),
    ("Empty", "Leer"),
    // Sources
    ("reachable · {} ms", "erreichbar · {} ms"),
    ("checking …", "wird geprüft …"),
    ("Check again", "Erneut prüfen"),
    ("Remove", "Entfernen"),
    ("Add", "Hinzufügen"),
    (
        "Muzic doesn't come with music. Each source is hosted by its operator, who is responsible for its content. The order decides which source is preferred – drag or use the arrows to change it.",
        "Muzic bringt keine Musik mit. Jede Quelle wird von ihrem Betreiber gehostet, der für die Inhalte verantwortlich ist. Die Reihenfolge bestimmt, welche Quelle bevorzugt wird – zum Ändern ziehen oder die Pfeile nutzen.",
    ),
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
    (
        "Classical music, folk songs and historical recordings from Wikimedia Commons",
        "Klassik, Volkslieder und historische Aufnahmen von Wikimedia Commons",
    ),
    (
        "Studio recordings of classical music by the non-profit organization Musopen",
        "Studio-Aufnahmen klassischer Musik der gemeinnützigen Organisation Musopen",
    ),
    (
        "Current music by independent artists via the open Audius API",
        "Aktuelle Musik unabhängiger Künstler über die offene Audius-API",
    ),
    ("How is the source chosen?", "Wie wird die Quelle gewählt?"),
    ("No sources yet", "Noch keine Quellen"),
    (
        "Add a source above or pick one of the suggestions.",
        "Füge oben eine Quelle hinzu oder wähle eine der Vorschläge.",
    ),
    ("Suggestions", "Vorschläge"),
    (
        "Source address, e.g. music.example.org",
        "Adresse der Quelle, z. B. music.example.org",
    ),
    ("Password (if needed)", "Passwort (falls nötig)"),
    (
        "Run any source from the repo on this device with one click, without Docker or a terminal. With a tunnel and a password it is reachable from anywhere. You are responsible for the content you share.",
        "Jede Quelle aus dem Repo mit einem Klick auf diesem Gerät betreiben, ohne Docker oder Terminal. Mit Tunnel und Passwort ist sie auch von unterwegs erreichbar. Du bist für die Inhalte verantwortlich, die du teilst.",
    ),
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
    (
        "After this the queue is empty.",
        "Danach ist die Warteschlange leer.",
    ),
    // Notifications
    ("Saving failed: {}", "Speichern fehlgeschlagen: {}"),
    ("No player available", "Kein Player verfügbar"),
    ("Playback failed: {}", "Wiedergabe fehlgeschlagen: {}"),
    (
        "{}: {} – trying next source",
        "{}: {} – versuche nächste Quelle",
    ),
    ("Added “{}”", "„{}“ hinzugefügt"),
    ("Copied", "Kopiert"),
    // Host sources
    (
        "Password (recommended for the tunnel)",
        "Passwort (empfohlen für den Tunnel)",
    ),
    ("No folder chosen yet", "Noch kein Ordner gewählt"),
    ("{} stopped. {}", "{} wurde beendet. {}"),
    ("Choose folder", "Ordner wählen"),
    (
        "Note: without a password, anyone with the address can stream over your connection.",
        "Hinweis: Ohne Passwort kann jeder mit der Adresse über deinen Anschluss streamen.",
    ),
    ("Not available: {}", "Nicht verfügbar: {}"),
    ("Starting …", "Startet …"),
    ("Running · {}", "Läuft · {}"),
    ("Stopped", "Gestoppt"),
    ("Choose folder …", "Ordner wählen …"),
    (
        "Publicly reachable (Cloudflare tunnel, no port forwarding)",
        "Öffentlich erreichbar (Cloudflare-Tunnel, ohne Portfreigabe)",
    ),
    ("Copy", "Kopieren"),
    (
        "Add this address as a source in the web app or another Muzic app, with the password above. It changes every time the tunnel starts.",
        "Diese Adresse in der Web-App oder einer anderen Muzic-App als Quelle hinzufügen, mit dem Passwort von oben. Sie ändert sich bei jedem Start des Tunnels.",
    ),
    (
        "Warning: without a password, anyone who knows the address can use this source.",
        "Achtung: Ohne Passwort kann jeder, der die Adresse kennt, diese Quelle nutzen.",
    ),
];

#[cfg(test)]
mod tests {
    use super::DE;

    #[test]
    fn translations_are_consistent() {
        let mut seen = std::collections::HashSet::new();
        for (en, de) in DE {
            assert!(seen.insert(en), "duplicate key {en:?}");
            assert_eq!(
                en.matches("{}").count(),
                de.matches("{}").count(),
                "placeholders differ in {en:?}"
            );
        }
    }
}
