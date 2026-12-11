//! Audio playback for MuzicStream via libmpv: audio only, no video,
//! small buffers, throttled events – so the app stays lightweight.

mod ffi;

use std::ffi::{c_char, c_int};
use std::ptr;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ffi::*;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Load(String),
    #[error("mpv: {0}")]
    Mpv(String),
}

/// What the player reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A new track is loading.
    Loading,
    /// Track loaded, playback can start.
    Loaded,
    /// Playback position in seconds (at most ~4× per second).
    Position(f64),
    /// Total duration in seconds.
    Duration(f64),
    Paused(bool),
    /// Waiting for data from the network.
    Buffering(bool),
    /// Track finished normally.
    Ended,
    /// Track could not be played (any further).
    Failed(String),
}

const ID_TIME_POS: u64 = 1;
const ID_DURATION: u64 = 2;
const ID_PAUSE: u64 = 3;
const ID_BUFFERING: u64 = 4;

/// Minimum interval between two `Position` events.
const POSITION_INTERVAL: Duration = Duration::from_millis(250);

struct Mpv {
    api: Api,
    handle: *mut std::ffi::c_void,
}

// SAFETY: the libmpv client API is thread-safe according to its documentation.
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

impl Mpv {
    fn check(&self, code: c_int) -> Result<(), Error> {
        if code < 0 { Err(Error::Mpv(self.api.error_text(code))) } else { Ok(()) }
    }

    fn option(&self, name: &str, value: &str) -> Result<(), Error> {
        let (n, v) = (cstr(name), cstr(value));
        // SAFETY: valid handle, null-terminated strings.
        self.check(unsafe { (self.api.set_option_string)(self.handle, n.as_ptr(), v.as_ptr()) })
    }

    fn property(&self, name: &str, value: &str) -> Result<(), Error> {
        let (n, v) = (cstr(name), cstr(value));
        // SAFETY: as above.
        self.check(unsafe { (self.api.set_property_string)(self.handle, n.as_ptr(), v.as_ptr()) })
    }

    fn command(&self, args: &[&str]) -> Result<(), Error> {
        let owned: Vec<_> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        // SAFETY: null-terminated array of valid C strings, lives until after the call.
        self.check(unsafe { (self.api.command)(self.handle, ptrs.as_mut_ptr()) })
    }

    fn observe(&self, id: u64, name: &str, format: c_int) -> Result<(), Error> {
        let n = cstr(name);
        // SAFETY: valid handle.
        self.check(unsafe { (self.api.observe_property)(self.handle, id, n.as_ptr(), format) })
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: the handle is only freed here, the event thread has finished by then.
        unsafe { (self.api.terminate_destroy)(self.handle) }
    }
}

/// `af` with the boost filter for volumes above 100 % appended (see [`Player::set_volume`]).
/// It starts at 1×; the volume is sent again once a song plays, as each song rebuilds the filters.
pub fn with_boost(af: &str, on: bool) -> String {
    const BOOST: &str = "@boost:lavfi=[volume=volume=1,asoftclip=type=hard]";
    match (on, af.is_empty()) {
        (false, _) => af.to_string(),
        (true, true) => BOOST.to_string(),
        (true, false) => format!("{af},{BOOST}"),
    }
}

/// Writes `url` to `path` as FLAC (lossless) with the audio filters `af` and tempo `speed`
/// applied, as fast as it can decode. Blocks until done; run it off the UI thread.
pub fn render(url: &str, path: &std::path::Path, af: &str, speed: f64) -> Result<(), Error> {
    encode(url, path, &[("of", "flac"), ("oac", "flac"), ("af", af), ("speed", &format!("{speed}"))])
}

/// Writes `url` to `path` as raw mono 16-bit little-endian samples at `rate` Hz. Blocks like [`render`].
pub fn decode_pcm(url: &str, path: &std::path::Path, rate: u32) -> Result<(), Error> {
    encode(url, path, &[("of", "s16le"), ("oac", "pcm_s16le"), ("audio-channels", "mono"), ("audio-samplerate", &rate.to_string())])
}

