//! Darstellung: Titelleiste, Seitenleiste, Seiten, Player-Leiste, Warteschlange,
//! Vollbild „Läuft gerade“. Stil: fast schwarzer Rahmen, abgerundete Inhaltsfläche,
//! Farbschimmer aus dem Cover.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, StyledExt, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use muzic_core::model::fmt_duration;
use muzic_core::{Card, Item, Layout, Mode, RefKind, Section, Song, SourceStatus};
use muzic_host::Tunnel;

use crate::state::*;

// ---------- Farben ----------

const fn hex(h: u32) -> Rgba {
    Rgba { r: ((h >> 16) & 0xff) as f32 / 255.0, g: ((h >> 8) & 0xff) as f32 / 255.0, b: (h & 0xff) as f32 / 255.0, a: 1.0 }
}
/// Fensterrahmen, Seitenleiste, Player-Leiste
pub const BG: Rgba = hex(0x09090b);
/// Inhaltsfläche
pub const PANEL: Rgba = hex(0x131316);
/// Karten, Eingabefelder
pub const RAISED: Rgba = hex(0x1c1c21);
pub const HOVER: Rgba = hex(0x222228);
pub const ACTIVE: Rgba = hex(0x2a2a31);
pub const MUTED: Rgba = hex(0x8d8d98);

/// Vorgeschlagene Quellen (gleiche Liste wie in der Web-App).
const SUGGESTED: &str = include_str!("../../../../web/suggested-sources.json");

#[derive(serde::Deserialize)]
struct Suggested {
    url: String,
    name: String,
    what: String,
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

fn cover(url: Option<&str>, size: f32, radius: f32, cx: &App) -> Div {
    let base = div().size(px(size)).flex_shrink_0().rounded(px(radius)).bg(cx.theme().muted).overflow_hidden();
    match url {
        // GPUI beschneidet Kinder nur rechteckig: die Rundung muss am Bild selbst sitzen
        Some(u) => base.child(img(SharedString::from(u.to_string())).size_full().rounded(px(radius)).object_fit(ObjectFit::Cover).with_fallback(|| div().into_any_element())),
        None => base.flex().items_center().justify_center().child(Icon::new(Lucide::Music).text_color(cx.theme().muted_foreground)),
    }
}

/// Rundes Symbol ohne Rahmen (Player, Titelleiste).
fn icon_btn(id: impl Into<ElementId>, icon: Lucide, size: f32, active: bool, tip: &'static str, cx: &App) -> Stateful<Div> {
    let fg = cx.theme().foreground;
    let accent = cx.theme().primary;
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
        // In der Titelleiste soll ein Klick nicht das Fenster verschieben:
        // occlude() verdeckt unter Windows den Zieh-Bereich (HTCAPTION) darunter
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        .child(Icon::new(icon).size(px(size * 0.5)))
}

fn page_title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(40.)).line_height(px(48.)).font_weight(FontWeight::EXTRA_BOLD).child(text.into())
}

fn section_title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(22.)).font_weight(FontWeight::BOLD).child(text.into())
}

/// Pillenförmiger Umschalter (Tabs, Modus).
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

/// Weicher Farbverlauf von oben, aus der Grundfarbe des Covers.
fn glow(tint: Hsla, height: f32) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h(px(height))
        .bg(linear_gradient(180., linear_color_stop(tint.opacity(0.55), 0.), linear_color_stop(tint.opacity(0.), 1.)))
}

fn total_minutes(songs: &[Song]) -> Option<String> {
    let secs: f64 = songs.iter().filter_map(|s| s.dur).sum();
    if secs <= 0.0 {
        return None;
    }
    let m = (secs / 60.0).round() as u64;
    Some(if m >= 60 { format!("{} Std. {} Min.", m / 60, m % 60) } else { format!("{m} Min.") })
}

