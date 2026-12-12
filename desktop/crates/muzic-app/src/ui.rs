//! Rendering: title bar, sidebar, pages, player bar, queue, full-screen
//! “Now playing”. Style: near-black frame, rounded content area, color glow
//! from the cover.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, WindowExt, Disableable, Icon, Sizable, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use muzic_core::model::fmt_duration;
use muzic_core::{Card, Item, Layout, Link, Mode, RefKind, Section, Song, SourceStatus};

use crate::i18n::{is_german, tr};
use crate::state::*;
use crate::t;

// ---------- Colors ----------

const fn hex(h: u32) -> Rgba {
    Rgba { r: ((h >> 16) & 0xff) as f32 / 255.0, g: ((h >> 8) & 0xff) as f32 / 255.0, b: (h & 0xff) as f32 / 255.0, a: 1.0 }
}
/// Window frame, sidebar, player bar
pub const BG: Rgba = hex(0x09090b);
/// Content area
pub const PANEL: Rgba = hex(0x131316);
/// Cards, input fields
pub const RAISED: Rgba = hex(0x1c1c21);
pub const HOVER: Rgba = hex(0x222228);
pub const ACTIVE: Rgba = hex(0x2a2a31);
pub const MUTED: Rgba = hex(0x8d8d98);

/// Suggested sources (same list as in the web app).
const SUGGESTED: &str = include_str!("../../../../web/suggested-sources.json");

#[derive(serde::Deserialize)]
struct Suggested {
    url: String,
    name: String,
    what: String,
}

#[derive(Clone)]
struct DraggedSong {
    ix: usize,
    title: SharedString,
}

impl Render for DraggedSong {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().px_3().py_1().rounded(px(8.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).child(self.title.clone())
    }
}

#[derive(Clone)]
struct DraggedSource {
    id: String,
    name: SharedString,
}

impl Render for DraggedSource {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().px_3().py_1().rounded(px(8.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).child(self.name.clone())
    }
}

pub fn cover(url: Option<&str>, size: f32, radius: f32, cx: &App) -> Div {
    let base = div().size(px(size)).flex_shrink_0().rounded(px(radius)).bg(cx.theme().muted).overflow_hidden();
    match url {
        // GPUI only clips children rectangularly: the rounding has to be on the image itself
        Some(u) => base.child(img(SharedString::from(u.to_string())).size_full().rounded(px(radius)).object_fit(ObjectFit::Cover).with_fallback(|| div().into_any_element())),
        None => base.flex().items_center().justify_center().child(Icon::new(Lucide::Music).text_color(cx.theme().muted_foreground)),
    }
}

/// Round icon without border (player, title bar). `tip` is English and translated here.
fn icon_btn(id: impl Into<ElementId>, icon: Lucide, size: f32, active: bool, tip: &'static str, cx: &App) -> Stateful<Div> {
    let fg = cx.theme().foreground;
    let accent = cx.theme().primary;
    let tip = tr(tip);
    div()
        .id(id)
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .text_color(if active { accent } else { hsla(0., 0., 0.75, 1.) })
        .hover(move |s| s.text_color(if active { accent } else { fg }).bg(HOVER))
        // A click in the title bar must not move the window:
        // occlude() covers the drag area (HTCAPTION) beneath it on Windows
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        .child(Icon::new(icon).size(px(size * 0.5)))
}

/// Playlist cover, or a colored tile without one.
/// Own picture, else a 2×2 mosaic of song covers, else the first song cover, else a gradient.
fn playlist_cover(p: &muzic_core::model::Playlist, size: f32, cx: &App) -> Div {
    if p.thumb.is_some() {
        return cover(p.thumb.as_deref(), size, 10., cx);
    }
    if p.covers.len() >= 4 {
        let half = size / 2.;
        let tile = |u: &String| img(SharedString::from(u.clone())).size(px(half)).object_fit(ObjectFit::Cover).with_fallback(|| div().into_any_element());
        // GPUI clips only rectangularly: round the outer corners on the images themselves
        return v_flex()
            .size(px(size))
            .flex_shrink_0()
            .bg(cx.theme().muted)
            .child(h_flex().child(tile(&p.covers[0]).rounded_tl(px(10.))).child(tile(&p.covers[1]).rounded_tr(px(10.))))
            .child(h_flex().child(tile(&p.covers[2]).rounded_bl(px(10.))).child(tile(&p.covers[3]).rounded_br(px(10.))));
    }
    if let Some(first) = p.covers.first() {
        return cover(Some(first), size, 10., cx);
    }
    div()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(135., linear_color_stop(hex(0x047857), 0.), linear_color_stop(hex(0x0e7490), 1.)))
        .child(Icon::new(Lucide::ListMusic).size(px(size * 0.36)).text_color(gpui_kit::white()))
}

fn page_title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(40.)).line_height(px(48.)).font_weight(FontWeight::EXTRA_BOLD).child(text.into())
}

fn section_title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(22.)).font_weight(FontWeight::BOLD).child(text.into())
}

/// Pill-shaped toggle (tabs, mode).
fn pill(id: impl Into<ElementId>, label: impl Into<SharedString>, selected: bool, cx: &App) -> Stateful<Div> {
    let fg = cx.theme().foreground;
    div()
        .id(id)
        .px_4()
        .py_1p5()
        .rounded_full()
        .cursor_pointer()
        .text_sm()
        .font_medium()
        .when(selected, |el| el.bg(fg).text_color(BG))
        .when(!selected, |el| el.bg(RAISED).hover(|s| s.bg(HOVER)))
        .child(label.into())
}

/// Soft gradient from the top, in the base color of the cover.
fn glow(tint: Hsla, height: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(height))
        // overflow_hidden clips rectangular: round the glow itself so the panel's top corners stay round (#63)
        .rounded_t(px(14.))
        .bg(linear_gradient(180., linear_color_stop(tint.opacity(0.55), 0.), linear_color_stop(tint.opacity(0.), 1.)))
}

fn total_minutes(songs: &[Song]) -> Option<String> {
    let secs: f64 = songs.iter().filter_map(|s| s.dur).sum();
    if secs <= 0.0 {
        return None;
    }
    let m = (secs / 60.0).round() as u64;
    Some(if m >= 60 { t!("{} hr {} min", m / 60, m % 60) } else { t!("{} min", m) })
}

impl Render for MuzicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Base colors: current song and (on album/artist pages) the page cover
        let song_thumb = self.pl.current().and_then(|s| s.thumb.clone());
        let song_tint = self.tint(song_thumb.as_deref(), cx);
        let page_thumb = match (&self.page, &self.browse) {
            (Page::Browse(_), Load::Ready(p)) => p.header.thumb.clone(),
            _ => None,
        };
        let page_tint = match page_thumb {
            Some(t) => self.tint(Some(&t), cx),
            None => song_tint,
        };
        let fallback = cx.theme().primary.opacity(0.35);

        if self.now_playing && self.np_lyrics {
            self.ensure_lyrics(cx);
            // Synced lyrics move on between position events: draw every frame while playing
            if !self.pl.paused && matches!(&self.lyrics, Load::Ready(Some(l)) if l.sync != "none") {
                window.request_animation_frame();
            }
        }
        let body = if self.now_playing && self.pl.current().is_some() {
            self.render_now_playing(song_tint.unwrap_or(fallback), window, cx).into_any_element()
        } else {
            v_flex()
                .flex_1()
                .min_h_0()
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .px_2()
                        .gap_2()
                        .items_start()
                        .child(self.render_sidebar(cx))
                        .child(
                            div().flex_1().min_w_0().h_full().rounded(px(14.)).bg(PANEL).overflow_hidden().child(
                                div().id("page").size_full().overflow_y_scrollbar().child(
                                    div()
                                        .relative()
                                        .min_h_full()
                                        .child(glow(page_tint.unwrap_or(fallback), 420.))
                                        .child(
                                            div()
                                                .relative()
                                                .px_8()
                                                .pt_8()
                                                .pb_12()
                                                // Own image cache per page: its covers are released when leaving it
                                                .image_cache(retain_all(SharedString::from(format!("page-{:?}", self.page))))
                                                .child(self.render_page(window, cx)),
                                        ),
                                ),
                            ),
                        )
                        .when(self.show_queue, |el| el.child(self.render_queue(cx))),
                )
                .child(self.render_player_bar(cx))
                .into_any_element()
        };

        v_flex()
            .size_full()
            .bg(BG)
            .text_color(cx.theme().foreground)
            .key_context("MuzicStream")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PlayPause, w, cx| this.toggle_play(w, cx)))
            .on_action(cx.listener(|this, _: &NextTrack, w, cx| this.advance(1, true, w, cx)))
            .on_action(cx.listener(|this, _: &PrevTrack, w, cx| this.advance(-1, true, w, cx)))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.go_back(cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go_forward(cx)))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|this, _: &FocusSearch, w, cx| this.search.update(cx, |s, cx| s.focus(w, cx))))
            .child(self.render_title_bar(song_tint.unwrap_or(fallback), cx))
            .child(body)
    }
}

