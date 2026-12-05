//! System-Integration: Medientasten und Now-Playing-Anzeige des Betriebssystems
//! (Windows SMTC, macOS Now Playing, Linux MPRIS) sowie ein Tray-Symbol.

use std::ffi::c_void;
use std::time::Duration;

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};

/// Befehle, die vom System (Medientasten, Tray) an die App gehen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Prev,
    Stop,
    /// Absolute Position in Sekunden.
    SeekTo(f64),
    /// Relativ, in Sekunden (+/-).
    SeekBy(f64),
    Show,
    Quit,
}

/// Medientasten und Now-Playing.
pub struct MediaKeys {
    controls: MediaControls,
}

impl MediaKeys {
    /// `hwnd`: Fensterhandle (nur unter Windows nötig).
    pub fn new(hwnd: Option<*mut c_void>, on: impl Fn(Command) + Send + 'static) -> Option<MediaKeys> {
        if cfg!(windows) && hwnd.is_none() {
            return None;
        }
        let config = PlatformConfig { dbus_name: "muzic", display_name: "Muzic", hwnd };
        let mut controls = MediaControls::new(config).ok()?;
        controls
            .attach(move |e: MediaControlEvent| {
                let cmd = match e {
                    MediaControlEvent::Play => Command::Play,
                    MediaControlEvent::Pause => Command::Pause,
                    MediaControlEvent::Toggle => Command::Toggle,
                    MediaControlEvent::Next => Command::Next,
                    MediaControlEvent::Previous => Command::Prev,
                    MediaControlEvent::Stop => Command::Stop,
                    MediaControlEvent::SetPosition(MediaPosition(d)) => Command::SeekTo(d.as_secs_f64()),
                    MediaControlEvent::Seek(dir) => Command::SeekBy(if dir == SeekDirection::Forward { 10.0 } else { -10.0 }),
                    MediaControlEvent::SeekBy(dir, d) => {
                        let s = d.as_secs_f64();
                        Command::SeekBy(if dir == SeekDirection::Forward { s } else { -s })
                    }
                    MediaControlEvent::Raise => Command::Show,
                    MediaControlEvent::Quit => Command::Quit,
                    _ => return,
                };
                on(cmd);
            })
            .ok()?;
        Some(MediaKeys { controls })
    }

    pub fn set_track(&mut self, title: &str, artist: &str, album: Option<&str>, cover: Option<&str>, duration: Option<f64>) {
        let _ = self.controls.set_metadata(MediaMetadata {
            title: Some(title),
            artist: Some(artist),
            album,
            cover_url: cover,
            duration: duration.filter(|d| *d > 0.0).map(Duration::from_secs_f64),
        });
    }

    pub fn set_state(&mut self, playing: Option<bool>, position: f64) {
        let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
        let _ = self.controls.set_playback(match playing {
            None => MediaPlayback::Stopped,
            Some(true) => MediaPlayback::Playing { progress },
            Some(false) => MediaPlayback::Paused { progress },
        });
    }
}

/// Tray-Symbol mit kleinem Menü. Muss auf dem Haupt-Thread erstellt werden.
#[cfg(any(windows, target_os = "macos"))]
pub struct Tray {
    _icon: tray_icon::TrayIcon,
}

#[cfg(not(any(windows, target_os = "macos")))]
pub struct Tray;

impl Tray {
    #[cfg(any(windows, target_os = "macos"))]
    pub fn new(on: impl Fn(Command) + Send + Sync + 'static) -> Option<Tray> {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        let menu = Menu::new();
        let show = MenuItem::new("Muzic öffnen", true, None);
        let toggle = MenuItem::new("Abspielen / Pause", true, None);
        let next = MenuItem::new("Nächster Titel", true, None);
        let prev = MenuItem::new("Vorheriger Titel", true, None);
        let quit = MenuItem::new("Beenden", true, None);
        menu.append_items(&[&show, &PredefinedMenuItem::separator(), &toggle, &next, &prev, &PredefinedMenuItem::separator(), &quit]).ok()?;
        let ids = [
            (show.id().clone(), Command::Show),
            (toggle.id().clone(), Command::Toggle),
            (next.id().clone(), Command::Next),
            (prev.id().clone(), Command::Prev),
            (quit.id().clone(), Command::Quit),
        ];
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Some((_, c)) = ids.iter().find(|(id, _)| *id == e.id) {
                on(*c);
            }
        })));
        let icon = tray_icon::TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Muzic")
            .with_icon(tray_icon::Icon::from_rgba(icon_rgba(32), 32, 32).ok()?)
            .build()
            .ok()?;
        Some(Tray { _icon: icon })
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn new(_on: impl Fn(Command) + Send + Sync + 'static) -> Option<Tray> {
        None
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn set_tooltip(&self, text: &str) {
        let _ = self._icon.set_tooltip(Some(text));
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    pub fn set_tooltip(&self, _text: &str) {}
}

/// Einfaches App-Symbol: roter Kreis mit Notenzeichen-artigem Balken (ohne Bilddatei).
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn icon_rgba(n: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((n * n * 4) as usize);
    let c = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let d = (dx * dx + dy * dy).sqrt();
            let inside = d <= c;
            // weiße „Klangbalken“ in der Mitte
            let bar = [(-6.0, 5.0), (-2.0, 9.0), (2.0, 7.0), (6.0, 4.0)]
                .iter()
                .any(|(bx, h): &(f32, f32)| (dx - bx).abs() <= 1.2 && dy.abs() <= *h);
            let (r, g, b, a) = if !inside {
                (0, 0, 0, 0)
            } else if bar {
                (255, 255, 255, 255)
            } else {
                (0xf0, 0x48, 0x4e, 255)
            };
            v.extend_from_slice(&[r, g, b, a]);
        }
    }
    v
}
