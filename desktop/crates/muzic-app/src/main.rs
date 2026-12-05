// Kein Konsolenfenster im Release-Build unter Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod repo;
mod rt;
mod state;
mod ui;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use muzic_core::Muzic;

use state::*;

fn main() {
    let core = match Muzic::open_default() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Muzic konnte seinen Speicher nicht öffnen: {e}");
            std::process::exit(1);
        }
    };

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .with_http_client(rt::Http::new())
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            // Farben wie in der Web-App
            Theme::update(cx, |t| {
                t.background = rgb(0x192332).into();
                t.sidebar = rgb(0x121a26).into();
                t.secondary = rgb(0x1f2d43).into();
                t.muted = rgb(0x253245).into();
                t.list_hover = rgb(0x1f2c44).into();
                t.list_active = rgb(0x253650).into();
                t.popover = rgb(0x1f2d43).into();
                t.primary = rgb(0xf0484e).into();
                t.primary_hover = rgb(0xf25c61).into();
                t.primary_active = rgb(0xd93f45).into();
                t.foreground = rgb(0xe7eef6).into();
                t.muted_foreground = rgb(0x8a97ab).into();
            });

            cx.bind_keys([
                KeyBinding::new("space", PlayPause, Some("Muzic && !Input")),
                KeyBinding::new("ctrl-right", NextTrack, Some("Muzic")),
                KeyBinding::new("ctrl-left", PrevTrack, Some("Muzic")),
                KeyBinding::new("ctrl-k", FocusSearch, Some("Muzic")),
                KeyBinding::new("alt-left", GoBack, Some("Muzic")),
            ]);

            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(560.))),
                titlebar: Some(TitlebarOptions { title: Some("Muzic".into()), ..Default::default() }),
                ..Default::default()
            };
            let core = core.clone();
            gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| MuzicApp::new(core, window, cx)))
                .expect("Fenster konnte nicht geöffnet werden");
            cx.activate(true);
        });
}