impl MuzicApp {
    fn render_title_bar(&self, tint: Hsla, cx: &mut Context<Self>) -> impl IntoElement {
        let np = self.now_playing && self.pl.current().is_some();
        // In “Now playing” the gradient already starts in the title bar
        let bg: Hsla = if np { hsla(tint.h, tint.s, tint.l * 0.55, 1.) } else { BG.into() };
        TitleBar::new()
            .h(px(46.))
            .bg(bg)
            .border_color(bg)
            .child(
                h_flex()
                    .w_full()
                    .h_full()
                    .gap_1()
                    .child(
                        h_flex()
                            .flex_1()
                            .gap_1()
                            .when(np, |el| {
                                el.child(icon_btn("np-close", Lucide::ChevronDown, 32., false, "Close (Esc)", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.now_playing = false;
                                    cx.notify();
                                })))
                            })
                            .when(!np, |el| {
                                el.child(div().w(px(46.)).flex().justify_center().child(Icon::new(Lucide::AudioLines).size(px(22.)).text_color(cx.theme().primary)))
                                    .child(
                                        icon_btn("back", Lucide::ChevronLeft, 32., false, "Back (Alt+←)", cx)
                                            .when(self.back.is_empty(), |el| el.opacity(0.35))
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_back(cx))),
                                    )
                                    .child(
                                        icon_btn("forward", Lucide::ChevronRight, 32., false, "Forward (Alt+→)", cx)
                                            .when(self.forward.is_empty(), |el| el.opacity(0.35))
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_forward(cx))),
                                    )
                            }),
                    )
                    .when(!np, |el| {
                        el.child(
                            div()
                                .id("search-box")
                                .w(px(460.))
                                .flex_shrink_0()
                                .occlude()
                                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                                .child(Input::new(&self.search).cleanable(true).prefix(Icon::new(Lucide::Search).small().text_color(MUTED))),
                        )
                    })
                    .child(div().flex_1()),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let fg = cx.theme().foreground;
        let item = |id: &'static str, icon: Lucide, label: &'static str, page: Page, active: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .cursor_pointer()
                .text_color(if active { fg } else { MUTED.into() })
                .when(active, |el| el.bg(RAISED))
                .hover(move |s| s.bg(HOVER).text_color(fg))
                .tooltip(move |w, cx| Tooltip::new(tr(label)).build(w, cx))
                .child(Icon::new(icon).size(px(22.)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(page.clone(), cx)))
        };
        // Colored tiles for the library
        let tile = |id: &'static str, icon: Lucide, label: &'static str, from: u32, to: u32, page: Page, active: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .cursor_pointer()
                .bg(linear_gradient(135., linear_color_stop(hex(from), 0.), linear_color_stop(hex(to), 1.)))
                .when(active, |el| el.border_2().border_color(fg))
                .hover(|s| s.opacity(0.85))
                .tooltip(move |w, cx| Tooltip::new(tr(label)).build(w, cx))
                .child(Icon::new(icon).size(px(22.)).text_color(gpui_kit::white()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(page.clone(), cx)))
        };
        let page = &self.page;
        v_flex()
            .w(px(56.))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pb_2()
            .child(item("nav-home", Lucide::House, "Home", Page::Home, *page == Page::Home, cx))
            .child(
                div()
                    .id("nav-search")
                    .size(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .text_color(if matches!(page, Page::Search(_)) { fg } else { MUTED.into() })
                    .when(matches!(page, Page::Search(_)), |el| el.bg(RAISED))
                    .hover(move |s| s.bg(HOVER).text_color(fg))
                    .tooltip(|w, cx| Tooltip::new(t!("Search (Ctrl+K)")).build(w, cx))
                    .child(Icon::new(Lucide::Search).size(px(22.)))
                    .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                        this.now_playing = false;
                        this.search.update(cx, |s, cx| s.focus(w, cx));
                        cx.notify();
                    })),
            )
            .child(item("nav-src", Lucide::Globe, "Sources", Page::Sources, *page == Page::Sources, cx))
            .child(item("nav-host", Lucide::Server, "Host sources", Page::MySource, *page == Page::MySource, cx))
            .child(div().w(px(28.)).h(px(1.)).my_1().bg(ACTIVE))
            .child(tile("nav-saved", Lucide::Heart, "Saved", 0x4f46e5, 0x9333ea, Page::Library(LibraryTab::Saved), matches!(page, Page::Library(LibraryTab::Saved | LibraryTab::Albums | LibraryTab::Artists)), cx))
            .child(tile(
                "nav-lib",
                Lucide::ListMusic,
                "Playlists",
                0x047857,
                0x0e7490,
                Page::Library(LibraryTab::Playlists),
                matches!(page, Page::Library(LibraryTab::Playlists) | Page::Playlist(_)),
                cx,
            ))
            .child(tile("nav-hist", Lucide::Clock, "Recently played", 0xc2410c, 0x7c2d12, Page::Library(LibraryTab::History), *page == Page::Library(LibraryTab::History), cx))
            .child(div().flex_1())
            .child(item("nav-settings", Lucide::Settings, "Settings", Page::Settings, *page == Page::Settings, cx))
            .child(item("nav-about", Lucide::Info, "About MuzicStream", Page::About, *page == Page::About, cx))
    }

    fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let account = self.render_account(cx);
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        v_flex()
            .gap_4()
            .max_w(px(760.))
            .child(page_title(t!("Settings")))
            .child(account)
            .child(
                v_flex()
                    .gap_2()
                    .child(section_title(t!("Backend")).pt_4())
                    .child(div().text_sm().text_color(theme.muted_foreground).child(t!("Keeps your account and syncs your library between devices. Music comes only from your sources.")))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.backend_url)))
                            .child(Button::new("save-backend").label(t!("Save")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_backend(cx)))),
                    )
                    .when_some(self.backend_msg.clone(), |el, m| el.child(div().text_sm().text_color(theme.muted_foreground).child(m))),
            )
            .child(section_title(t!("Language")).pt_4())
            .child(
                h_flex()
                    .gap_2()
                    .child(pill("lang-en", "English", !is_german(), cx).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.set_language(false, w, cx))))
                    .child(pill("lang-de", "Deutsch", is_german(), cx).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.set_language(true, w, cx)))),
            )
            .child(section_title(t!("Updates")).pt_4())
            .child(
                h_flex()
                    .gap_3()
                    .child(Switch::new("update-check").checked(self.update_check).on_change(cx.listener(|this, on: &bool, _, cx| this.set_update_check(*on, cx))))
                    .child(div().flex_1().child(t!("Check for updates when MuzicStream starts")))
                    .child(Button::new("update-now").ghost().icon(Lucide::RefreshCw).label(t!("Check now")).loading(self.update_busy).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.check_update(true, w, cx)))),
            )
            .when_some(self.update.clone(), |el, u| {
                let page = u.page.clone();
                let label = match self.update_progress {
                    Some(p) => t!("Updating… {}%", (p * 100.0).round() as u32),
                    None if u.installable() => t!("Update").to_string(),
                    None => t!("Download").to_string(),
                };
                el.child(
                    h_flex()
                        .gap_3()
                        .child(div().flex_1().child(t!("Version {} is available.", u.version)))
                        .child(Button::new("update-notes").ghost().icon(Lucide::ExternalLink).label(t!("What's new")).on_click(move |_, _, cx| cx.open_url(&page)))
                        .child(
                            Button::new("update-get")
                                .primary()
                                .icon(Lucide::Download)
                                .label(label)
                                .loading(self.update_progress.is_some())
                                .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.install_update(w, cx))),
                        ),
                )
            })
            .child(section_title(t!("Library")).pt_4())
            .child(
                h_flex()
                    .gap_3()
                    .child(div().flex_1().text_color(muted).child(t!("Favorites, playlists and history as a file, e.g. to move them to another device or to the web player.")))
                    .child(Button::new("lib-export").ghost().icon(Lucide::Download).label(t!("Export")).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.export_library(w, cx))))
                    .child(Button::new("lib-import").ghost().icon(Lucide::Upload).label(t!("Import")).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.import_library(w, cx)))),
            )
            .into_any_element()
    }

    fn render_about(&self, cx: &mut Context<Self>) -> AnyElement {
        // Bundled components and their licenses; full texts in THIRD-PARTY.txt (installer, built in CI).
        // Sources and the helpers they download bring their own THIRD-PARTY.txt.
        const PARTS: &[(&str, &str, &str)] = &[
            ("GPUI", "Apache-2.0", "UI framework by Zed Industries"),
            ("rusty-chromaprint", "MIT / Apache-2.0", "Audio fingerprints for AcoustID"),
            ("gpui-component", "Apache-2.0", "UI components by Longbridge"),
            ("Lucide", "ISC", "Icons"),
            ("libmpv", "GPL-2.0+", "Playback, loaded dynamically and replaceable (Linux, macOS: from the system)"),
            ("cloudflared", "Apache-2.0", "Quick Tunnel for “Host sources”"),
            ("SQLite", "Public Domain", "Storage"),
            ("Tokio, reqwest", "MIT", "Networking"),
            ("image", "MIT / Apache-2.0", "Cover colors"),
            ("qrcode", "MIT / Apache-2.0", "QR code for sharing a hosted source"),
            ("souvlaki", "MIT", "Media keys and Now Playing"),
            ("tray-icon", "MIT / Apache-2.0", "Tray icon"),
        ];
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        v_flex()
            .gap_4()
            .max_w(px(760.))
            .child(page_title(t!("About MuzicStream")))
            .child(div().text_color(muted).child(t!("Version {} · MIT license · github.com/eierman324/MuzicStream", env!("CARGO_PKG_VERSION"))))
            .child(h_flex().child(Button::new("about-discord").ghost().icon(Lucide::ExternalLink).label(t!("Join the Discord")).on_click(|_, _, cx| cx.open_url("https://discord.muzic.stream"))))
            .child(section_title(t!("Open source software used")).pt_4())
            .when_some(third_party_file(), |el, path| {
                let url = format!("file:///{}", path.to_string_lossy().replace('\\', "/").trim_start_matches('/'));
                el.child(Button::new("about-licenses").ghost().icon(Lucide::FileText).label(t!("All license texts")).on_click(move |_, _, cx| cx.open_url(&url)))
            })
            .child(v_flex().children(PARTS.iter().map(|(name, license, what)| {
                h_flex()
                    .py_2p5()
                    .gap_3()
                    .border_b_1()
                    .border_color(border)
                    .child(div().w(px(200.)).flex_shrink_0().font_semibold().child(*name))
                    .child(div().w(px(130.)).flex_shrink_0().text_sm().child(*license))
                    .child(div().flex_1().min_w_0().text_sm().text_color(muted).child(tr(what).to_string()))
            })))
            .into_any_element()
    }

    fn render_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.page {
            Page::Home => v_flex()
                .gap_8()
                .child(page_title(t!("For you")))
                .child(self.render_load(&self.home, |this, s, cx| this.render_sections(s, "home", true, cx), cx))
                .into_any_element(),
            Page::Search(q) => v_flex()
                .gap_8()
                .child(page_title(format!("“{q}”")))
                .child(self.render_load(&self.search_res, |this, s, cx| this.render_sections(s, "search", true, cx), cx))
                .into_any_element(),
            Page::Browse(_) => self.render_load(&self.browse, |this, p, cx| this.render_browse(p, cx), cx),
            Page::Library(tab) => self.render_library(*tab, cx),
            Page::Playlist(id) => self.render_playlist(*id, cx),
            Page::Sources => self.render_sources(cx),
            Page::MySource => self.render_my_source(window, cx),
            Page::Settings => self.render_settings(cx),
            Page::About => self.render_about(cx),
        }
    }

    fn render_load<T>(&self, load: &Load<T>, f: impl FnOnce(&Self, &T, &mut Context<Self>) -> AnyElement, cx: &mut Context<Self>) -> AnyElement {
        match load {
            Load::Idle | Load::Loading => h_flex().gap_2().py_8().text_color(cx.theme().muted_foreground).child(Icon::new(Lucide::LoaderCircle)).child(t!("Loading …")).into_any_element(),
            Load::Failed(e) => self.render_empty(t!("That didn't work"), e, cx),
            Load::Ready(v) => f(self, v, cx),
        }
    }

    fn render_empty(&self, title: &str, text: &str, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap_2()
            .py_12()
            .items_center()
            .child(div().text_lg().font_semibold().child(title.to_string()))
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(text.to_string()))
            .into_any_element()
    }

    fn render_sections(&self, sections: &[Section], scope: &'static str, covers: bool, cx: &mut Context<Self>) -> AnyElement {
        if sections.is_empty() {
            return if self.core.active().is_empty() {
                v_flex()
                    .gap_4()
                    .items_center()
                    .py_12()
                    .child(div().text_size(px(26.)).font_bold().child(t!("Welcome to MuzicStream")))
                    .child(div().text_color(cx.theme().muted_foreground).child(t!("MuzicStream doesn't come with music of its own. Add a source or host your own music.")))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("go-src").primary().rounded(px(999.)).label(t!("Add sources")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Sources, cx))))
                            .child(Button::new("go-host").rounded(px(999.)).label(t!("Host your own music")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::MySource, cx)))),
                    )
                    .into_any_element()
            } else {
                self.render_empty(t!("Nothing found"), t!("No active source had anything for this."), cx)
            };
        }
        let mut col = v_flex().gap_10();
        for (si, sec) in sections.iter().enumerate() {
            let mut head = h_flex().gap_2().items_center().child(section_title(tr(&sec.title).to_string()));
            if let Some(src) = sec.src.as_ref().and_then(|id| self.core.by_id(id)) {
                head = head.child(self.badge(&src.short_name(), cx));
            }
            let content = match sec.layout {
                Layout::List => self.render_song_list(&sec.items, (scope, si), covers, cx),
                Layout::Carousel => self.render_cards(&sec.items, (scope, si), cx),
            };
            col = col.child(v_flex().gap_4().when(!sec.title.is_empty(), |el| el.child(head)).child(content));
        }
        col.into_any_element()
    }

    pub fn badge(&self, text: &str, _cx: &App) -> Div {
        div().px_1p5().py_0p5().rounded(px(5.)).text_xs().font_medium().bg(ACTIVE).text_color(MUTED).child(text.to_string())
    }

    /// Artist or album names, each opening its page when it has one (#65). Clicks don't reach the row.
    fn link_line(&self, id: impl Into<SharedString>, links: &[Link], cx: &mut Context<Self>) -> Div {
        let id: SharedString = id.into();
        let mut line = div().flex().flex_nowrap().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis();
        for (i, l) in links.iter().enumerate() {
            if i > 0 {
                line = line.child(div().flex_shrink_0().child(", "));
            }
            let name = div().child(l.name.clone());
            line = match l.r#ref.clone() {
                Some(r) => line.child(
                    div()
                        .id((SharedString::from(format!("{id}-{i}")), i))
                        .cursor_pointer()
                        .hover(|s| s.underline().text_color(gpui_kit::white()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.navigate(Page::Browse(r.clone()), cx);
                        }))
                        .child(name),
                ),
                None => line.child(name),
            };
        }
        line
    }

    fn render_song_list(&self, items: &[Item], key: (&'static str, usize), covers: bool, cx: &mut Context<Self>) -> AnyElement {
        let songs = songs_of(items);
        let current = self.pl.current().map(|s| s.key.clone());
        // On the home and search pages only the first songs, the rest on request
        const SHORT: usize = 8;
        let id = format!("{}-{}", key.0, key.1);
        let short = matches!(key.0, "home" | "search") && songs.len() > SHORT + 2 && !self.expanded.contains(&id);
        let mut list = v_flex();
        let own_list = matches!(key.0, "pl" | "pl-custom");
        for (ix, song) in songs.iter().enumerate().take(if short { SHORT } else { usize::MAX }) {
            list = list.child(self.render_song_row(song, ix, songs.clone(), current.as_deref() == Some(song.key.as_str()), key, covers, cx));
        }
        if short {
            let more = songs.len() - SHORT;
            list = list.child(
                div()
                    .id(SharedString::from(format!("more-{id}")))
                    .mt_2()
                    .ml_3()
                    .text_sm()
                    .font_semibold()
                    .text_color(MUTED)
                    .cursor_pointer()
                    .hover(|s| s.text_color(gpui_kit::white()))
                    .child(t!("Show all ({} more)", more))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.expanded.insert(id.clone());
                        cx.notify();
                    })),
            );
        }
        if own_list {
            // Reports which rows are on screen: only their metadata is fetched (a playlist can have thousands of songs)
            let (app, all) = (cx.entity().downgrade(), songs.clone());
            let marker = canvas(
                move |bounds, window, cx| {
                    let row = px(PLAYLIST_ROW);
                    let first = ((px(0.) - bounds.origin.y) / row).floor().max(0.) as usize;
                    let last = ((window.viewport_size().height - bounds.origin.y) / row).ceil().max(0.) as usize;
                    let (first, last) = (first.saturating_sub(5), (last + 5).min(all.len()));
                    let all = all.clone();
                    let app = app.clone();
                    cx.defer(move |cx| {
                        app.update(cx, |this, cx| this.show_rows(all, first, last, cx)).ok();
                    });
                },
                |_, _, _, _| {},
            );
            return div().relative().child(list).child(marker.absolute().top_0().left_0().size_full()).into_any_element();
        }
        list.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_song_row(&self, song: &Song, ix: usize, list: Rc<Vec<Song>>, playing: bool, key: (&'static str, usize), covers: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().primary;
        let fav = self.is_favorite(song);
        let fav_song = song.clone();
        let q_song = song.clone();
        let menu = self.playlist_menu(song, ix, true, cx);
        // The lookup cache is only asked for rows near the screen
        let near = !matches!(key.0, "pl" | "pl-custom") || (ix + 20 >= self.vis.0 && ix <= self.vis.1 + 20);
        let available = !near || self.core.availability(song) != Some(false);
        let badges: Vec<String> = song.alts.iter().filter_map(|a| self.core.by_id(&a.src)).map(|s| s.short_name()).collect();
        const G: &str = "song-row";
        // Number; a play icon on hover, waves for the current song
        let num = div()
            .w(px(28.))
            .flex_shrink_0()
            .relative()
            .flex()
            .justify_center()
            .text_color(MUTED)
            .child(if playing {
                Icon::new(Lucide::AudioLines).small().text_color(accent).into_any_element()
            } else {
                div().group_hover(G, |s| s.invisible()).child((ix + 1).to_string()).into_any_element()
            })
            .when(!playing, |el| el.child(div().absolute().inset_0().flex().items_center().justify_center().invisible().group_hover(G, |s| s.visible()).child(Icon::new(Lucide::Play).small().text_color(gpui_kit::white()))));
        h_flex()
            .id((SharedString::from(format!("{}-{}", key.0, key.1)), ix))
            .group(G)
            .h(px(if covers { PLAYLIST_ROW } else { 52. }))
            .gap_4()
            .px_3()
            .rounded(px(10.))
            .cursor_pointer()
            .when(!available, |el| el.opacity(0.45))
            .when(playing, |el| el.bg(gpui_kit::white().opacity(0.05)))
            .hover(|s| s.bg(gpui_kit::white().opacity(0.07)))
            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(list.clone(), ix, w, cx)))
            // Custom order of a playlist: drag songs to move them
            .when(key.0 == "pl-custom", |el| {
                el.on_drag(DraggedSong { ix, title: song.title.clone().into() }, |d, _, _, cx| cx.new(|_| d.clone()))
                    .drag_over::<DraggedSong>(|st, _, _, _| st.bg(gpui_kit::white().opacity(0.12)))
                    .on_drop(cx.listener(move |this, d: &DraggedSong, _, cx| this.move_in_playlist(d.ix, ix, cx)))
            })
            .child(num)
            .when(covers, |el| el.child(cover(song.thumb.as_deref(), 40., 6., cx)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .min_w_0()
                            .when(song.explicit, |el| el.child(div().px_1().rounded(px(3.)).bg(ACTIVE).text_color(MUTED).text_size(px(10.)).font_bold().child("E")))
                            .child(div().truncate().font_medium().when(playing, |el| el.text_color(accent)).child(song.title.clone())),
                    )
                    .child(self.link_line(format!("sa-{}-{}-{ix}", key.0, key.1), &song.artists, cx).text_sm().text_color(MUTED)),
            )
            .when(covers, |el| el.child(self.link_line(format!("sl-{}-{}-{ix}", key.0, key.1), song.album.as_slice(), cx).w(px(220.)).flex_shrink_0().text_sm().text_color(MUTED)))
            .child(h_flex().w(px(120.)).flex_shrink_0().justify_end().gap_1().children(badges.into_iter().take(3).map(|b| self.badge(&b, cx))))
            .child(
                div()
                    .id(("fav", ix))
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .when(!fav, |el| el.invisible().group_hover(G, |s| s.visible()))
                    .text_color(if fav { accent } else { MUTED.into() })
                    .hover(|s| s.bg(HOVER))
                    .tooltip(move |w, cx| Tooltip::new(if fav { t!("Remove from Saved") } else { t!("Save") }).build(w, cx))
                    .child(Icon::new(Lucide::Heart).small())
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        this.toggle_favorite(&fav_song, w, cx)
                    })),
            )
            .child(div().w(px(46.)).text_sm().text_right().text_color(MUTED).child(song.duration_text().unwrap_or_default()))
            .child(
                div()
                    .id(("enqueue", ix))
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .invisible()
                    .group_hover(G, |s| s.visible())
                    .text_color(MUTED)
                    .hover(|s| s.bg(HOVER))
                    .tooltip(|w, cx| Tooltip::new(t!("Play next")).build(w, cx))
                    .child(Icon::new(Lucide::ListPlus).small())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.enqueue(q_song.clone(), cx)
                    })),
            )
            .child(menu)
    }

    /// “Add to playlist” button with a menu of all playlists (and “Remove” on a playlist page)
    /// and “Download”. In a song row (`row`) it shows on hover only.
    fn playlist_menu(&self, song: &Song, ix: usize, row: bool, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.entity().downgrade();
        let lists: Vec<(i64, String)> = self.playlists.iter().map(|p| (p.id, p.name.clone())).collect();
        let open = match self.page {
            Page::Playlist(id) => Some(id),
            _ => None,
        };
        let song = song.clone();
        div()
            .id(("pl-menu", ix))
            .when(row, |el| el.invisible().group_hover("song-row", |s| s.visible()))
            // Clicks on the menu must not start the song
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                Button::new(("pl-add", ix))
                    .ghost()
                    .when(row, |b| b.xsmall())
                    .icon(Lucide::Plus)
                    .tooltip(t!("Add to playlist"))
                    .dropdown_menu(move |mut menu, _, _| {
                        if let Some(id) = open.filter(|_| row) {
                            let (app, key) = (app.clone(), song.key.clone());
                            menu = menu
                                .item(PopupMenuItem::new(t!("Remove from this playlist")).icon(Lucide::Trash).on_click(move |_, w, cx| {
                                    app.update(cx, |this, cx| this.remove_from_playlist(id, &key, w, cx)).ok();
                                }))
                                .separator();
                        }
                        menu = menu.label(t!("Add to playlist"));
                        if lists.is_empty() {
                            let app = app.clone();
                            menu = menu.item(PopupMenuItem::new(t!("New playlist …")).icon(Lucide::Plus).on_click(move |_, w, cx| {
                                app.update(cx, |this, cx| this.open_new_playlist(w, cx)).ok();
                            }));
                        }
                        for (id, name) in lists.iter().filter(|(id, _)| !row || Some(*id) != open) {
                            let (app, song, id) = (app.clone(), song.clone(), *id);
                            menu = menu.item(PopupMenuItem::new(name.clone()).icon(Lucide::ListMusic).on_click(move |_, w, cx| {
                                app.update(cx, |this, cx| this.add_to_playlist(id, &song, w, cx)).ok();
                            }));
                        }
                        let (app, song) = (app.clone(), song.clone());
                        menu.separator().item(PopupMenuItem::new(t!("Download …")).icon(Lucide::Download).on_click(move |_, w, cx| {
                            app.update(cx, |this, cx| this.open_download(song.clone(), w, cx)).ok();
                        }))
                    }),
            )
            .into_any_element()
    }

    fn render_cards(&self, items: &[Item], key: (&'static str, usize), cx: &mut Context<Self>) -> AnyElement {
        let cards: Vec<&Card> = items
            .iter()
            .filter_map(|i| match i {
                Item::Card(c) => Some(c),
                _ => None,
            })
            .collect();
        let songs = songs_of(items);
        let mut row = h_flex().gap_2().items_start();
        for (ix, c) in cards.into_iter().enumerate() {
            let r = c.r#ref.clone();
            let artist = c.r#ref.kind == RefKind::Artist;
            row = row.child(
                v_flex()
                    .id((SharedString::from(format!("card-{}-{}", key.0, key.1)), ix))
                    .w(px(188.))
                    .flex_shrink_0()
                    .gap_2()
                    .p_2()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .hover(|s| s.bg(gpui_kit::white().opacity(0.06)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(Page::Browse(r.clone()), cx)))
                    .child(cover(c.thumb.as_deref(), 172., if artist { 86. } else { 10. }, cx))
                    .child(
                        v_flex()
                            .gap_0p5()
                            .when(artist, |el| el.items_center())
                            .child(div().truncate().font_semibold().child(c.title.clone()))
                            .child(div().truncate().text_sm().text_color(MUTED).child(if c.subtitle.is_empty() { tr(c.label()).to_string() } else { c.subtitle.clone() })),
                    ),
            );
        }
        // Mixed sections: songs additionally as a list
        let mut col = v_flex().gap_3().child(div().id(SharedString::from(format!("cards-{}-{}", key.0, key.1))).mx(px(-8.)).overflow_x_scroll().child(row));
        if !songs.is_empty() {
            col = col.child(self.render_song_list(items, key, true, cx));
        }
        col.into_any_element()
    }

    fn render_browse(&self, page: &muzic_core::BrowsePage, cx: &mut Context<Self>) -> AnyElement {
        let h = &page.header;
        let all: Rc<Vec<Song>> = Rc::new(page.sections.iter().flat_map(|s| songs_of(&s.items).iter().cloned().collect::<Vec<_>>()).collect());
        let artists = h.artists.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(", ");
        let is_artist = page.kind == RefKind::Artist;
        // Info line: the source's subtitle, otherwise counted here
        let mut meta: Vec<String> = Vec::new();
        if !h.subtitle.is_empty() && h.subtitle != artists {
            meta.push(h.subtitle.replace(" • ", " · "));
        } else if !all.is_empty() && !is_artist {
            meta.push(t!("{} songs", all.len()));
            if let Some(t) = total_minutes(&all) {
                meta.push(t);
            }
        }
        let kind = match page.kind {
            RefKind::Album => t!("Album"),
            RefKind::Artist => t!("Artist"),
            RefKind::Playlist => t!("Playlist"),
        };
        let all2 = all.clone();
        let header = h_flex()
            .gap_8()
            .items_end()
            .child(
                cover(h.thumb.as_deref(), 232., if is_artist { 116. } else { 14. }, cx)
                    .shadow(vec![BoxShadow { color: hsla(0., 0., 0., 0.5), offset: point(px(0.), px(16.)), blur_radius: px(40.), spread_radius: px(0.), inset: false }]),
            )
            .child(
                v_flex()
                    .gap_3()
                    .min_w_0()
                    .child(div().text_sm().font_semibold().text_color(gpui_kit::white().opacity(0.75)).child(kind))
                    .child(div().text_size(px(64.)).line_height(px(68.)).font_weight(FontWeight::EXTRA_BOLD).line_clamp(2).child(h.title.clone()))
                    .child(
                        h_flex()
                            .gap_2()
                            .text_color(gpui_kit::white().opacity(0.75))
                            .when(!artists.is_empty(), |el| el.child(self.link_line("hdr-artist", &h.artists, cx).font_semibold().text_color(gpui_kit::white())))
                            .children(meta.into_iter().enumerate().map(|(i, m)| h_flex().gap_2().when(i > 0 || !artists.is_empty(), |el| el.child("·")).child(m))),
                    ),
            );
        // The page as a tile for the library ("Save")
        let card = match &self.page {
            Page::Browse(r) => Some(Card { r#ref: r.clone(), title: h.title.clone(), subtitle: if artists.is_empty() { h.subtitle.clone() } else { artists.clone() }, thumb: h.thumb.clone() }),
            _ => None,
        };
        let saved = card.as_ref().is_some_and(|c| self.saved.iter().any(|s| s.r#ref == c.r#ref));
        let actions = h_flex()
            .gap_3()
            .when(!all.is_empty(), |el| {
                el.child(
                    Button::new("play-all")
                        .primary()
                        .large()
                        .rounded(px(999.))
                        .icon(Lucide::Play)
                        .label(t!("Play"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(all.clone(), 0, w, cx))),
                )
                .child(
                    icon_btn("play-shuffle", Lucide::Shuffle, 44., false, "Shuffle play", cx)
                        .bg(gpui_kit::white().opacity(0.08))
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_shuffled(all2.clone(), w, cx))),
                )
            })
            .when_some(card.filter(|c| !c.title.is_empty()), |el, card| {
                el.child(
                    Button::new("save-page")
                        .rounded(px(999.))
                        .icon(Lucide::Heart)
                        .when(saved, |b| b.primary())
                        .label(if saved { t!("Saved") } else { t!("Save") })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_saved_page(card.clone(), cx))),
                )
            });
        // Album pages without a cover in every row (like a track list)
        let covers = page.kind != RefKind::Album;
        v_flex().gap_8().child(header).child(actions).child(self.render_sections(&page.sections, "browse", covers, cx)).into_any_element()
    }

    /// Saved album, artist or playlist page as a tile in a wrapping grid.
    fn card_tile(&self, c: &Card, id: (&'static str, usize), cx: &mut Context<Self>) -> Stateful<Div> {
        let r = c.r#ref.clone();
        let artist = c.r#ref.kind == RefKind::Artist;
        v_flex()
            .id(id)
            .w(px(188.))
            .gap_2()
            .p_2()
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(gpui_kit::white().opacity(0.06)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(Page::Browse(r.clone()), cx)))
            .child(cover(c.thumb.as_deref(), 172., if artist { 86. } else { 10. }, cx))
            .child(
                v_flex()
                    .gap_0p5()
                    .when(artist, |el| el.items_center())
                    .child(div().truncate().font_semibold().child(c.title.clone()))
                    .child(div().truncate().text_sm().text_color(MUTED).child(if c.subtitle.is_empty() { tr(c.label()).to_string() } else { c.subtitle.clone() })),
            )
    }

    /// Cover, title and song count of "Saved" (the same on its three tabs) or "Recently played".
    fn library_header(&self, history: bool) -> Div {
        let songs = if history { &self.history } else { &self.favorites };
        let meta = [Some(t!("{} songs", songs.len())), total_minutes(songs)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let (from, to, icon, title) = if history { (0xc2410c, 0x7c2d12, Lucide::Clock, t!("Recently played")) } else { (0x4f46e5, 0x9333ea, Lucide::Heart, t!("Saved")) };
        h_flex()
            .gap_8()
            .items_end()
            .child(
                div()
                    .size(px(200.))
                    .flex_shrink_0()
                    .rounded(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(linear_gradient(135., linear_color_stop(hex(from), 0.), linear_color_stop(hex(to), 1.)))
                    .child(Icon::new(icon).size(px(72.)).text_color(gpui_kit::white())),
            )
            .child(
                v_flex()
                    .gap_3()
                    .child(div().text_sm().font_semibold().text_color(MUTED).child(t!("Library")))
                    .child(div().text_size(px(56.)).line_height(px(60.)).font_weight(FontWeight::EXTRA_BOLD).child(title))
                    .child(div().text_color(MUTED).child(meta)),
            )
    }

    /// Songs / Albums / Artists switch of the "Saved" tile (#74).
    fn saved_tabs(&self, tab: LibraryTab, cx: &mut Context<Self>) -> Div {
        h_flex()
            .gap_3()
            .child(pill("tab-songs", t!("Songs"), tab == LibraryTab::Saved, cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Library(LibraryTab::Saved), cx))))
            .child(pill("tab-albums", t!("Albums"), tab == LibraryTab::Albums, cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Library(LibraryTab::Albums), cx))))
            .child(pill("tab-artists", t!("Artists"), tab == LibraryTab::Artists, cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Library(LibraryTab::Artists), cx))))
    }

    /// Tile grid: the "Library" tile (#64, own and saved playlists) or saved albums / artists under "Saved" (#74).
    fn render_collection(&self, tab: LibraryTab, cx: &mut Context<Self>) -> AnyElement {
        let tabs = if tab == LibraryTab::Playlists { h_flex() } else { self.saved_tabs(tab, cx) }
            .when(tab == LibraryTab::Playlists, |el| {
                let app = cx.entity().downgrade();
                // Active sources that bring their own file import
                let imports: Vec<(String, String)> = self.core.active().into_iter().filter_map(|s| s.import_file.map(|i| (s.id, i.label))).collect();
                el.child(div().flex_1()).child(
                    Button::new("pl-plus").primary().rounded(px(999.)).icon(Lucide::Plus).tooltip(t!("New playlist or import")).dropdown_menu(move |menu, _, _| {
                        let a = app.clone();
                        let mut menu = menu.item(PopupMenuItem::new(t!("New playlist")).icon(Lucide::Plus).on_click(move |_, w, cx| {
                            a.update(cx, |this, cx| this.open_new_playlist(w, cx)).ok();
                        }));
                        for (id, label) in imports.clone() {
                            let a = app.clone();
                            menu = menu.item(PopupMenuItem::new(label).icon(Lucide::FileUp).on_click(move |_, w, cx| {
                                a.update(cx, |this, cx| this.open_source_import(&id, w, cx)).ok();
                            }));
                        }
                        menu
                    }),
                )
            });
        let kind = match tab {
            LibraryTab::Albums => RefKind::Album,
            LibraryTab::Artists => RefKind::Artist,
            _ => RefKind::Playlist,
        };
        let mut grid = div().flex().flex_wrap().gap_2().mx(px(-8.));
        let mut n = 0;
        if tab == LibraryTab::Playlists {
            for (ix, p) in self.playlists.iter().enumerate() {
                let id = p.id;
                n += 1;
                grid = grid.child(
                    v_flex()
                        .id(("pl", ix))
                        .w(px(188.))
                        .gap_2()
                        .p_2()
                        .rounded(px(12.))
                        .cursor_pointer()
                        .hover(|s| s.bg(gpui_kit::white().opacity(0.06)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(Page::Playlist(id), cx)))
                        .child(playlist_cover(p, 172., cx))
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(div().truncate().font_semibold().child(p.name.clone()))
                                .child(div().truncate().text_sm().text_color(MUTED).child(t!("{} songs", p.count))),
                        ),
                );
            }
        }
        for (ix, c) in self.saved.iter().filter(|c| c.r#ref.kind == kind).enumerate() {
            n += 1;
            grid = grid.child(self.card_tile(c, ("saved-card", ix), cx));
        }
        let empty = match tab {
            LibraryTab::Albums => t!("No saved albums yet. Album pages have a “Save” button."),
            LibraryTab::Artists => t!("No saved artists yet. Artist pages have a “Save” button."),
            _ => t!("Create one with + or import a playlist from another service."),
        };
        v_flex()
            .gap_8()
            .child(if tab == LibraryTab::Playlists { page_title(t!("Playlists")).into_any_element() } else { self.library_header(false).into_any_element() })
            .child(tabs)
            .child(if n == 0 { self.render_empty(t!("Empty"), empty, cx) } else { grid.into_any_element() })
            .into_any_element()
    }

    fn render_library(&self, tab: LibraryTab, cx: &mut Context<Self>) -> AnyElement {
        if !matches!(tab, LibraryTab::Saved | LibraryTab::History) {
            return self.render_collection(tab, cx);
        }
        let (songs, empty) = if tab == LibraryTab::History { (&self.history, t!("Nothing played yet.")) } else { (&self.favorites, t!("Nothing saved yet. Tap the heart on a song.")) };
        let items: Vec<Item> = songs.iter().cloned().map(Item::Song).collect();
        let all: Rc<Vec<Song>> = Rc::new(songs.clone());
        v_flex()
            .gap_8()
            .child(self.library_header(tab == LibraryTab::History))
            // Tabs right under the header and no empty button row, so nothing moves when switching tabs
            .when(tab == LibraryTab::Saved, |el| el.child(self.saved_tabs(tab, cx)))
            .when(!songs.is_empty(), |el| el.child(
                h_flex()
                    .gap_3()
                    .when(!all.is_empty(), |el| {
                        el.child(
                            Button::new("lib-play")
                                .primary()
                                .large()
                                .rounded(px(999.))
                                .icon(Lucide::Play)
                                .label(t!("Play"))
                                .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(all.clone(), 0, w, cx))),
                        )
                    })
                    .when(tab == LibraryTab::History && !songs.is_empty(), |el| {
                        el.child(div().flex_1()).child(Button::new("hist-clear").ghost().icon(Lucide::Trash).label(t!("Clear history")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_history(cx))))
                    }),
            ))
            .child(if items.is_empty() { self.render_empty(t!("Empty"), empty, cx) } else { self.render_song_list(&items, ("lib", 0), true, cx) })
            .into_any_element()
    }

    /// Dialog: name of a new playlist.
    pub fn open_new_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (input, app) = (self.new_playlist.clone(), cx.entity().downgrade());
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let app = app.clone();
            dialog.title(t!("New playlist")).w(px(440.)).child(Input::new(&input)).footer(
                h_flex().w_full().justify_end().child(Button::new("dlg-create").primary().icon(Lucide::Plus).label(t!("Create")).on_click(move |_, w, cx| {
                    w.close_dialog(cx);
                    app.update(cx, |this, cx| this.create_playlist(w, cx)).ok();
                })),
            )
        });
    }

    /// Dialog: save a song as a file, optionally with the current equalizer and effects.
    pub fn open_download(&mut self, song: Song, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let on = app.upgrade().is_some_and(|a| a.read(cx).dl_fx);
            let (a, b, song) = (app.clone(), app.clone(), song.clone());
            dialog
                .title(t!("Download"))
                .w(px(460.))
                .child(
                    v_flex()
                        .gap_3()
                        .child(div().text_sm().text_color(MUTED).child(t!("Saved as the source delivers it, without re-encoding.")))
                        .child(Switch::new("dl-fx").checked(on).label(t!("Apply current equalizer and effects (FLAC)")).on_change(move |v: &bool, w, cx| {
                            a.update(cx, |this, _| this.dl_fx = *v).ok();
                            w.refresh();
                        })),
                )
                .footer(h_flex().w_full().justify_end().child(Button::new("dl-go").primary().icon(Lucide::Download).label(t!("Download")).on_click(move |_, w, cx| {
                    w.close_dialog(cx);
                    b.update(cx, |this, cx| {
                        let fx = this.dl_fx;
                        this.download(song.clone(), fx, w, cx)
                    })
                    .ok();
                })))
        });
    }

    /// Dialog of a source's own file import: its hint, where to get the file, and the file chooser.
    pub fn open_source_import(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(imp) = self.core.by_id(id).and_then(|s| s.import_file) else { return };
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let a = app.clone();
            let help = imp.help.clone();
            let hint = imp.hint.clone().unwrap_or_else(|| t!("Choose the exported CSV files; each becomes a playlist.").to_string());
            dialog
                .title(imp.label.clone())
                .w(px(520.))
                .child(div().text_sm().text_color(MUTED).child(hint))
                .footer(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .when_some(help, |el, url| el.child(Button::new("src-imp-help").ghost().icon(Lucide::ExternalLink).label(t!("Get the file")).on_click(move |_, _, cx| cx.open_url(&url))))
                        .child(div().flex_1())
                        .child(Button::new("src-imp-file").primary().icon(Lucide::FileUp).label(t!("Choose CSV files")).on_click(move |_, w, cx| {
                            w.close_dialog(cx);
                            a.update(cx, |this, cx| this.import_file(w, cx)).ok();
                        })),
                )
        });
    }

    fn render_playlist(&self, id: i64, cx: &mut Context<Self>) -> AnyElement {
        let Some(p) = self.playlists.iter().find(|p| p.id == id) else {
            return self.render_empty(t!("That didn't work"), t!("This playlist no longer exists."), cx);
        };
        let songs = &self.playlist_songs;
        // Search and order only change the view; “Play” plays what is shown
        let q = muzic_core::matching::norm(self.pl_filter.read(cx).value().as_ref());
        let mut shown: Vec<Song> = songs
            .iter()
            .filter(|s| {
                q.is_empty() || muzic_core::matching::norm(&format!("{} {} {}", s.title, s.subtitle(), s.album.as_ref().map(|a| a.name.as_str()).unwrap_or(""))).contains(&q)
            })
            .cloned()
            .collect();
        let by = |s: &str| s.to_lowercase();
        match self.pl_sort {
            PlSort::Custom => {}
            PlSort::Title => shown.sort_by_key(|s| by(&s.title)),
            PlSort::Artist => shown.sort_by_key(|s| (by(&s.subtitle()), by(&s.title))),
            PlSort::Length => shown.sort_by(|a, b| a.dur.unwrap_or(0.0).total_cmp(&b.dur.unwrap_or(0.0))),
        }
        let items: Vec<Item> = shown.iter().cloned().map(Item::Song).collect();
        let all: Rc<Vec<Song>> = Rc::new(shown);
        let all2 = all.clone();
        let meta = [Some(t!("{} songs", songs.len())), total_minutes(songs)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let origin = p.origin.clone();
        let name = p.name.clone();
        v_flex()
            .gap_8()
            .child(
                h_flex()
                    .gap_8()
                    .items_end()
                    .child(playlist_cover(p, 200., cx))
                    .child(
                        v_flex()
                            .gap_3()
                            .min_w_0()
                            .child(div().text_sm().font_semibold().text_color(MUTED).child(t!("Playlist")))
                            .child(if self.renaming {
                                h_flex()
                                    .gap_2()
                                    .child(div().w(px(360.)).child(Input::new(&self.pl_name)))
                                    .child(Button::new("pl-rename-ok").primary().label(t!("Save")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.rename_playlist(cx))))
                                    .child(Button::new("pl-rename-no").label(t!("Cancel")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.renaming = false;
                                        cx.notify();
                                    })))
                                    .into_any_element()
                            } else {
                                div().text_size(px(56.)).line_height(px(60.)).font_weight(FontWeight::EXTRA_BOLD).line_clamp(2).child(p.name.clone()).into_any_element()
                            })
                            .child(div().text_color(MUTED).child(meta)),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .when(!all.is_empty(), |el| {
                        el.child(
                            Button::new("pl-play")
                                .primary()
                                .large()
                                .rounded(px(999.))
                                .icon(Lucide::Play)
                                .label(t!("Play"))
                                .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(all.clone(), 0, w, cx))),
                        )
                        .child(
                            icon_btn("pl-shuffle", Lucide::Shuffle, 44., false, "Shuffle play", cx)
                                .bg(gpui_kit::white().opacity(0.08))
                                .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_shuffled(all2.clone(), w, cx))),
                        )
                    })
                    // Attribution for imported playlists: link back to the original
                    .when_some(origin, |el, url| {
                        el.child(Button::new("pl-origin").ghost().icon(Lucide::ExternalLink).label(t!("Open original")).on_click(move |_, _, cx| cx.open_url(&url)))
                    })
                    .child(div().flex_1())
                    .child(Button::new("pl-rename").ghost().icon(Lucide::Pencil).label(t!("Rename")).on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.start_rename(name.clone(), w, cx))))
                    .child(Button::new("pl-delete").ghost().icon(Lucide::Trash).label(t!("Delete playlist")).on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.delete_playlist(id, w, cx)))),
            )
            .when(!songs.is_empty(), |el| {
                let mut sorts = h_flex().gap_2();
                for (ix, (sort, label)) in [(PlSort::Custom, "Custom order"), (PlSort::Title, "Title"), (PlSort::Artist, "Artist"), (PlSort::Length, "Length")].into_iter().enumerate() {
                    sorts = sorts.child(pill(("pl-sort", ix), tr(label).to_string(), self.pl_sort == sort, cx).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.pl_sort = sort;
                        cx.notify();
                    })));
                }
                el.child(
                    h_flex()
                        .gap_4()
                        .child(div().w(px(320.)).child(Input::new(&self.pl_filter).cleanable(true).prefix(Icon::new(Lucide::Search).small().text_color(MUTED))))
                        .child(sorts)
                        .child(div().flex_1())
                        .when(self.is_matching(), |el| {
                            el.child(h_flex().gap_2().text_sm().text_color(MUTED).child(Icon::new(Lucide::LoaderCircle).small()).child(t!("Finding the songs in your sources …")))
                        }),
                )
            })
            .child(if songs.is_empty() {
                self.render_empty(t!("Empty"), t!("Add songs with the + next to a song."), cx)
            } else if items.is_empty() {
                self.render_empty(t!("Nothing found"), t!("No song in this playlist matches the search."), cx)
            } else {
                // Dragging only in the stored order and without a search
                let key = if self.pl_sort == PlSort::Custom && q.is_empty() { "pl-custom" } else { "pl" };
                self.render_song_list(&items, (key, 0), true, cx)
            })
            .into_any_element()
    }

    fn render_sources(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let sources = self.sources();
        let mode = self.core.mode();
        let mut list = v_flex().gap_2();
        let n = sources.len();
        for (ix, s) in sources.iter().enumerate() {
            let status = self.core.status(&s.id);
            let (dot, status_text) = match &status {
                Some(SourceStatus::Ok { ms }) => (theme.success, t!("reachable · {} ms", ms)),
                Some(SourceStatus::Failed(e)) => (theme.danger, e.clone()),
                None => (theme.muted_foreground, t!("checking …").into()),
            };
            let (id1, id2, id3, id4, id5) = (s.id.clone(), s.id.clone(), s.id.clone(), s.id.clone(), s.id.clone());
            let drop_id = s.id.clone();
            list = list.child(
                h_flex()
                    .id(("src", ix))
                    .gap_3()
                    .p_3()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary)
                    .on_drag(DraggedSource { id: s.id.clone(), name: s.name.clone().into() }, |d, _, _, cx| cx.new(|_| d.clone()))
                    .drag_over::<DraggedSource>(|st, _, _, cx| st.border_color(cx.theme().primary))
                    .on_drop(cx.listener(move |this, d: &DraggedSource, _, cx| {
                        let to = this.core.rank_of(&drop_id);
                        this.move_source(&d.id, to, cx);
                    }))
                    .child(Icon::new(Lucide::GripVertical).small().text_color(theme.muted_foreground))
                    .child(div().w(px(22.)).text_color(theme.muted_foreground).child(format!("{}.", ix + 1)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(h_flex().gap_2().child(div().font_semibold().truncate().child(s.name.clone())).child(self.badge(&s.short_name(), cx)))
                            .child(div().text_sm().truncate().text_color(theme.muted_foreground).child(s.url.clone()))
                            .child(h_flex().gap_1p5().text_xs().text_color(theme.muted_foreground).child(div().size(px(8.)).rounded_full().bg(dot)).child(status_text)),
                    )
                    .child(Button::new(("up", ix)).ghost().xsmall().icon(Lucide::ArrowUp).disabled(ix == 0).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.move_source(&id1, ix.saturating_sub(1), cx))))
                    .child(Button::new(("down", ix)).ghost().xsmall().icon(Lucide::ArrowDown).disabled(ix + 1 >= n).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.move_source(&id2, ix + 1, cx))))
                    .child(Button::new(("check", ix)).ghost().xsmall().icon(Lucide::RefreshCw).tooltip(t!("Check again")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.check_source(id3.clone(), cx))))
                    .child(Switch::new(("on", ix)).checked(s.enabled).on_change(cx.listener(move |this, on: &bool, _, cx| {
                        let on = *on;
                        this.core.update(&id4, |s| s.enabled = on);
                        cx.notify();
                    })))
                    .child(Button::new(("rm", ix)).ghost().xsmall().icon(Lucide::Trash).tooltip(t!("Remove")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.core.remove(&id5);
                        cx.notify();
                    }))),
            );
        }

        let mut modes = h_flex().gap_2();
        for m in Mode::ALL {
            modes = modes.child(
                Button::new(SharedString::from(format!("mode-{m:?}")))
                    .label(tr(m.label()).to_string())
                    .when(m == mode, |b| b.primary())
                    .when(m != mode, |b| b.outline())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.core.set_mode(m);
                        cx.notify();
                    })),
            );
        }

        let known: Vec<String> = sources.iter().map(|s| s.url.clone()).collect();
        let suggested: Vec<Suggested> = serde_json::from_str::<Vec<Suggested>>(SUGGESTED).unwrap_or_default().into_iter().filter(|s| !known.contains(&s.url)).collect();
        let has_sugg = !suggested.is_empty();
        let mut sugg = v_flex().gap_2();
        for (ix, s) in suggested.into_iter().enumerate() {
            let url = s.url.clone();
            sugg = sugg.child(
                h_flex()
                    .gap_3()
                    .p_3()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .child(v_flex().flex_1().min_w_0().child(div().font_semibold().child(s.name)).child(div().text_sm().text_color(theme.muted_foreground).child(tr(&s.what).to_string())))
                    .child(Button::new(("sugg", ix)).small().icon(Lucide::Plus).label(t!("Add")).on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.add_source_url(url.clone(), String::new(), w, cx)))),
            );
        }

        v_flex()
            .gap_6()
            .max_w(px(860.))
            .child(page_title(t!("Sources")))
            .child(div().text_sm().text_color(theme.muted_foreground).child(t!("MuzicStream doesn't come with music. Each source is hosted by its operator, who is responsible for its content. The order decides which source is preferred – drag or use the arrows to change it.")))
            .child(
                v_flex()
                    .gap_2()
                    .child(div().font_semibold().child(t!("Add source")))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.add_url)))
                            .child(div().w(px(220.)).child(Input::new(&self.add_pw).mask_toggle()))
                            .child(Button::new("add-src").primary().icon(Lucide::Plus).label(t!("Add")).loading(self.adding).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.add_source(w, cx)))),
                    ),
            )
            .child(v_flex().gap_2().child(div().font_semibold().child(t!("How is the source chosen?"))).child(modes))
            .child(if sources.is_empty() { self.render_empty(t!("No sources yet"), t!("Add a source above or pick one of the suggestions."), cx) } else { list.into_any_element() })
            .when(has_sugg, |el| el.child(v_flex().gap_2().child(div().font_semibold().child(t!("Suggestions"))).child(sugg)))
            .into_any_element()
    }

    fn render_account(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let text = |s: String| div().text_sm().text_color(muted).child(s);
        let mut col = v_flex().gap_2().child(section_title(t!("Account")));
        if let Some(a) = self.core.account() {
            col = col
                .child(text(t!("Signed in as {}. Your library is synced with this backend.", a.email)))
                .when_some(self.sync_line(), |el, l| el.child(text(l)));
            if let Some((_, true)) = &self.acct_sent {
                col = col.child(text(t!("We sent a code to {}. Enter it to delete the account and all data stored with it at the backend.", a.email))).child(
                    h_flex()
                        .gap_2()
                        .child(div().w(px(200.)).child(Input::new(&self.acct_code)))
                        .child(Button::new("acct-del-go").danger().label(t!("Delete account")).loading(self.acct_busy).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_code(cx))))
                        .child(Button::new("acct-del-no").label(t!("Cancel")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.acct_sent = None;
                            cx.notify();
                        }))),
                );
            } else {
                col = col.child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("acct-sync").icon(Lucide::RefreshCw).label(t!("Sync now")).loading(self.acct_busy).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.sync_now(cx))))
                        .child(Button::new("acct-out").label(t!("Log out")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.logout(cx))))
                        .child(Button::new("acct-del").label(t!("Delete account")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_delete_account(cx)))),
                );
            }
        } else if self.core.backend().url().is_empty() {
            col = col.child(text(t!("Accounts need a backend (below).").into()));
        } else if self.acct_available == Some(false) {
            col = col.child(text(t!("This backend has no accounts.").into()));
        } else if self.acct_available.is_none() && self.acct_sent.is_none() {
            col = col.child(text(t!("Log in once the backend is reachable.").into()));
        } else if let Some((email, false)) = &self.acct_sent {
            col = col.child(text(t!("We sent a code to {}.", email))).child(
                h_flex()
                    .gap_2()
                    .child(div().w(px(200.)).child(Input::new(&self.acct_code)))
                    .child(Button::new("acct-login").primary().label(t!("Log in")).loading(self.acct_busy).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_code(cx))))
                    .child(Button::new("acct-back").label(t!("Other address")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.acct_sent = None;
                        cx.notify();
                    }))),
            );
        } else {
            col = col.child(text(t!("Favorites, saved pages, playlists and history on all your devices. No password: you get a code by mail.").into())).child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().max_w(px(360.)).child(Input::new(&self.acct_email)))
                    .child(Button::new("acct-send").primary().label(t!("Send code")).loading(self.acct_busy).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_code(cx)))),
            );
        }
        col.when_some(self.acct_msg.clone(), |el, m| el.child(text(m))).into_any_element()
    }

    fn render_my_source(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        v_flex()
            .gap_6()
            .child(page_title(t!("Host sources")))
            .child(div().max_w(px(760.)).text_sm().text_color(theme.muted_foreground).child(t!(
                "Run any source from the repo on this device with one click, without Docker or a terminal. Switched on, it plays in this app; made public, it is reachable from anywhere. You are responsible for the content you share."
            )))
            .child(self.render_repo_sources(cx))
            .into_any_element()
    }

    fn render_queue(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().primary;
        let mut list = v_flex().gap_0p5();
        let start = self.pl.index.unwrap_or(0);
        for (ix, s) in self.pl.queue.iter().enumerate() {
            let current = Some(ix) == self.pl.index;
            if ix < start {
                continue; // already played
            }
            if ix == start + 1 {
                list = list.child(div().px_2().pt_4().pb_1().text_sm().font_semibold().text_color(MUTED).child(t!("Up next")));
            }
            list = list.child(
                h_flex()
                    .id(("q", ix))
                    .group("q-row")
                    .gap_3()
                    .p_2()
                    .rounded(px(10.))
                    .cursor_pointer()
                    .when(current, |el| el.bg(gpui_kit::white().opacity(0.05)))
                    .hover(|st| st.bg(gpui_kit::white().opacity(0.07)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_index(ix, w, cx)))
                    .child(cover(s.thumb.as_deref(), 44., 6., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_sm().font_medium().when(current, |el| el.text_color(accent)).child(s.title.clone()))
                            .child(div().truncate().text_xs().text_color(MUTED).child(s.subtitle())),
                    )
                    .when(!current, |el| {
                        el.child(
                            div()
                                .id(("q-rm", ix))
                                .size(px(26.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .invisible()
                                .group_hover("q-row", |s| s.visible())
                                .text_color(MUTED)
                                .hover(|s| s.bg(HOVER))
                                .child(Icon::new(Lucide::X).small())
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_from_queue(ix, cx)
                                })),
                        )
                    }),
            );
        }
        v_flex()
            .image_cache(retain_all("queue-img"))
            .w(px(320.))
            .h_full()
            .flex_shrink_0()
            .rounded(px(14.))
            .bg(PANEL)
            .overflow_hidden()
            .child(
                h_flex()
                    .px_4()
                    .pt_4()
                    .pb_2()
                    .child(div().flex_1().text_lg().font_bold().child(t!("Queue")))
                    .child(icon_btn("q-close", Lucide::X, 28., false, "Close", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.show_queue = false;
                        cx.notify();
                    }))),
            )
            .child(div().px_2().pb_1().text_sm().font_semibold().text_color(MUTED).px_4().child(t!("Now playing")))
            .child(div().flex_1().min_h_0().px_2().overflow_y_scrollbar().child(if self.pl.queue.is_empty() {
                div().p_4().text_sm().text_color(MUTED).child(t!("Empty")).into_any_element()
            } else {
                list.into_any_element()
            }))
    }

    /// Shuffle, previous, play, next, repeat.
    fn render_controls(&self, big: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let has = self.pl.current().is_some();
        let playing = has && !self.pl.paused;
        let s = if big { 44. } else { 34. };
        let play_size = if big { 72. } else { 42. };
        let repeat_icon = if self.pl.repeat == Repeat::One { Lucide::Repeat1 } else { Lucide::Repeat };
        let repeat_tip = match self.pl.repeat {
            Repeat::Off => "Repeat: off",
            Repeat::All => "Repeat: all",
            Repeat::One => "Repeat: this song",
        };
        let loading = self.pl.loading && has;
        h_flex()
            .gap(px(if big { 28. } else { 14. }))
            .items_center()
            .child(icon_btn(if big { "np-shuffle" } else { "shuffle" }, Lucide::Shuffle, s, self.pl.shuffle, "Shuffle", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_shuffle(cx))))
            .child(icon_btn(if big { "np-prev" } else { "prev" }, Lucide::SkipBack, s + 4., false, "Previous (Ctrl+←)", cx).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.advance(-1, true, w, cx))))
            .child(
                div()
                    .id(if big { "np-play" } else { "play" })
                    .size(px(play_size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .bg(if big { gpui_kit::white() } else { cx.theme().primary })
                    .text_color(if big { BG.into() } else { gpui_kit::white() })
                    .hover(|st| st.opacity(0.9))
                    .when(!has, |el| el.opacity(0.4))
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .child(Icon::new(if loading { Lucide::LoaderCircle } else if playing { Lucide::Pause } else { Lucide::Play }).size(px(play_size * 0.45)))
                    .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.toggle_play(w, cx))),
            )
            .child(icon_btn(if big { "np-next" } else { "next" }, Lucide::SkipForward, s + 4., false, "Next (Ctrl+→)", cx).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.advance(1, true, w, cx))))
            .child(icon_btn(if big { "np-repeat" } else { "repeat" }, repeat_icon, s, self.pl.repeat != Repeat::Off, repeat_tip, cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cycle_repeat(cx))))
    }

    fn render_progress(&self) -> impl IntoElement {
        let has = self.pl.current().is_some();
        let dur = if self.pl.dur > 0.0 { fmt_duration(self.pl.dur) } else { "–:––".into() };
        h_flex()
            .w_full()
            .gap_3()
            .text_xs()
            .text_color(MUTED)
            .child(div().w(px(40.)).text_right().child(fmt_duration(self.pl.pos)))
            .child(div().flex_1().child(Slider::new(&self.seek).disabled(!has)))
            .child(div().w(px(40.)).child(dur))
    }

    /// The current song's source and quality; its menu picks another source.
    fn source_menu(&self, id: &'static str, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (current, name) = self.pl.src.clone()?;
        let song = self.pl.current()?;
        let alts: Vec<(String, String)> = song
            .alts
            .iter()
            .filter_map(|a| self.core.by_id(&a.src))
            .map(|s| {
                let mark = if self.pl.failed.contains(&s.id) { format!(" {}", t!("(error)")) } else { String::new() };
                (s.id.clone(), format!("{}{mark}", s.name))
            })
            .collect();
        let label = if self.pl.quality.is_empty() { name } else { format!("{name} · {}", self.pl.quality) };
        let app = cx.entity().downgrade();
        Some(Button::new(id).ghost().xsmall().icon(Lucide::ChevronDown).label(label).dropdown_menu(move |mut menu, _, _| {
            menu = menu.label(t!("Source for this song"));
            for (src, name) in &alts {
                let (app, src, on) = (app.clone(), src.clone(), *src == current);
                menu = menu.item(PopupMenuItem::new(name.clone()).checked(on).on_click(move |_, w, cx| {
                    if !on {
                        app.update(cx, |this, cx| this.switch_source(src.clone(), w, cx)).ok();
                    }
                }));
            }
            let app = app.clone();
            menu.separator().item(PopupMenuItem::new(t!("Search all sources …")).icon(Lucide::Search).on_click(move |_, w, cx| {
                app.update(cx, |this, cx| this.search_sources(w, cx)).ok();
            }))
        }))
    }

    fn render_player_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let song = self.pl.current().cloned();
        let fav = song.as_ref().is_some_and(|s| self.is_favorite(s));

        let info = match &song {
            Some(s) => {
                let fav_song = s.clone();
                h_flex()
                    .gap_3()
                    .min_w_0()
                    .child(
                        div()
                            .image_cache(retain_all(SharedString::from(format!("bar-{}", s.thumb.as_deref().unwrap_or_default()))))
                            .id("bar-cover")
                            .cursor_pointer()
                            .hover(|st| st.opacity(0.85))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.now_playing = true;
                                cx.notify();
                            }))
                            .child(cover(s.thumb.as_deref(), 56., 8., cx)),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap_0p5()
                            .child(div().truncate().font_semibold().child(s.title.clone()))
                            .child(self.link_line("bar-artist", &s.artists, cx).text_sm().text_color(MUTED)),
                    )
                    .child(
                        icon_btn("bar-fav", Lucide::Heart, 32., fav, if fav { "Remove from Saved" } else { "Save" }, cx)
                            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.toggle_favorite(&fav_song, w, cx))),
                    )
                    .child(self.playlist_menu(s, usize::MAX, false, cx))
                    .into_any_element()
            }
            None => div().text_sm().text_color(MUTED).child(self.player_error.clone().unwrap_or_else(|| t!("Nothing selected").into())).into_any_element(),
        };

        let vol_icon = if self.pl.volume < 1.0 {
            Lucide::VolumeX
        } else if self.pl.volume < 50.0 {
            Lucide::Volume1
        } else {
            Lucide::Volume2
        };
        h_flex()
            .h(px(88.))
            .px_4()
            .gap_6()
            .flex_shrink_0()
            .bg(BG)
            .child(div().w(px(320.)).min_w_0().child(info))
            .child(v_flex().flex_1().gap_1().items_center().child(self.render_controls(false, cx)).child(div().w_full().max_w(px(620.)).child(self.render_progress())))
            .child(v_flex().w(px(320.)).items_end().justify_center().gap_1().children(self.source_menu("bar-src", cx)).child(
                h_flex()
                    .gap_1()
                    .justify_end()
                    .child(icon_btn("fx-open", Lucide::SlidersVertical, 34., self.fx.marked(), "Equalizer & effects", cx).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open_fx(w, cx))))
                    .child(icon_btn("queue-toggle", Lucide::ListMusic, 34., self.show_queue, "Queue", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.show_queue = !this.show_queue;
                        cx.notify();
                    })))
                    .child(Icon::new(vol_icon).small().text_color(MUTED).ml_1())
                    .child(div().w(px(96.)).child(Slider::new(&self.volume)))
                    .child(
                        icon_btn("np-open", Lucide::Maximize2, 34., false, "Now playing", cx)
                            .when(song.is_none(), |el| el.opacity(0.35))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if this.pl.current().is_some() {
                                    this.now_playing = true;
                                    cx.notify();
                                }
                            })),
                    ),
            ))
    }

    /// Full-screen “Now playing”: big cover, controls, up next.
    fn render_now_playing(&self, tint: Hsla, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = window.viewport_size();
        let Some(song) = self.pl.current().cloned() else { return div().into_any_element() };
        let fav = self.is_favorite(&song);
        let fav_song = song.clone();
        let dark = hsla(tint.h, tint.s, tint.l * 0.55, 1.);
        let start = self.pl.index.unwrap_or(0);
        let upcoming: Vec<(usize, Song)> = self.pl.queue.iter().cloned().enumerate().skip(start + 1).take(30).collect();
        // Cover as big as possible while title and controls still fit the window
        let art = (view.height.as_f32() - 400.).clamp(220., 520.);
        // While lyrics load the player sits centred, then slides aside for them
        const GAP: f32 = 72.;
        let side_w = (view.width.as_f32() - 3. * GAP - art).max(240.);
        let loading = self.np_lyrics && matches!(self.lyrics, Load::Idle | Load::Loading);
        let (slide, last) = self.np_slide.get();
        let now = std::time::Instant::now();
        let step = (now - last).as_secs_f32().min(0.1) / 0.55;
        let slide = if loading { (slide - step).max(0.) } else { (slide + step).min(1.) };
        self.np_slide.set((slide, now));
        if slide > 0. && slide < 1. {
            window.request_animation_frame();
        }
        let eased = slide * slide * (3. - 2. * slide);

        let left = v_flex()
            .w(px(art))
            .flex_shrink_0()
            .gap_6()
            .child(cover(song.thumb.as_deref(), art, 18., cx).shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.55),
                offset: point(px(0.), px(24.)),
                blur_radius: px(60.),
                spread_radius: px(0.),
                inset: false,
            }]))
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().truncate().text_size(px(28.)).font_weight(FontWeight::BOLD).child(song.title.clone()))
                            .child(self.link_line("np-artist", &song.artists, cx).text_lg().text_color(gpui_kit::white().opacity(0.7)))
                            .when_some(song.album.clone(), |el, a| el.child(self.link_line("np-album", std::slice::from_ref(&a), cx).text_color(gpui_kit::white().opacity(0.5)))),
                    )
                    .child(
                        icon_btn("np-fav", Lucide::Heart, 44., fav, if fav { "Remove from Saved" } else { "Save" }, cx)
                            .bg(gpui_kit::white().opacity(0.1))
                            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.toggle_favorite(&fav_song, w, cx))),
                    )
                    .child(self.playlist_menu(&song, usize::MAX - 1, false, cx)),
            )
            .child(self.render_progress())
            .child(h_flex().justify_center().child(self.render_controls(true, cx)))
            .child(h_flex().justify_center().children(self.source_menu("np-src", cx)));

        let mut next = v_flex().gap_1();
        for (ix, s) in upcoming {
            next = next.child(
                h_flex()
                    .id(("np-q", ix))
                    .gap_4()
                    .p_2()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .hover(|st| st.bg(gpui_kit::white().opacity(0.08)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_index(ix, w, cx)))
                    .child(cover(s.thumb.as_deref(), 52., 8., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_lg().font_semibold().child(s.title.clone()))
                            .child(div().truncate().text_color(gpui_kit::white().opacity(0.6)).child(s.subtitle())),
                    )
                    .child(div().text_sm().text_color(gpui_kit::white().opacity(0.5)).child(s.duration_text().unwrap_or_default())),
            );
        }
        let tab = |id: &'static str, label: &'static str, on: bool, lyrics: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .px_4()
                .py_1p5()
                .rounded_full()
                .cursor_pointer()
                .text_sm()
                .font_semibold()
                .when(on, |el| el.bg(gpui_kit::white().opacity(0.16)).text_color(gpui_kit::white()))
                .when(!on, |el| el.text_color(gpui_kit::white().opacity(0.6)).hover(|s| s.text_color(gpui_kit::white())))
                .child(tr(label).to_string())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_np_lyrics(lyrics, cx)))
        };
        let right = v_flex()
            .w(px(side_w))
            .flex_shrink_0()
            .h_full()
            .gap_3()
            // Tabs sit on the right, so they stay usable while the lyrics load and the column is still closed
            .child(h_flex().justify_end().gap_2().child(tab("np-tab-q", "Up next", !self.np_lyrics, false, cx)).child(tab("np-tab-l", "Lyrics", self.np_lyrics, true, cx)))
            .child(if self.np_lyrics {
                v_flex().flex_1().min_h_0().opacity(eased).child(lyrics_view(&self.lyrics, self.pos_ms(), &self.lyrics_scroll, &self.lyrics_glide, window, cx)).into_any_element()
            } else {
                div()
                    .id("np-next-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(if self.pl.queue.len() <= start + 1 {
                        div().text_color(gpui_kit::white().opacity(0.5)).child(t!("After this the queue is empty.")).into_any_element()
                    } else {
                        next.into_any_element()
                    })
                    .into_any_element()
            });

        div()
            .image_cache(retain_all("np-img"))
            .flex_1()
            .min_h_0()
            .relative()
            .bg(linear_gradient(160., linear_color_stop(dark, 0.), linear_color_stop(BG, 1.)))
            .child(
                h_flex()
                    .size_full()
                    .px(px(GAP))
                    .py_10()
                    .items_center()
                    .child(div().flex_1())
                    .child(left)
                    .child(div().flex_1())
                    // Opens from the right edge; its content stays anchored there (negative margin) while it grows
                    .child(
                        h_flex()
                            .w(px((GAP + side_w) * eased))
                            .flex_shrink_0()
                            .h_full()
                            .child(div().w(px(GAP)).ml(px((GAP + side_w) * (eased - 1.))).flex_shrink_0())
                            .child(right),
                    ),
            )
            .into_any_element()
    }
}