fn encode(url: &str, path: &std::path::Path, options: &[(&str, &str)]) -> Result<(), Error> {
    let api = Api::load().map_err(Error::Load)?;
    // SAFETY: mpv_create has no preconditions.
    let handle = unsafe { (api.create)() };
    if handle.is_null() {
        return Err(Error::Mpv("mpv_create failed".into()));
    }
    let mpv = Mpv { api, handle };
    let out = path.to_string_lossy();
    for &(k, v) in [
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("terminal", "no"),
        ("vid", "no"),
        ("audio-display", "no"),
        ("o", &*out),
    ]
    .iter()
    .chain(options)
    {
        mpv.option(k, v)?;
    }
    // SAFETY: valid handle, not initialized yet.
    mpv.check(unsafe { (mpv.api.initialize)(mpv.handle) })?;
    mpv.command(&["loadfile", url])?;
    loop {
        // SAFETY: valid handle; the event lives until the next wait_event.
        let ev = unsafe { &*(mpv.api.wait_event)(mpv.handle, -1.0) };
        match ev.event_id {
            EVENT_SHUTDOWN => return Err(Error::Mpv("stopped".into())),
            EVENT_END_FILE if !ev.data.is_null() => {
                // SAFETY: for END_FILE, data points to mpv_event_end_file.
                let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                return if end.reason == END_FILE_REASON_EOF { Ok(()) } else { Err(Error::Mpv(mpv.api.error_text(end.error))) };
            }
            _ => {}
        }
    }
}

/// The player. Commands may come from any thread.
pub struct Player {
    mpv: Arc<Mpv>,
    events: Option<JoinHandle<()>>,
}

impl Player {
    /// Loads libmpv and starts the player. `on_event` is called from a separate
    /// thread.
    pub fn new(on_event: impl Fn(Event) + Send + 'static) -> Result<Player, Error> {
        let api = Api::load().map_err(Error::Load)?;
        // SAFETY: mpv_create has no preconditions.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err(Error::Mpv("mpv_create failed".into()));
        }
        let mpv = Mpv { api, handle };

        // Audio only, no config files/scripts, small network buffers.
        for (k, v) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("terminal", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("osc", "no"),
            ("vid", "no"),
            ("video", "no"),
            ("audio-display", "no"),
            ("idle", "yes"),
            ("keep-open", "no"),
            ("gapless-audio", "weak"),
            ("cache", "yes"),
            ("demuxer-max-bytes", "16MiB"),
            ("demuxer-max-back-bytes", "4MiB"),
            ("volume-max", "100"),
            ("audio-client-name", "MuzicStream"),
        ] {
            mpv.option(k, v)?;
        }
        // SAFETY: valid handle, not initialized yet.
        mpv.check(unsafe { (mpv.api.initialize)(mpv.handle) })?;

        mpv.observe(ID_TIME_POS, "time-pos", FORMAT_DOUBLE)?;
        mpv.observe(ID_DURATION, "duration", FORMAT_DOUBLE)?;
        mpv.observe(ID_PAUSE, "pause", FORMAT_FLAG)?;
        mpv.observe(ID_BUFFERING, "paused-for-cache", FORMAT_FLAG)?;

        let mpv = Arc::new(mpv);
        let m = mpv.clone();
        let events = std::thread::Builder::new()
            .name("muzic-mpv-events".into())
            .spawn(move || event_loop(&m, on_event))
            .map_err(|e| Error::Mpv(e.to_string()))?;
        Ok(Player { mpv, events: Some(events) })
    }

    /// For the next `load`: a stream that arrives in real time (WAV) starts at once. Otherwise
    /// FFmpeg first analyses seconds of it and then requests it again, which restarts the song.
    pub fn set_live(&self, live: bool) -> Result<(), Error> {
        self.mpv.property("demuxer-lavf-o", if live { "max_ts_probe=0,max_probe_packets=1" } else { "" })
    }

    /// Plays a URL (or file), optionally from `start` seconds.
    pub fn load(&self, url: &str, start: f64, paused: bool) -> Result<(), Error> {
        self.mpv.property("pause", if paused { "yes" } else { "no" })?;
        if start > 0.5 {
            self.mpv.command(&["loadfile", url, "replace", "-1", &format!("start={start:.1}")])
        } else {
            self.mpv.command(&["loadfile", url, "replace"])
        }
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), Error> {
        self.mpv.property("pause", if paused { "yes" } else { "no" })
    }

    pub fn toggle_pause(&self) -> Result<(), Error> {
        self.mpv.command(&["cycle", "pause"])
    }

    pub fn stop(&self) -> Result<(), Error> {
        self.mpv.command(&["stop"])
    }

    /// Seeks to an absolute position in seconds.
    pub fn seek(&self, secs: f64) -> Result<(), Error> {
        self.mpv.command(&["seek", &format!("{:.2}", secs.max(0.0)), "absolute"])
    }

    /// Volume in percent, 0–1000. Up to 100 mpv's own volume; above it the boost filter
    /// (see [`with_boost`]) multiplies the samples linearly and clips them hard, like a
    /// browser does: 1000 % is ten times the amplitude. Without that filter the boost is ignored.
    pub fn set_volume(&self, volume: f64) -> Result<(), Error> {
        let v = volume.clamp(0.0, 1000.0);
        self.mpv.property("volume", &format!("{:.0}", v.min(100.0)))?;
        // Changes the running filter without rebuilding the chain; fails harmlessly when it is absent
        let _ = self.mpv.command(&["af-command", "boost", "volume", &format!("{:.3}", (v / 100.0).max(1.0)), "volume"]);
        Ok(())
    }

    /// Audio filters (mpv `af`, e.g. `lavfi=[equalizer=…]`); empty = none.
    pub fn set_af(&self, af: &str) -> Result<(), Error> {
        self.mpv.property("af", af)
    }

    /// Playback speed, pitch kept.
    pub fn set_speed(&self, speed: f64) -> Result<(), Error> {
        self.mpv.property("speed", &format!("{speed:.3}"))
    }

    pub fn set_muted(&self, muted: bool) -> Result<(), Error> {
        self.mpv.property("mute", if muted { "yes" } else { "no" })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.mpv.command(&["quit"]);
        // SAFETY: valid handle; wakes the event thread.
        unsafe { (self.mpv.api.wakeup)(self.mpv.handle) };
        if let Some(t) = self.events.take() {
            let _ = t.join();
        }
    }
}

