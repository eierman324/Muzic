// Kein Konsolenfenster im Release-Build unter Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod repo;
mod rt;
mod state;
mod tint;
mod ui;

use gpui_kit::component::{Theme, ThemeMode, TitleBar};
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
            // Fast schwarzer Rahmen, leicht hellere Inhaltsfläche, Muzic-Rot als Akzent
            Theme::update(cx, |t| {
                t.background = ui::PANEL.into();
                t.sidebar = ui::BG.into();
                t.title_bar = ui::BG.into();
                t.title_bar_border = ui::BG.into();
                t.secondary = ui::RAISED.into();
                t.secondary_hover = ui::HOVER.into();
                t.secondary_active = ui::ACTIVE.into();
                t.muted = ui::RAISED.into();
                t.list_hover = ui::HOVER.into();
                t.list_active = ui::ACTIVE.into();
                t.popover = ui::RAISED.into();
                t.border = rgb(0x26262c).into();
                t.input = rgb(0x2c2c33).into();
                t.primary = rgb(0xf0484e).into();
                t.primary_hover = rgb(0xf25c61).into();
                t.primary_active = rgb(0xd93f45).into();
                t.foreground = rgb(0xf2f2f5).into();
                t.muted_foreground = ui::MUTED.into();
                t.button_primary = rgb(0xf0484e).into();
                t.button_primary_hover = rgb(0xf25c61).into();
                t.button_primary_active = rgb(0xd93f45).into();
                t.button_primary_foreground = rgb(0xffffff).into();
                t.button = ui::RAISED.into();
                t.button_hover = ui::HOVER.into();
                t.button_active = ui::ACTIVE.into();
                t.slider_bar = rgb(0xf2f2f5).into();
                t.slider_thumb = rgb(0xffffff).into();
                t.radius = px(8.);
                t.radius_lg = px(12.);
            });

            cx.bind_keys([
                KeyBinding::new("space", PlayPause, Some("Muzic && !Input")),
                KeyBinding::new("ctrl-right", NextTrack, Some("Muzic")),
                KeyBinding::new("ctrl-left", PrevTrack, Some("Muzic")),
                KeyBinding::new("ctrl-k", FocusSearch, Some("Muzic")),
                KeyBinding::new("alt-left", GoBack, Some("Muzic")),
                KeyBinding::new("alt-right", GoForward, Some("Muzic")),
                KeyBinding::new("escape", GoBack, Some("Muzic && !Input")),
            ]);

            // Eigene Titelleiste (wie Spotify/Riff), Fenstersteuerung zeichnet gpui-component
            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(600.))),
                ..TitleBar::window_options()
            };
            let core = core.clone();
            gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| MuzicApp::new(core, window, cx)))
                .expect("Fenster konnte nicht geöffnet werden");
            cx.activate(true);
        });
}
