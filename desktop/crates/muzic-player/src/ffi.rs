//! Minimale Anbindung an die C-API von libmpv (`mpv/client.h`).
//! libmpv wird zur Laufzeit geladen: Die App startet auch ohne, und unter
//! Windows, macOS und Linux reicht dieselbe Binary.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::{Path, PathBuf};

use libloading::Library;

pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_DOUBLE: c_int = 5;

pub const EVENT_NONE: c_int = 0;
pub const EVENT_SHUTDOWN: c_int = 1;
pub const EVENT_START_FILE: c_int = 6;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;
pub const EVENT_PLAYBACK_RESTART: c_int = 21;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;

pub const END_FILE_REASON_EOF: c_int = 0;
pub const END_FILE_REASON_ERROR: c_int = 4;

#[repr(C)]
pub struct MpvEvent {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvEventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct MpvEventEndFile {
    pub reason: c_int,
    pub error: c_int,
    pub playlist_entry_id: i64,
    pub playlist_insert_id: i64,
    pub playlist_insert_num_entries: c_int,
}

type Handle = *mut c_void;

pub struct Api {
    _lib: Library,
    pub create: unsafe extern "C" fn() -> Handle,
    pub initialize: unsafe extern "C" fn(Handle) -> c_int,
    pub set_option_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    pub set_property_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    pub command: unsafe extern "C" fn(Handle, *mut *const c_char) -> c_int,
    pub observe_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    pub wait_event: unsafe extern "C" fn(Handle, f64) -> *mut MpvEvent,
    pub wakeup: unsafe extern "C" fn(Handle),
    pub terminate_destroy: unsafe extern "C" fn(Handle),
    pub error_string: unsafe extern "C" fn(c_int) -> *const c_char,
}

/// Dateinamen von libmpv je System.
fn lib_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll", "libmpv.dll"]
    } else if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else {
        &["libmpv.so.2", "libmpv.so"]
    }
}

/// Wo nach libmpv gesucht wird: `MUZIC_LIBMPV`, neben der Programmdatei,
/// im `vendor/`-Ordner (Entwicklung), typische Homebrew-Pfade, dann Systemsuche.
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("MUZIC_LIBMPV") {
        out.push(PathBuf::from(p));
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.to_path_buf());
        dirs.push(dir.join("../Frameworks")); // macOS-App-Bundle
        dirs.push(dir.join("../Resources"));
        dirs.push(dir.join("lib"));
        dirs.push(dir.join("../lib/muzic")); // Linux-Paket (deb/AppImage)
        // Entwicklung: desktop/target/debug[/examples]/… → desktop/vendor
        dirs.extend(dir.ancestors().skip(1).take(4).map(|a| a.join("vendor")));
    }
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/lib".into());
        dirs.push("/usr/local/lib".into());
    }
    for d in dirs {
        for n in lib_names() {
            out.push(d.join(n));
        }
    }
    // Zuletzt: Suche des Betriebssystems (PATH, ldconfig, …)
    out.extend(lib_names().iter().map(PathBuf::from));
    out
}

fn try_load(path: &Path) -> Option<Library> {
    if path.components().count() > 1 && !path.exists() {
        return None;
    }
    // SAFETY: libmpv führt beim Laden keinen Code mit Seiteneffekten aus.
    unsafe { Library::new(path).ok() }
}

impl Api {
    pub fn load() -> Result<Api, String> {
        let lib = candidates()
            .iter()
            .find_map(|p| try_load(p))
            .ok_or_else(|| format!("libmpv nicht gefunden (gesucht: {})", lib_names().join(", ")))?;
        // SAFETY: Die Signaturen entsprechen mpv/client.h.
        unsafe {
            macro_rules! sym {
                ($name:literal) => {
                    *lib.get(concat!($name, "\0").as_bytes()).map_err(|e| format!("libmpv: {} fehlt ({e})", $name))?
                };
            }
            Ok(Api {
                create: sym!("mpv_create"),
                initialize: sym!("mpv_initialize"),
                set_option_string: sym!("mpv_set_option_string"),
                set_property_string: sym!("mpv_set_property_string"),
                command: sym!("mpv_command"),
                observe_property: sym!("mpv_observe_property"),
                wait_event: sym!("mpv_wait_event"),
                wakeup: sym!("mpv_wakeup"),
                terminate_destroy: sym!("mpv_terminate_destroy"),
                error_string: sym!("mpv_error_string"),
                _lib: lib,
            })
        }
    }

    pub fn error_text(&self, code: c_int) -> String {
        // SAFETY: mpv_error_string liefert immer einen statischen C-String.
        unsafe { CStr::from_ptr((self.error_string)(code)).to_string_lossy().into_owned() }
    }
}

pub fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}