fn event_loop(mpv: &Mpv, emit: impl Fn(Event)) {
    let mut last_pos = Instant::now() - POSITION_INTERVAL;
    loop {
        // SAFETY: valid handle; the event lives until the next wait_event.
        let ev = unsafe { &*(mpv.api.wait_event)(mpv.handle, -1.0) };
        match ev.event_id {
            EVENT_NONE => {}
            EVENT_SHUTDOWN => break,
            EVENT_START_FILE => emit(Event::Loading),
            EVENT_FILE_LOADED => emit(Event::Loaded),
            EVENT_PLAYBACK_RESTART => emit(Event::Buffering(false)),
            EVENT_END_FILE if !ev.data.is_null() => {
                // SAFETY: for END_FILE, data points to mpv_event_end_file.
                let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                match end.reason {
                    END_FILE_REASON_EOF => emit(Event::Ended),
                    END_FILE_REASON_ERROR => emit(Event::Failed(mpv.api.error_text(end.error))),
                    _ => {}
                }
            }
            EVENT_PROPERTY_CHANGE if !ev.data.is_null() => {
                // SAFETY: for PROPERTY_CHANGE, data points to mpv_event_property.
                let prop = unsafe { &*(ev.data as *const MpvEventProperty) };
                if prop.data.is_null() {
                    continue; // property not available right now
                }
                match (ev.reply_userdata, prop.format) {
                    (ID_TIME_POS, FORMAT_DOUBLE) => {
                        if last_pos.elapsed() >= POSITION_INTERVAL {
                            last_pos = Instant::now();
                            // SAFETY: FORMAT_DOUBLE → data points to f64.
                            emit(Event::Position(unsafe { *(prop.data as *const f64) }));
                        }
                    }
                    // SAFETY: FORMAT_DOUBLE → f64.
                    (ID_DURATION, FORMAT_DOUBLE) => emit(Event::Duration(unsafe { *(prop.data as *const f64) })),
                    // SAFETY: FORMAT_FLAG → c_int.
                    (ID_PAUSE, FORMAT_FLAG) => emit(Event::Paused(unsafe { *(prop.data as *const c_int) } != 0)),
                    // SAFETY: FORMAT_FLAG → c_int.
                    (ID_BUFFERING, FORMAT_FLAG) => emit(Event::Buffering(unsafe { *(prop.data as *const c_int) } != 0)),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod boost_tests {
    use super::with_boost;

    #[test]
    fn boost_filter_is_appended_only_when_on() {
        assert_eq!(with_boost("", false), "");
        assert_eq!(with_boost("lavfi=[x]", false), "lavfi=[x]");
        assert!(with_boost("", true).starts_with("@boost:lavfi=["));
        assert!(with_boost("lavfi=[x]", true).starts_with("lavfi=[x],@boost:"));
    }
}