impl Render for MuzicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Grundfarben: aktueller Song und (auf Album-/Künstlerseiten) das Seiten-Cover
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

        let body = if self.now_playing && self.pl.current().is_some() {
            self.render_now_playing(song_tint.unwrap_or(fallback), window.viewport_size().height.as_f32(), cx).into_any_element()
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
                                        .child(div().relative().px_8().pt_8().pb_12().child(self.render_page(window, cx))),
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
            .key_context("Muzic")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PlayPause, w, cx| this.toggle_play(w, cx)))
            .on_action(cx.listener(|this, _: &NextTrack, w, cx| this.advance(1, true, w, cx)))
            .on_action(cx.listener(|this, _: &PrevTrack, w, cx| this.advance(-1, true, w, cx)))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.go_back(cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go_forward(cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, w, cx| this.search.update(cx, |s, cx| s.focus(w, cx))))
            .child(self.render_title_bar(song_tint.unwrap_or(fallback), cx))
            .child(body)
    }
}

impl MuzicApp {
    fn render_title_bar(&self, tint: Hsla, cx: &mut Context<Self>) -> impl IntoElement {
        let np = self.now_playing && self.pl.current().is_some();
        // In „Läuft gerade“ beginnt der Farbverlauf schon in der Titelleiste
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
                                el.child(icon_btn("np-close", Lucide::ChevronDown, 32., false, "Schließen (Esc)", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.now_playing = false;
                                    cx.notify();
                                })))
                            })
                            .when(!np, |el| {
                                el.child(div().w(px(46.)).flex().justify_center().child(Icon::new(Lucide::AudioLines).size(px(22.)).text_color(cx.theme().primary)))
                                    .child(
                                        icon_btn("back", Lucide::ChevronLeft, 32., false, "Zurück (Alt+←)", cx)
                                            .when(self.back.is_empty(), |el| el.opacity(0.35))
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_back(cx))),
                                    )
                                    .child(
                                        icon_btn("forward", Lucide::ChevronRight, 32., false, "Vor (Alt+→)", cx)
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
                .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                .child(Icon::new(icon).size(px(22.)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(page.clone(), cx)))
        };
        // Farbige Kacheln für die Bibliothek
        let tile = |id: &'static str, icon: Lucide, label: &'static str, from: u32, to: u32, tab: LibraryTab, active: bool, cx: &mut Context<Self>| {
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
                .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
                .child(Icon::new(icon).size(px(22.)).text_color(gpui_kit::white()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(Page::Library(tab), cx)))
        };
        let page = &self.page;
        v_flex()
            .w(px(56.))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pb_2()
            .child(item("nav-home", Lucide::House, "Start", Page::Home, *page == Page::Home, cx))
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
                    .tooltip(|w, cx| Tooltip::new("Suchen (Strg+K)").build(w, cx))
                    .child(Icon::new(Lucide::Search).size(px(22.)))
                    .on_click(cx.listener(|this, _: &ClickEvent, w, cx| {
                        this.now_playing = false;
                        this.search.update(cx, |s, cx| s.focus(w, cx));
                        cx.notify();
                    })),
            )
            .child(item("nav-src", Lucide::Globe, "Quellen", Page::Sources, *page == Page::Sources, cx))
            .child(item("nav-host", Lucide::Server, "Meine Quelle", Page::MySource, *page == Page::MySource, cx))
            .child(div().w(px(28.)).h(px(1.)).my_1().bg(ACTIVE))
            .child(tile("nav-saved", Lucide::Heart, "Gespeichert", 0x4f46e5, 0x9333ea, LibraryTab::Saved, *page == Page::Library(LibraryTab::Saved), cx))
            .child(tile("nav-hist", Lucide::Clock, "Zuletzt gehört", 0xc2410c, 0x7c2d12, LibraryTab::History, *page == Page::Library(LibraryTab::History), cx))
            .child(div().flex_1())
            .child(item("nav-about", Lucide::Info, "Über Muzic", Page::About, *page == Page::About, cx))
    }

    fn render_about(&self, cx: &mut Context<Self>) -> AnyElement {
        // Eingebaute Komponenten und ihre Lizenzen (vollständige Liste: THIRD-PARTY im Installer).
        const PARTS: &[(&str, &str, &str)] = &[
            ("GPUI", "Apache-2.0", "UI-Framework von Zed Industries"),
            ("gpui-component", "Apache-2.0", "UI-Bausteine von Longbridge"),
            ("Lucide", "ISC", "Symbole"),
            ("libmpv", "LGPL-2.1+", "Wiedergabe, dynamisch geladen und austauschbar"),
            ("cloudflared", "Apache-2.0", "Quick Tunnel für „Meine Quelle“"),
            ("Deno", "MIT", "Laufzeit für die Quellen aus dem Repo, eigener Prozess"),
            ("yt-dlp", "Unlicense", "Audio-Adressen für YouTube Music, eigener Prozess"),
            ("bgutil-ytdlp-pot-provider", "GPL-3.0", "PO-Token für yt-dlp, eigener Prozess"),
            ("SQLite", "Public Domain", "Speicher"),
            ("Tokio, reqwest, axum", "MIT", "Netzwerk und eingebauter Server"),
            ("image", "MIT / Apache-2.0", "Cover-Farben"),
            ("lofty", "MIT / Apache-2.0", "Musik-Tags lesen"),
            ("souvlaki", "MIT", "Medientasten und Now-Playing"),
            ("tray-icon", "MIT / Apache-2.0", "Tray-Symbol"),
        ];
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        v_flex()
            .gap_4()
            .max_w(px(760.))
            .child(page_title("Über Muzic"))
            .child(div().text_color(muted).child(format!("Version {} · MIT-Lizenz · github.com/eierman324/Muzic", env!("CARGO_PKG_VERSION"))))
            .child(section_title("Verwendete Open-Source-Software").pt_4())
            .child(v_flex().children(PARTS.iter().map(|(name, license, what)| {
                h_flex()
                    .py_2p5()
                    .gap_3()
                    .border_b_1()
                    .border_color(border)
                    .child(div().w(px(200.)).font_semibold().child(*name))
                    .child(div().w(px(130.)).text_sm().child(*license))
                    .child(div().flex_1().text_sm().text_color(muted).child(*what))
            })))
            .into_any_element()
    }

    fn render_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.page {
            Page::Home => v_flex()
                .gap_8()
                .child(page_title("Für dich"))
                .child(self.render_load(&self.home, |this, s, cx| this.render_sections(s, "home", true, cx), cx))
                .into_any_element(),
            Page::Search(q) => v_flex()
                .gap_8()
                .child(page_title(format!("„{q}“")))
                .child(self.render_load(&self.search_res, |this, s, cx| this.render_sections(s, "search", true, cx), cx))
                .into_any_element(),
            Page::Browse(_) => self.render_load(&self.browse, |this, p, cx| this.render_browse(p, cx), cx),
            Page::Library(tab) => self.render_library(*tab, cx),
            Page::Sources => self.render_sources(cx),
            Page::MySource => self.render_my_source(window, cx),
            Page::About => self.render_about(cx),
        }
    }

    fn render_load<T>(&self, load: &Load<T>, f: impl FnOnce(&Self, &T, &mut Context<Self>) -> AnyElement, cx: &mut Context<Self>) -> AnyElement {
        match load {
            Load::Idle | Load::Loading => h_flex().gap_2().py_8().text_color(cx.theme().muted_foreground).child(Icon::new(Lucide::LoaderCircle)).child("Lädt …").into_any_element(),
            Load::Failed(e) => self.render_empty("Das hat nicht geklappt", e, cx),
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
                    .child(div().text_size(px(26.)).font_bold().child("Willkommen bei Muzic"))
                    .child(div().text_color(cx.theme().muted_foreground).child("Muzic bringt keine eigene Musik mit. Füge eine Quelle hinzu oder hoste deine eigene Musik."))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("go-src").primary().rounded(px(999.)).label("Quellen hinzufügen").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Sources, cx))))
                            .child(Button::new("go-host").rounded(px(999.)).label("Eigene Musik hosten").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::MySource, cx)))),
                    )
                    .into_any_element()
            } else {
                self.render_empty("Nichts gefunden", "Keine aktive Quelle hatte etwas dazu.", cx)
            };
        }
        let mut col = v_flex().gap_10();
        for (si, sec) in sections.iter().enumerate() {
            let mut head = h_flex().gap_2().items_center().child(section_title(sec.title.clone()));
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

    fn render_song_list(&self, items: &[Item], key: (&'static str, usize), covers: bool, cx: &mut Context<Self>) -> AnyElement {
        let songs = songs_of(items);
        let current = self.pl.current().map(|s| s.key.clone());
        // Auf Start- und Suchseite nur die ersten Songs, Rest auf Wunsch
        const SHORT: usize = 8;
        let id = format!("{}-{}", key.0, key.1);
        let short = matches!(key.0, "home" | "search") && songs.len() > SHORT + 2 && !self.expanded.contains(&id);
        let mut list = v_flex();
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
                    .child(format!("Alle anzeigen ({more} weitere)"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.expanded.insert(id.clone());
                        cx.notify();
                    })),
            );
        }
        list.into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_song_row(&self, song: &Song, ix: usize, list: Rc<Vec<Song>>, playing: bool, key: (&'static str, usize), covers: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().primary;
        let fav = self.is_favorite(song);
        let fav_song = song.clone();
        let q_song = song.clone();
        let available = self.core.availability(song) != Some(false);
        let badges: Vec<String> = song.alts.iter().filter_map(|a| self.core.by_id(&a.src)).map(|s| s.short_name()).collect();
        const G: &str = "song-row";
        // Nummer; beim Überfahren ein Play-Symbol, beim aktuellen Song Wellen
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
            .h(px(if covers { 58. } else { 52. }))
            .gap_4()
            .px_3()
            .rounded(px(10.))
            .cursor_pointer()
            .when(!available, |el| el.opacity(0.45))
            .when(playing, |el| el.bg(gpui_kit::white().opacity(0.05)))
            .hover(|s| s.bg(gpui_kit::white().opacity(0.07)))
            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(list.clone(), ix, w, cx)))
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
                    .child(div().truncate().text_sm().text_color(MUTED).child(song.subtitle())),
            )
            .when(covers, |el| el.child(div().w(px(220.)).truncate().text_sm().text_color(MUTED).child(song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default())))
            .child(h_flex().gap_1().children(badges.into_iter().take(3).map(|b| self.badge(&b, cx))))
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
                    .tooltip(move |w, cx| Tooltip::new(if fav { "Aus Gespeichert entfernen" } else { "Speichern" }).build(w, cx))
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
                    .tooltip(|w, cx| Tooltip::new("Als Nächstes spielen").build(w, cx))
                    .child(Icon::new(Lucide::ListPlus).small())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.enqueue(q_song.clone(), cx)
                    })),
            )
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
                            .child(div().truncate().text_sm().text_color(MUTED).child(if c.subtitle.is_empty() { c.label().to_string() } else { c.subtitle.clone() })),
                    ),
            );
        }
        // Gemischte Sektionen: Songs zusätzlich als Liste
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
        // Infozeile: Untertitel der Quelle, sonst selbst gezählt
        let mut meta: Vec<String> = Vec::new();
        if !h.subtitle.is_empty() && h.subtitle != artists {
            meta.push(h.subtitle.replace(" • ", " · "));
        } else if !all.is_empty() && !is_artist {
            meta.push(format!("{} Songs", all.len()));
            if let Some(t) = total_minutes(&all) {
                meta.push(t);
            }
        }
        let kind = match page.kind {
            RefKind::Album => "Album",
            RefKind::Artist => "Künstler",
            RefKind::Playlist => "Playlist",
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
                            .when(!artists.is_empty(), |el| el.child(div().font_semibold().text_color(gpui_kit::white()).child(artists.clone())))
                            .children(meta.into_iter().enumerate().map(|(i, m)| h_flex().gap_2().when(i > 0 || !artists.is_empty(), |el| el.child("·")).child(m))),
                    ),
            );
        let actions = h_flex()
            .gap_3()
            .when(!all.is_empty(), |el| {
                el.child(
                    Button::new("play-all")
                        .primary()
                        .large()
                        .rounded(px(999.))
                        .icon(Lucide::Play)
                        .label("Abspielen")
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(all.clone(), 0, w, cx))),
                )
                .child(
                    icon_btn("play-shuffle", Lucide::Shuffle, 44., false, "Zufällig abspielen", cx)
                        .bg(gpui_kit::white().opacity(0.08))
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_shuffled(all2.clone(), w, cx))),
                )
            });
        // Albumseiten ohne Cover in jeder Zeile (wie in einer Tracklist)
        let covers = page.kind != RefKind::Album;
        v_flex().gap_8().child(header).child(actions).child(self.render_sections(&page.sections, "browse", covers, cx)).into_any_element()
    }

    fn render_library(&self, tab: LibraryTab, cx: &mut Context<Self>) -> AnyElement {
        let (songs, empty) = match tab {
            LibraryTab::Saved => (&self.favorites, "Noch nichts gespeichert. Tippe bei einem Song auf das Herz."),
            LibraryTab::History => (&self.history, "Noch nichts gehört."),
        };
        let items: Vec<Item> = songs.iter().cloned().map(Item::Song).collect();
        let all: Rc<Vec<Song>> = Rc::new(songs.clone());
        let meta = [Some(format!("{} Songs", songs.len())), total_minutes(songs)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let (from, to, icon, title) = match tab {
            LibraryTab::Saved => (0x4f46e5, 0x9333ea, Lucide::Heart, "Gespeichert"),
            LibraryTab::History => (0xc2410c, 0x7c2d12, Lucide::Clock, "Zuletzt gehört"),
        };
        v_flex()
            .gap_8()
            .child(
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
                            .child(div().text_sm().font_semibold().text_color(MUTED).child("Bibliothek"))
                            .child(div().text_size(px(56.)).line_height(px(60.)).font_weight(FontWeight::EXTRA_BOLD).child(title))
                            .child(div().text_color(MUTED).child(meta)),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .when(!all.is_empty(), |el| {
                        el.child(
                            Button::new("lib-play")
                                .primary()
                                .large()
                                .rounded(px(999.))
                                .icon(Lucide::Play)
                                .label("Abspielen")
                                .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(all.clone(), 0, w, cx))),
                        )
                    })
                    .child(pill("tab-saved", "Gespeichert", tab == LibraryTab::Saved, cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Library(LibraryTab::Saved), cx))))
                    .child(pill("tab-hist", "Zuletzt gehört", tab == LibraryTab::History, cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Library(LibraryTab::History), cx)))),
            )
            .child(if items.is_empty() { self.render_empty("Leer", empty, cx) } else { self.render_song_list(&items, ("lib", 0), true, cx) })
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
                Some(SourceStatus::Ok { ms }) => (theme.success, format!("erreichbar · {ms} ms")),
                Some(SourceStatus::Failed(e)) => (theme.danger, e.clone()),
                None => (theme.muted_foreground, "wird geprüft …".into()),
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
                    .child(Button::new(("check", ix)).ghost().xsmall().icon(Lucide::RefreshCw).tooltip("Erneut prüfen").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.check_source(id3.clone(), cx))))
                    .child(Switch::new(("on", ix)).checked(s.enabled).on_change(cx.listener(move |this, on: &bool, _, cx| {
                        let on = *on;
                        this.core.update(&id4, |s| s.enabled = on);
                        cx.notify();
                    })))
                    .child(Button::new(("rm", ix)).ghost().xsmall().icon(Lucide::Trash).tooltip("Entfernen").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.core.remove(&id5);
                        cx.notify();
                    }))),
            );
        }

        let mut modes = h_flex().gap_2();
        for m in Mode::ALL {
            modes = modes.child(
                Button::new(SharedString::from(format!("mode-{m:?}")))
                    .label(m.label())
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
                    .child(v_flex().flex_1().min_w_0().child(div().font_semibold().child(s.name)).child(div().text_sm().text_color(theme.muted_foreground).child(s.what)))
                    .child(Button::new(("sugg", ix)).small().icon(Lucide::Plus).label("Hinzufügen").on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.add_source_url(url.clone(), String::new(), w, cx)))),
            );
        }

        v_flex()
            .gap_6()
            .max_w(px(860.))
            .child(page_title("Quellen"))
            .child(div().text_sm().text_color(theme.muted_foreground).child("Muzic bringt keine Musik mit. Jede Quelle wird von ihrem Betreiber gehostet, der für die Inhalte verantwortlich ist. Die Reihenfolge bestimmt, welche Quelle bevorzugt wird – zum Ändern ziehen oder die Pfeile nutzen."))
            .child(
                v_flex()
                    .gap_2()
                    .child(div().font_semibold().child("Quelle hinzufügen"))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().child(Input::new(&self.add_url)))
                            .child(div().w(px(220.)).child(Input::new(&self.add_pw).mask_toggle()))
                            .child(Button::new("add-src").primary().icon(Lucide::Plus).label("Hinzufügen").loading(self.adding).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.add_source(w, cx)))),
                    ),
            )
            .child(v_flex().gap_2().child(div().font_semibold().child("Wie wird die Quelle gewählt?")).child(modes))
            .child(if sources.is_empty() { self.render_empty("Noch keine Quellen", "Füge oben eine Quelle hinzu oder wähle eine der Vorschläge.", cx) } else { list.into_any_element() })
            .when(has_sugg, |el| el.child(v_flex().gap_2().child(div().font_semibold().child("Vorschläge")).child(sugg)))
            .into_any_element()
    }

    fn render_my_source(&self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let h = &self.host;
        let folder = h.settings.config.as_ref().map(|c| c.folder.display().to_string());
        let running = h.host.is_some();
        let mut col = v_flex()
            .gap_6()
            .max_w(px(760.))
            .child(page_title("Meine Quelle"))
            .child(div().text_sm().text_color(theme.muted_foreground).child(
                "Mach deinen Musikordner mit einem Klick zur Muzic-Quelle – ohne Docker oder Terminal. Du bist für die Inhalte verantwortlich, die du teilst.",
            ))
            .child(
                v_flex()
                    .gap_2()
                    .child(div().font_semibold().child("Musikordner"))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().truncate().px_3().py_2().rounded(px(6.)).bg(theme.secondary).child(folder.clone().unwrap_or_else(|| "Noch kein Ordner gewählt".into())))
                            .child(Button::new("pick-folder").icon(Lucide::FolderOpen).label("Wählen …").on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.pick_host_folder(w, cx)))),
                    ),
            )
            .child(
                h_flex()
                    .gap_4()
                    .child(v_flex().flex_1().gap_2().child(div().font_semibold().child("Name")).child(Input::new(&self.host_name).disabled(running)))
                    .child(v_flex().flex_1().gap_2().child(div().font_semibold().child("Passwort")).child(Input::new(&self.host_pw).mask_toggle().disabled(running))),
            )
            .child(
                h_flex()
                    .gap_3()
                    .child(if running {
                        Button::new("host-stop").danger().icon(Lucide::CircleStop).label("Quelle stoppen").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop_host(cx)))
                    } else {
                        Button::new("host-start")
                            .primary()
                            .icon(Lucide::Play)
                            .label("Quelle starten")
                            .loading(h.busy)
                            .disabled(folder.is_none())
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.start_host(w, cx)))
                    })
                    .when_some(h.host.as_ref(), |el, host| {
                        el.child(div().text_sm().text_color(theme.muted_foreground).child(format!("{} Songs · {}", host.track_count(), host.local_url())))
                    }),
            )
            .when_some(h.error.clone(), |el, e| el.child(div().text_color(theme.danger).child(e)));

        if running {
            let url = h.tunnel.as_ref().map(|t| t.public_url().to_string());
            let mut tunnel = v_flex()
                .gap_3()
                .p_4()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .child(
                    h_flex()
                        .gap_3()
                        .child(v_flex().flex_1().child(div().font_semibold().child("Von unterwegs erreichbar")).child(div().text_sm().text_color(theme.muted_foreground).child(
                            "Über einen Cloudflare-Tunnel, ohne Portfreigabe im Router. Die Adresse ändert sich bei jedem Start.",
                        )))
                        .child(Switch::new("tunnel").checked(url.is_some()).disabled(h.tunnel_busy).on_change(cx.listener(|this, _: &bool, w, cx| this.toggle_tunnel(w, cx)))),
                );
            if h.tunnel_busy {
                tunnel = tunnel.child(h_flex().gap_2().text_sm().child(Icon::new(Lucide::LoaderCircle).small()).child("Tunnel wird aufgebaut …"));
            }
            if let Some(url) = url {
                let u2 = url.clone();
                tunnel = tunnel
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_1().truncate().px_3().py_2().rounded(px(6.)).bg(theme.secondary).font_family("monospace").child(url.clone()))
                            .child(Button::new("copy-url").icon(Lucide::Copy).label("Kopieren").on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.copy(u2.clone(), w, cx)))),
                    )
                    .child(div().text_sm().text_color(theme.muted_foreground).child("Diese Adresse in der Web-App oder einer anderen Muzic-App als Quelle hinzufügen – mit dem Passwort von oben."));
                if h.settings.config.as_ref().is_none_or(|c| c.password.is_none()) {
                    tunnel = tunnel.child(div().text_sm().text_color(theme.warning).child("Achtung: Ohne Passwort kann jeder, der die Adresse kennt, deine Musik abrufen."));
                }
            }
            col = col.child(tunnel);
        }
        col.child(div().h(px(1.)).bg(theme.border)).child(self.render_repo_sources(cx)).into_any_element()
    }

    fn render_queue(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().primary;
        let mut list = v_flex().gap_0p5();
        let start = self.pl.index.unwrap_or(0);
        for (ix, s) in self.pl.queue.iter().enumerate() {
            let current = Some(ix) == self.pl.index;
            if ix < start {
                continue; // schon gespielt
            }
            if ix == start + 1 {
                list = list.child(div().px_2().pt_4().pb_1().text_sm().font_semibold().text_color(MUTED).child("Als Nächstes"));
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
                    .child(div().flex_1().text_lg().font_bold().child("Warteschlange"))
                    .child(icon_btn("q-close", Lucide::X, 28., false, "Schließen", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.show_queue = false;
                        cx.notify();
                    }))),
            )
            .child(div().px_2().pb_1().text_sm().font_semibold().text_color(MUTED).px_4().child("Läuft gerade"))
            .child(div().flex_1().min_h_0().px_2().overflow_y_scrollbar().child(if self.pl.queue.is_empty() {
                div().p_4().text_sm().text_color(MUTED).child("Leer").into_any_element()
            } else {
                list.into_any_element()
            }))
    }

    /// Zufall, Zurück, Play, Weiter, Wiederholen.
    fn render_controls(&self, big: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let has = self.pl.current().is_some();
        let playing = has && !self.pl.paused;
        let s = if big { 44. } else { 34. };
        let play_size = if big { 72. } else { 42. };
        let repeat_icon = if self.pl.repeat == Repeat::One { Lucide::Repeat1 } else { Lucide::Repeat };
        let repeat_tip = match self.pl.repeat {
            Repeat::Off => "Wiederholen: aus",
            Repeat::All => "Wiederholen: alle",
            Repeat::One => "Wiederholen: dieser Song",
        };
        let loading = self.pl.loading && has;
        h_flex()
            .gap(px(if big { 28. } else { 14. }))
            .items_center()
            .child(icon_btn(if big { "np-shuffle" } else { "shuffle" }, Lucide::Shuffle, s, self.pl.shuffle, "Zufallswiedergabe", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_shuffle(cx))))
            .child(icon_btn(if big { "np-prev" } else { "prev" }, Lucide::SkipBack, s + 4., false, "Zurück (Strg+←)", cx).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.advance(-1, true, w, cx))))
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
            .child(icon_btn(if big { "np-next" } else { "next" }, Lucide::SkipForward, s + 4., false, "Weiter (Strg+→)", cx).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.advance(1, true, w, cx))))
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

    fn render_player_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.theme().primary;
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
                            .child(div().truncate().text_sm().text_color(MUTED).child(s.subtitle())),
                    )
                    .child(
                        icon_btn("bar-fav", Lucide::Heart, 32., fav, if fav { "Aus Gespeichert entfernen" } else { "Speichern" }, cx)
                            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.toggle_favorite(&fav_song, w, cx))),
                    )
                    .into_any_element()
            }
            None => div().text_sm().text_color(MUTED).child(self.player_error.clone().unwrap_or_else(|| "Nichts ausgewählt".into())).into_any_element(),
        };

        // Quelle des aktuellen Songs + manuelle Wahl
        let mut sources = h_flex().gap_1();
        if let Some(s) = &song {
            for (ix, a) in s.alts.iter().enumerate() {
                let Some(src) = self.core.by_id(&a.src) else { continue };
                let active = self.pl.src.as_ref().is_some_and(|(id, _)| *id == src.id);
                let id = src.id.clone();
                let name: SharedString = src.name.clone().into();
                sources = sources.child(
                    div()
                        .id(("bar-src", ix))
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .text_xs()
                        .font_medium()
                        .cursor_pointer()
                        .when(active, |el| el.bg(accent.opacity(0.18)).text_color(accent))
                        .when(!active, |el| el.text_color(MUTED).hover(|s| s.bg(HOVER)))
                        .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                        .child(src.short_name())
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.switch_source(id.clone(), w, cx))),
                );
            }
        }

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
            .child(
                h_flex()
                    .w(px(320.))
                    .gap_1()
                    .justify_end()
                    .child(sources)
                    .child(icon_btn("queue-toggle", Lucide::ListMusic, 34., self.show_queue, "Warteschlange", cx).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.show_queue = !this.show_queue;
                        cx.notify();
                    })))
                    .child(Icon::new(vol_icon).small().text_color(MUTED).ml_1())
                    .child(div().w(px(96.)).child(Slider::new(&self.volume)))
                    .child(
                        icon_btn("np-open", Lucide::Maximize2, 34., false, "Läuft gerade", cx)
                            .when(song.is_none(), |el| el.opacity(0.35))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if this.pl.current().is_some() {
                                    this.now_playing = true;
                                    cx.notify();
                                }
                            })),
                    ),
            )
    }

    /// Vollbild „Läuft gerade“: großes Cover, Steuerung, als Nächstes.
    fn render_now_playing(&self, tint: Hsla, view_h: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(song) = self.pl.current().cloned() else { return div().into_any_element() };
        let fav = self.is_favorite(&song);
        let fav_song = song.clone();
        let dark = hsla(tint.h, tint.s, tint.l * 0.55, 1.);
        let start = self.pl.index.unwrap_or(0);
        let upcoming: Vec<(usize, Song)> = self.pl.queue.iter().cloned().enumerate().skip(start + 1).take(30).collect();
        let src_name = self.pl.src.as_ref().map(|(_, n)| n.clone());
        // Cover so groß, dass Titel und Steuerung noch ins Fenster passen
        let art = (view_h - 400.).clamp(220., 520.);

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
                            .child(div().truncate().text_lg().text_color(gpui_kit::white().opacity(0.7)).child(song.subtitle())),
                    )
                    .child(
                        icon_btn("np-fav", Lucide::Heart, 44., fav, if fav { "Aus Gespeichert entfernen" } else { "Speichern" }, cx)
                            .bg(gpui_kit::white().opacity(0.1))
                            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.toggle_favorite(&fav_song, w, cx))),
                    ),
            )
            .child(self.render_progress())
            .child(h_flex().justify_center().child(self.render_controls(true, cx)))
            .when_some(src_name, |el, n| el.child(div().text_center().text_xs().text_color(gpui_kit::white().opacity(0.5)).child(format!("Über {n}"))));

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
        let right = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_3()
            .child(div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(gpui_kit::white().opacity(0.85)).child("Als Nächstes"))
            .child(div().id("np-next-list").flex_1().min_h_0().overflow_y_scrollbar().child(if self.pl.queue.len() <= start + 1 {
                div().text_color(gpui_kit::white().opacity(0.5)).child("Danach ist die Warteschlange leer.").into_any_element()
            } else {
                next.into_any_element()
            }));

        div()
            .flex_1()
            .min_h_0()
            .relative()
            .bg(linear_gradient(160., linear_color_stop(dark, 0.), linear_color_stop(BG, 1.)))
            .child(
                h_flex()
                    .size_full()
                    .px(px(72.))
                    .py_10()
                    .gap(px(72.))
                    .items_center()
                    .child(left)
                    .child(right),
            )
            .into_any_element()
    }
}