/// What the lyrics need from the player around them.
pub trait LyricsHost: Sized + 'static {
    fn seek_ms(&mut self, ms: f64);
    fn next_lyrics(&mut self, cx: &mut Context<Self>);
}

impl LyricsHost for MuzicApp {
    fn seek_ms(&mut self, ms: f64) {
        MuzicApp::seek_ms(self, ms)
    }
    fn next_lyrics(&mut self, cx: &mut Context<Self>) {
        MuzicApp::next_lyrics(self, cx)
    }
}

/// Lyrics auto-scroll: offset last set, when the user last scrolled, last frame.
type Glide = std::cell::Cell<(f32, Option<std::time::Instant>, std::time::Instant)>;

/// Lyrics beside “Now playing” (#31): the current line (and word) lights up, a click seeks there.
pub fn lyrics_view<V: LyricsHost>(lyrics: &Load<Option<muzic_core::api::Lyrics>>, ms: f64, scroll: &ScrollHandle, glide: &Glide, window: &mut Window, cx: &mut Context<V>) -> AnyElement {
    let msg = |text: String| div().flex_1().pt_10().text_lg().text_color(gpui_kit::white().opacity(0.6)).child(text).into_any_element();
    let l = match lyrics {
        Load::Ready(Some(l)) => l,
        Load::Ready(None) => return msg(t!("No lyrics available").into()),
        Load::Failed(e) => return msg(crate::i18n::tr(e).to_string()),
        Load::Idle | Load::Loading => return msg(t!("Loading lyrics …").into()),
    };
    let foot = h_flex()
        .gap_2()
        .pt_6()
        .text_xs()
        .text_color(gpui_kit::white().opacity(0.5))
        .child(t!("Lyrics: {}", l.provider))
        .when(l.candidates > 1, |el| {
            el.child("·").child(
                div()
                    .id("lyr-next")
                    .cursor_pointer()
                    .underline()
                    .hover(|s| s.text_color(gpui_kit::white()))
                    .child(t!("Wrong lyrics? Show other ones"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.next_lyrics(cx))),
            )
        });
    let mut col = v_flex().id("np-lyrics").flex_1().min_h_0().overflow_y_scroll().track_scroll(scroll);
    if l.sync == "none" || l.lines.is_empty() {
        for (i, line) in l.plain.as_deref().unwrap_or("").lines().enumerate() {
            col = col.child(div().id(("lyr-p", i)).min_h(px(12.)).text_xl().font_semibold().text_color(gpui_kit::white().opacity(0.85)).child(line.to_string()));
        }
        return col.child(foot).into_any_element();
    }
    let active = l.lines.iter().rposition(|x| x.t <= ms + 150.0);
    glide_lyrics(scroll, glide, active, window);
    // Opacities fade smoothly, worked out from the position alone: upcoming 38 %, current 100 %, past 55 %
    let fade = |x: f64, len: f64| {
        let f = (x / len.max(1.0)).clamp(0.0, 1.0) as f32;
        f * f * (3. - 2. * f)
    };
    let m = ms + 150.0;
    for (i, line) in l.lines.iter().enumerate() {
        let on = Some(i) == active;
        let next = l.lines.get(i + 1).map_or(f64::INFINITY, |n| n.t);
        let op = if m < line.t {
            0.38
        } else if m < next {
            0.38 + 0.62 * fade(m - line.t, 350.0)
        } else {
            1. - 0.45 * fade(m - next, 350.0)
        };
        let t = line.t;
        let mut p = h_flex()
            .id(("lyr", i))
            .flex_wrap()
            .py_2()
            .cursor_pointer()
            .text_size(px(38.))
            .line_height(px(48.))
            .font_weight(FontWeight::BOLD)
            .text_color(gpui_kit::white().opacity(op))
            .hover(|s| s.text_color(gpui_kit::white().opacity(0.75)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.seek_ms(t)));
        if !line.words.is_empty() {
            // Word sync: each word lights up as a whole, fading in for as long as it is sung
            for (k, w) in line.words.iter().enumerate() {
                let until = line.words.get(k + 1).map(|x| x.t).or(w.end).unwrap_or(w.t + 300.0);
                let wop = 0.38 + 0.62 * fade(ms - w.t, until - w.t);
                p = p.child(div().whitespace_nowrap().when(on, |el| el.text_color(gpui_kit::white().opacity(wop))).child(w.text.clone()));
            }
        } else {
            // One child per word, so long lines wrap instead of being cut off
            let text = if line.text.trim().is_empty() { "♪" } else { line.text.as_str() };
            for word in text.split_inclusive(' ') {
                p = p.child(div().whitespace_nowrap().child(word.to_string()));
            }
        }
        col = col.child(p);
    }
    col.child(foot).into_any_element()
}

