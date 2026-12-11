// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod filewin;
mod i18n;
mod identify;
mod instance;
mod repo;
mod rt;
mod state;
mod tint;
mod update;
mod ui;

use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::*;
use muzic_core::Muzic;

use state::*;

fn main() {
    let core = match Muzic::open_default() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("MuzicStream could not open its storage: {e}");
            std::process::exit(1);
        }
    };

    // Audio files to play, each in its own window: from the command line, later from further processes
    let (tx, rx) = async_channel::unbounded::<std::path::PathBuf>();
    let files = instance::files_from_args();
    if let Some(dir) = muzic_core::Store::default_dir()
        && instance::hand_over(&dir, &files, tx.clone())
    {
        return;
    }
    for f in files {
        let _ = tx.send_blocking(f);
    }

    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets).with_http_client(rt::Http::new());
    // macOS passes opened files as URLs to the running app
    app.on_open_urls(move |urls| {
        for path in urls.iter().filter_map(|u| reqwest::Url::parse(u).ok()?.to_file_path().ok()) {
            let _ = tx.send_blocking(path);
        }
    });
    app.run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            // Near-black frame, slightly lighter content area, MuzicStream red as accent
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
                KeyBinding::new("space", PlayPause, Some("MuzicStream && !Input")),
                KeyBinding::new("ctrl-right", NextTrack, Some("MuzicStream")),
                KeyBinding::new("ctrl-left", PrevTrack, Some("MuzicStream")),
                KeyBinding::new("ctrl-k", FocusSearch, Some("MuzicStream")),
                KeyBinding::new("alt-left", GoBack, Some("MuzicStream")),
                KeyBinding::new("alt-right", GoForward, Some("MuzicStream")),
                KeyBinding::new("f11", ToggleFullscreen, Some("MuzicStream")),
                KeyBinding::new("escape", GoBack, Some("MuzicStream && !Input")),
            ]);

            // Custom title bar; gpui-component draws the window controls
            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(900.), px(600.))),
                // Shown in the taskbar and Alt+Tab; the title bar itself draws no text
                titlebar: Some(TitlebarOptions { title: Some("MuzicStream".into()), ..TitleBar::title_bar_options() }),
                ..TitleBar::window_options()
            };
            let main_core = core.clone();
            let main = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| MuzicApp::new(main_core, window, cx)))
                .expect("could not open the window");
            cx.activate(true);
            // Closing the main window ends the app, file windows included (it owns tray, sources and sync)
            let main = main.0.window_id();
            cx.on_window_closed(move |cx, id| {
                if id == main {
                    cx.quit();
                }
            })
            .detach();

            let core = core.clone();
            cx.spawn(async move |cx| {
                while let Ok(path) = rx.recv().await {
                    let core = core.clone();
                    cx.update(|cx| filewin::open(core, path, cx));
                }
            })
            .detach();
        });
}
