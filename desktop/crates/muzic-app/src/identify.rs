//! Which song is in a local audio file: Chromaprint fingerprint → AcoustID (asked by the
//! backend, which holds the key) → the sources' metadata. Without a hit, the file name is searched.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use base64::Engine;
use muzic_core::listfile::ImportItem;
use muzic_core::{Link, Muzic, Song};
use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};

use crate::t;

const RATE: u32 = 11025;

/// The song in `path` and, if AcoustID did not name it, why.
pub async fn song(core: &Muzic, path: &Path) -> (Song, Option<String>) {
    let p = path.to_path_buf();
    let print = tokio::task::spawn_blocking(move || fingerprint(&p)).await.unwrap_or_else(|e| Err(e.to_string()));
    let (found, note) = match &print {
        _ if core.backend().url().is_empty() => (None, Some(t!("Song recognition needs a backend (see Settings)").to_string())),
        Err(e) => (None, Some(e.clone())),
        Ok((fp, dur)) => match core.backend().identify(fp, *dur).await {
            Ok(Some((title, artist))) => (Some(ImportItem { title, artist, ..Default::default() }), None),
            Ok(None) => (None, Some(t!("Not recognized by AcoustID").to_string())),
            Err(e) => (None, Some(e.to_string())),
        },
    };
    let dur = print.ok().map(|p| p.1);
    let mut item = found.unwrap_or_else(|| from_name(&path.file_stem().unwrap_or_default().to_string_lossy()));
    item.dur = dur;
    let song = match core.match_items(std::slice::from_ref(&item)).await.pop().flatten() {
        // Lyrics must fit this file, not the source's version
        Some(s) => Song { dur: dur.or(s.dur), ..s },
        None => Song {
            key: format!("file:{}", path.display()),
            link: String::new(),
            title: item.title,
            artists: Some(item.artist).filter(|a| !a.is_empty()).map(|name| Link { name, r#ref: None }).into_iter().collect(),
            album: None,
            dur,
            thumb: None,
            explicit: false,
            isrc: None,
            yt_id: None,
            alts: Vec::new(),
        },
    };
    (song, note)
}

/// Compressed fingerprint of the first two minutes, and the length in seconds.
fn fingerprint(path: &Path) -> Result<(String, f64), String> {
    static N: AtomicU32 = AtomicU32::new(0);
    let raw = std::env::temp_dir().join(format!("muzic-fp-{}-{}.raw", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    // shortcut: decodes the whole file to learn its length (~80 MB per hour), ask mpv for the duration if long mixes matter
    let read = || -> Result<(Vec<u8>, u64), String> {
        muzic_player::decode_pcm(&path.to_string_lossy(), &raw, RATE).map_err(|e| e.to_string())?;
        let file = std::fs::File::open(&raw).map_err(|e| e.to_string())?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        let mut head = Vec::new();
        file.take(u64::from(RATE) * 2 * 120).read_to_end(&mut head).map_err(|e| e.to_string())?;
        Ok((head, len))
    };
    let res = read();
    let _ = std::fs::remove_file(&raw);
    let (head, len) = res?;
    let samples: Vec<i16> = head.as_chunks::<2>().0.iter().map(|&b| i16::from_le_bytes(b)).collect();
    Ok((compressed(&samples)?, len as f64 / f64::from(RATE * 2)))
}

/// AcoustID's text form of the fingerprint of mono samples at `RATE`.
fn compressed(samples: &[i16]) -> Result<String, String> {
    let config = Configuration::preset_test2();
    let mut printer = Fingerprinter::new(&config);
    printer.start(RATE, 1).map_err(|e| e.to_string())?;
    printer.consume(samples);
    printer.finish();
    if printer.fingerprint().is_empty() {
        return Err("too short to recognize".into());
    }
    let bytes = FingerprintCompressor::from(&config).compress(printer.fingerprint());
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// "01 - Artist - Title" → artist and title; anything else is the title.
fn from_name(stem: &str) -> ImportItem {
    let digits = stem.len() - stem.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &stem[digits..];
    let numbered = (1..=3).contains(&digits) && (rest.starts_with(". ") || rest.starts_with(" - "));
    let name = if numbered { rest.trim_start_matches(['.', ' ', '-']) } else { stem }.replace('_', " ");
    let (artist, title) = name.split_once(" - ").unwrap_or(("", &name));
    ImportItem { title: title.trim().to_string(), artist: artist.trim().to_string(), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        let f = |s| {
            let i = from_name(s);
            (i.artist, i.title)
        };
        assert_eq!(f("01 - Daft Punk - One More Time"), ("Daft Punk".into(), "One More Time".into()));
        assert_eq!(f("07. Intro"), (String::new(), "Intro".into()));
        assert_eq!(f("99 Luftballons"), (String::new(), "99 Luftballons".into()));
    }

    #[test]
    fn fingerprints_audio() {
        let tone: Vec<i16> = (0..RATE * 10).map(|i| ((i as f32 * (300.0 + i as f32 / 500.0) * 0.00057).sin() * 20000.0) as i16).collect();
        // First byte is the algorithm id 1, as AcoustID expects it
        assert!(compressed(&tone).unwrap().starts_with("AQ"));
        assert!(compressed(&[]).is_err());
    }

    /// Needs libmpv: `cargo test -p muzic-app -- --ignored` with desktop/vendor filled.
    #[test]
    #[ignore]
    fn decodes_a_file_with_mpv() {
        // 10 s of a rising tone as a WAV file
        let data: Vec<u8> = (0..44_100u32 * 10).flat_map(|i| (((i as f32 * (300.0 + i as f32 / 2000.0) * 0.000_142).sin() * 20000.0) as i16).to_le_bytes()).collect();
        let n = data.len() as u32;
        let mut wav = Vec::new();
        for part in [&b"RIFF"[..], &(36 + n).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 1, 0], &44_100u32.to_le_bytes(), &88_200u32.to_le_bytes(), &[2, 0, 16, 0], b"data", &n.to_le_bytes(), &data] {
            wav.extend_from_slice(part);
        }
        let file = std::env::temp_dir().join("muzic-decode-test.wav");
        std::fs::write(&file, wav).unwrap();
        let (print, secs) = fingerprint(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        assert!(print.starts_with("AQ"));
        // mpv pads the last block with a little silence; AcoustID tolerates seconds
        assert!((10.0..10.5).contains(&secs), "{secs}");
    }
}