/// Glides the lyrics so the current line sits in the upper third; pauses for a moment after the user scrolls.
fn glide_lyrics(scroll: &ScrollHandle, glide: &Glide, active: Option<usize>, window: &mut Window) {
    let (last, user_at, frame) = glide.get();
    let now = std::time::Instant::now();
    let dt = (now - frame).as_secs_f32().min(0.1);
    let mut y = scroll.offset().y.as_f32();
    let user_at = if (y - last).abs() > 1. { Some(now) } else { user_at };
    let resting = user_at.is_some_and(|t| now - t < std::time::Duration::from_secs(3));
    if let (Some(item), false) = (active.and_then(|a| scroll.bounds_for_item(a)), resting) {
        let view = scroll.bounds();
        // Child bounds are unscrolled, so this is independent of the current offset
        let target = (view.top() - item.top()).as_f32() + view.size.height.as_f32() * 0.3;
        let target = target.clamp(-scroll.max_offset().y.as_f32(), 0.);
        y += (target - y) * (1. - (-dt * 7.).exp());
        if (target - y).abs() < 0.5 {
            y = target;
        } else {
            window.request_animation_frame();
        }
        scroll.set_offset(point(px(0.), px(y)));
    }
    glide.set((y, user_at, now));
}

impl MuzicApp {
    /// Equalizer and effects (#66), as in Riff: presets, 10 bands, effects.
    pub fn open_fx(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let Some(this) = app.upgrade() else { return dialog };
            let me = this.read(cx);
            let (fx, ui) = (me.fx.clone(), &me.fx_ui);
            let muted = cx.theme().muted_foreground;
            let label = |text: String| div().text_xs().text_color(muted).child(text);
            // Preset menu
            let presets = fx.presets();
            let a = app.clone();
            let preset_btn = Button::new("fx-preset")
                .icon(Lucide::ChevronDown)
                .label(if fx.preset.is_empty() { t!("Custom").to_string() } else { tr(&fx.preset).to_string() })
                .dropdown_menu(move |mut menu, _, _| {
                    for (name, _) in &presets {
                        let (a, n) = (a.clone(), name.clone());
                        menu = menu.item(PopupMenuItem::new(tr(name).to_string()).on_click(move |_, w, cx| {
                            a.update(cx, |this, cx| {
                                this.fx.apply_preset(&n);
                                this.sync_fx_ui(w, cx);
                            })
                            .ok();
                        }));
                    }
                    menu
                });
            let mut bands = h_flex().gap_3().justify_between().py_2();
            for (i, hz) in muzic_core::fx::BANDS.iter().enumerate() {
                let name = if *hz >= 1000 { format!("{}k", hz / 1000) } else { hz.to_string() };
                bands = bands.child(
                    v_flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_xs().child(if fx.eq[i].fract() == 0.0 { format!("{:+.0}", fx.eq[i]) } else { format!("{:+.1}", fx.eq[i]) }))
                        .child(div().h(px(150.)).child(Slider::new(&ui.bands[i]).vertical()))
                        .child(label(name)),
                );
            }
            let knob = |name: String, s: &Entity<SliderState>, value: String| {
                v_flex().gap_1().child(h_flex().justify_between().child(label(name)).child(div().text_xs().child(value))).child(Slider::new(s))
            };
            let (b, c, d, e) = (app.clone(), app.clone(), app.clone(), app.clone());
            let name_input = ui.preset_name.clone();
            let own = fx.custom.iter().any(|(n, _)| *n == fx.preset);
            dialog
                .title(t!("Equalizer & effects"))
                .w(px(640.))
                .child(
                    v_flex()
                        .gap_4()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(preset_btn)
                                .when(own, |el| {
                                    el.child(Button::new("fx-del").ghost().icon(Lucide::Trash).tooltip(t!("Delete preset")).on_click(move |_, w, cx| {
                                        b.update(cx, |this, cx| {
                                            let n = this.fx.preset.clone();
                                            this.fx.delete_preset(&n);
                                            this.apply_fx(true, cx);
                                            this.core.store().touch();
                                            w.refresh();
                                        })
                                        .ok();
                                    }))
                                })
                                .child(div().flex_1())
                                .child(div().w(px(170.)).child(Input::new(&name_input)))
                                .child(Button::new("fx-save").icon(Lucide::Plus).label(t!("Save as preset")).on_click(move |_, w, cx| {
                                    c.update(cx, |this, cx| {
                                        let n = this.fx_ui.preset_name.read(cx).value().to_string();
                                        this.fx.save_preset(&n);
                                        this.fx_ui.preset_name.update(cx, |s, cx| s.set_value("", w, cx));
                                        this.apply_fx(true, cx);
                                        this.core.store().touch();
                                    })
                                    .ok();
                                })),
                        )
                        .child(bands)
                        .child(
                            div()
                                .grid()
                                .grid_cols(2)
                                .gap_x_6()
                                .gap_y_3()
                                .child(knob(t!("Speed").into(), &ui.speed, format!("{:.2}×", fx.speed)))
                                .child(knob(t!("Pitch").into(), &ui.pitch, format!("{:+.0}", fx.pitch)))
                                .child(knob(t!("Reverb").into(), &ui.reverb, format!("{:.0} %", fx.reverb)))
                                .child(knob(t!("Echo").into(), &ui.echo, format!("{:.0} %", fx.echo)))
                                .child(knob(t!("Distortion").into(), &ui.distortion, format!("{:.0} %", fx.distortion)))
                                .child(knob(t!("Crossfade").into(), &ui.crossfade, if fx.crossfade > 0.0 { format!("{:.0} s", fx.crossfade) } else { t!("Off").to_string() })),
                        )
                        .child(knob(t!("Volume").into(), &me.volume, format!("{:.0} %", me.pl.volume)))
                        .child(
                            h_flex()
                                .gap_6()
                                .child(Switch::new("fx-boost").checked(me.boost).label(t!("Up to 1000 %")).on_change({
                                    let a = app.clone();
                                    move |on: &bool, w, cx| {
                                        a.update(cx, |this, cx| this.set_boost(*on, w, cx)).ok();
                                    }
                                }))
                                .child(Switch::new("fx-norm").checked(fx.normalize).label(t!("Normalize volume")).on_change(move |on: &bool, _, cx| {
                                    d.update(cx, |this, cx| {
                                        this.fx.normalize = *on;
                                        this.apply_fx(true, cx);
                                    })
                                    .ok();
                                }))
                                .child(Switch::new("fx-mono").checked(fx.mono).label(t!("Mono")).on_change(move |on: &bool, _, cx| {
                                    e.update(cx, |this, cx| {
                                        this.fx.mono = *on;
                                        this.apply_fx(true, cx);
                                    })
                                    .ok();
                                })),
                        ),
                )
                .footer({
                    let f = app.clone();
                    h_flex().w_full().justify_end().child(Button::new("fx-reset").ghost().label(t!("Reset")).on_click(move |_, w, cx| {
                        f.update(cx, |this, cx| {
                            this.fx = muzic_core::fx::AudioFx { custom: std::mem::take(&mut this.fx.custom), ..Default::default() };
                            this.sync_fx_ui(w, cx);
                        })
                        .ok();
                    }))
                })
        });
    }
}

/// THIRD-PARTY.txt from the installer: next to the executable, in Resources (macOS) or lib/muzic (Linux).
fn third_party_file() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.to_path_buf(), dir.join("../Resources"), dir.join("../lib/muzic")].into_iter().map(|d| d.join("THIRD-PARTY.txt")).find(|p| p.is_file())
}
