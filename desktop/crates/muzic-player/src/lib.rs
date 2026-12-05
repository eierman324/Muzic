//! Audio-Wiedergabe für Muzic über libmpv: nur Audio, kein Video,
//! kleine Puffer, Ereignisse gedrosselt – damit die App sparsam bleibt.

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

/// Was der Player meldet.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Ein neuer Titel wird geladen.
    Loading,
    /// Titel geladen, Wiedergabe kann starten.
    Loaded,
    /// Wiedergabeposition in Sekunden (höchstens ~4× pro Sekunde).
    Position(f64),
    /// Gesamtdauer in Sekunden.
    Duration(f64),
    Paused(bool),
    /// Wartet auf Daten aus dem Netz.
    Buffering(bool),
    /// Titel regulär zu Ende.
    Ended,
    /// Titel konnte nicht (weiter) abgespielt werden.
    Failed(String),
}

const ID_TIME_POS: u64 = 1;
const ID_DURATION: u64 = 2;
const ID_PAUSE: u64 = 3;
const ID_BUFFERING: u64 = 4;

/// Mindestabstand zwischen zwei `Position`-Ereignissen.
const POSITION_INTERVAL: Duration = Duration::from_millis(250);

struct Mpv {
    api: Api,
    handle: *mut std::ffi::c_void,
}

// SAFETY: Die libmpv-Client-API ist laut Dokumentation thread-sicher.
unsafe impl Send for Mpv {}
unsafe impl Sync for Mpv {}

impl Mpv {
    fn check(&self, code: c_int) -> Result<(), Error> {
        if code < 0 { Err(Error::Mpv(self.api.error_text(code))) } else { Ok(()) }
    }

    fn option(&self, name: &str, value: &str) -> Result<(), Error> {
        let (n, v) = (cstr(name), cstr(value));
        // SAFETY: gültiger Handle, nullterminierte Strings.
        self.check(unsafe { (self.api.set_option_string)(self.handle, n.as_ptr(), v.as_ptr()) })
    }

    fn property(&self, name: &str, value: &str) -> Result<(), Error> {
        let (n, v) = (cstr(name), cstr(value));
        // SAFETY: wie oben.
        self.check(unsafe { (self.api.set_property_string)(self.handle, n.as_ptr(), v.as_ptr()) })
    }

    fn command(&self, args: &[&str]) -> Result<(), Error> {
        let owned: Vec<_> = args.iter().map(|a| cstr(a)).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        // SAFETY: nullterminiertes Array gültiger C-Strings, lebt bis nach dem Aufruf.
        self.check(unsafe { (self.api.command)(self.handle, ptrs.as_mut_ptr()) })
    }

    fn observe(&self, id: u64, name: &str, format: c_int) -> Result<(), Error> {
        let n = cstr(name);
        // SAFETY: gültiger Handle.
        self.check(unsafe { (self.api.observe_property)(self.handle, id, n.as_ptr(), format) })
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: Handle wird nur hier freigegeben, der Ereignis-Thread ist dann beendet.
        unsafe { (self.api.terminate_destroy)(self.handle) }
    }
}

/// Der Player. Befehle dürfen aus jedem Thread kommen.
pub struct Player {
    mpv: Arc<Mpv>,
    events: Option<JoinHandle<()>>,
}

impl Player {
    /// Lädt libmpv und startet den Player. `on_event` wird aus einem eigenen
    /// Thread aufgerufen.
    pub fn new(on_event: impl Fn(Event) + Send + 'static) -> Result<Player, Error> {
        let api = Api::load().map_err(Error::Load)?;
        // SAFETY: mpv_create hat keine Vorbedingungen.
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err(Error::Mpv("mpv_create fehlgeschlagen".into()));
        }
        let mpv = Mpv { api, handle };

        // Nur Audio, keine Konfigdateien/Skripte, kleine Netzpuffer.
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
            ("audio-client-name", "Muzic"),
        ] {
            mpv.option(k, v)?;
        }
        // SAFETY: gültiger Handle, noch nicht initialisiert.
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

    /// Spielt eine URL (oder Datei) ab, optional ab `start` Sekunden.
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

    /// Springt an eine absolute Position in Sekunden.
    pub fn seek(&self, secs: f64) -> Result<(), Error> {
        self.mpv.command(&["seek", &format!("{:.2}", secs.max(0.0)), "absolute"])
    }

    /// Lautstärke 0–100.
    pub fn set_volume(&self, volume: f64) -> Result<(), Error> {
        self.mpv.property("volume", &format!("{:.0}", volume.clamp(0.0, 100.0)))
    }

    pub fn set_muted(&self, muted: bool) -> Result<(), Error> {
        self.mpv.property("mute", if muted { "yes" } else { "no" })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.mpv.command(&["quit"]);
        // SAFETY: gültiger Handle; weckt den Ereignis-Thread.
        unsafe { (self.mpv.api.wakeup)(self.mpv.handle) };
        if let Some(t) = self.events.take() {
            let _ = t.join();
        }
    }
}

fn event_loop(mpv: &Mpv, emit: impl Fn(Event)) {
    let mut last_pos = Instant::now() - POSITION_INTERVAL;
    loop {
        // SAFETY: gültiger Handle; das Ereignis lebt bis zum nächsten wait_event.
        let ev = unsafe { &*(mpv.api.wait_event)(mpv.handle, -1.0) };
        match ev.event_id {
            EVENT_NONE => {}
            EVENT_SHUTDOWN => break,
            EVENT_START_FILE => emit(Event::Loading),
            EVENT_FILE_LOADED => emit(Event::Loaded),
            EVENT_PLAYBACK_RESTART => emit(Event::Buffering(false)),
            EVENT_END_FILE if !ev.data.is_null() => {
                // SAFETY: Bei END_FILE zeigt data auf mpv_event_end_file.
                let end = unsafe { &*(ev.data as *const MpvEventEndFile) };
                match end.reason {
                    END_FILE_REASON_EOF => emit(Event::Ended),
                    END_FILE_REASON_ERROR => emit(Event::Failed(mpv.api.error_text(end.error))),
                    _ => {}
                }
            }
            EVENT_PROPERTY_CHANGE if !ev.data.is_null() => {
                // SAFETY: Bei PROPERTY_CHANGE zeigt data auf mpv_event_property.
                let prop = unsafe { &*(ev.data as *const MpvEventProperty) };
                if prop.data.is_null() {
                    continue; // Eigenschaft gerade nicht verfügbar
                }
                match (ev.reply_userdata, prop.format) {
                    (ID_TIME_POS, FORMAT_DOUBLE) => {
                        if last_pos.elapsed() >= POSITION_INTERVAL {
                            last_pos = Instant::now();
                            // SAFETY: FORMAT_DOUBLE → data zeigt auf f64.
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
