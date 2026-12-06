//! Matching “is this the same song?” – port of `web/match.js`
//! (docs/SOURCE-API.md, section 7).

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

static DROP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(feat|ft|with|official|video|audio|lyrics?|visuali[sz]er|hd|4k|remaster(ed)?)\b")
        .unwrap()
});
static KEEP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(live|remix|mix|edit|acoustic|instrumental|version|sped up|slowed|cover|karaoke)\b",
    )
    .unwrap()
});
static BRACKET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[(\[]([^)\]]*)[)\]]").unwrap());
static FEAT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s(feat\.?|ft\.?|featuring)\s.*$").unwrap());
static NON_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N} ]+").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

/// Normalizes titles and artist names for comparison.
pub fn norm(text: &str) -> String {
    let lower = text.to_lowercase();
    // NFKD and strip accents (U+0300–U+036F)
    let s: String = lower
        .nfkd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect();
    // Bracketed additions: keep versions, drop filler, otherwise keep the content
    let s = BRACKET.replace_all(&s, |caps: &regex::Captures| {
        let inner = &caps[1];
        if KEEP.is_match(inner) || !DROP.is_match(inner) {
            format!(" {inner} ")
        } else {
            " ".to_string()
        }
    });
    let s = FEAT.replace(&s, "");
    let s = s.replace('&', " and ");
    let s = NON_WORD.replace_all(&s, " ");
    SPACES.replace_all(&s, " ").trim().to_string()
}

/// What matching needs from a song.
pub trait Matchable {
    fn title(&self) -> &str;
    fn primary_artist(&self) -> &str;
    fn duration(&self) -> Option<f64>;
    fn isrc(&self) -> Option<&str>;
    fn yt_id(&self) -> Option<&str>;
}

/// Are `a` and `b` the same song?
pub fn same_track(a: &impl Matchable, b: &impl Matchable) -> bool {
    if let (Some(x), Some(y)) = (nonempty(a.isrc()), nonempty(b.isrc())) {
        return x.eq_ignore_ascii_case(y);
    }
    if let (Some(x), Some(y)) = (nonempty(a.yt_id()), nonempty(b.yt_id())) {
        return x == y;
    }
    if norm(a.title()) != norm(b.title()) {
        return false;
    }
    if norm(a.primary_artist()) != norm(b.primary_artist()) {
        return false;
    }
    match (
        a.duration().filter(|d| *d > 0.0),
        b.duration().filter(|d| *d > 0.0),
    ) {
        (Some(x), Some(y)) => (x - y).abs() <= 3.0,
        _ => true,
    }
}

/// Rough key for pre-sorting (title + primary artist).
pub fn bucket_key(t: &impl Matchable) -> String {
    format!("{}|{}", norm(t.title()), norm(t.primary_artist()))
}

fn nonempty(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct T {
        title: &'static str,
        artist: &'static str,
        dur: Option<f64>,
        isrc: Option<&'static str>,
        yt: Option<&'static str>,
    }
    impl Matchable for T {
        fn title(&self) -> &str {
            self.title
        }
        fn primary_artist(&self) -> &str {
            self.artist
        }
        fn duration(&self) -> Option<f64> {
            self.dur
        }
        fn isrc(&self) -> Option<&str> {
            self.isrc
        }
        fn yt_id(&self) -> Option<&str> {
            self.yt
        }
    }
    fn t(title: &'static str, artist: &'static str, dur: Option<f64>) -> T {
        T {
            title,
            artist,
            dur,
            isrc: None,
            yt: None,
        }
    }

    #[test]
    fn norm_basics() {
        assert_eq!(norm("Café del Mar"), "cafe del mar");
        assert_eq!(norm("Rock & Roll"), "rock and roll");
        assert_eq!(norm("  Hello,   World!! "), "hello world");
    }

    #[test]
    fn norm_brackets() {
        assert_eq!(norm("Song (Official Video)"), "song");
        assert_eq!(norm("Song [HD]"), "song");
        assert_eq!(norm("Song (feat. Someone)"), "song");
        assert_eq!(norm("Song (Remastered)"), "song");
        assert_eq!(norm("Song (Live)"), "song live");
        assert_eq!(norm("Song (Radio Edit)"), "song radio edit");
        assert_eq!(
            norm("Song (Official Remix Video)"),
            "song official remix video"
        );
        assert_eq!(norm("Song (Part 2)"), "song part 2");
    }

    #[test]
    fn norm_feat_outside_brackets() {
        assert_eq!(norm("Song feat. Other Artist"), "song");
        assert_eq!(norm("Song ft. Other"), "song");
        assert_eq!(norm("Song featuring Other"), "song");
    }

    #[test]
    fn same_by_isrc_and_ytid() {
        let a = T {
            isrc: Some("gbduw0000059"),
            ..t("A", "X", None)
        };
        let b = T {
            isrc: Some("GBDUW0000059"),
            ..t("B", "Y", None)
        };
        assert!(same_track(&a, &b));
        let c = T {
            isrc: Some("OTHER"),
            ..t("A", "X", None)
        };
        assert!(!same_track(&a, &c));
        let d = T {
            yt: Some("abc"),
            ..t("A", "X", None)
        };
        let e = T {
            yt: Some("abc"),
            ..t("Z", "Q", None)
        };
        assert!(same_track(&d, &e));
    }

    #[test]
    fn same_by_title_artist_duration() {
        assert!(same_track(
            &t("Around the World", "Daft Punk", Some(429.0)),
            &t(
                "Around The World (Official Audio)",
                "Daft Punk",
                Some(431.0)
            )
        ));
        assert!(!same_track(
            &t("Around the World", "Daft Punk", Some(429.0)),
            &t("Around the World", "Daft Punk", Some(440.0))
        ));
        assert!(same_track(
            &t("Song", "Artist", None),
            &t("Song", "Artist", Some(200.0))
        ));
        assert!(!same_track(
            &t("Song", "Artist", None),
            &t("Song (Remix)", "Artist", None)
        ));
        assert!(!same_track(
            &t("Song", "Artist", None),
            &t("Song", "Other", None)
        ));
    }
}
