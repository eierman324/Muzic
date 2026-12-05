//! Darstellung: Seitenleiste, Seiten, Player-Leiste, Warteschlange.

use std::rc::Rc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Selectable, Sizable, StyledExt, h_flex, v_flex};
use muzic_host::Tunnel;
use gpui_kit::prelude::*;
use gpui_kit::*;
use muzic_core::model::fmt_duration;
use muzic_core::{Card, Item, Layout, Mode, Section, Song, SourceStatus};

use crate::state::*;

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
        div().px_3().py_1().rounded(px(6.)).bg(cx.theme().popover).border_1().border_color(cx.theme().border).child(self.name.clone())
    }
}

fn cover(url: Option<&str>, size: f32, cx: &App) -> AnyElement {
    let base = div().size(px(size)).flex_shrink_0().rounded(px(6.)).bg(cx.theme().muted).overflow_hidden();
    match url {
        Some(u) => base
            .child(img(SharedString::from(u.to_string())).size_full().object_fit(ObjectFit::Cover).with_fallback(|| div().into_any_element()))
            .into_any_element(),
        None => base
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(Lucide::Music).text_color(cx.theme().muted_foreground))
            .into_any_element(),
    }
}

impl Render for MuzicApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .key_context("Muzic")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PlayPause, w, cx| this.toggle_play(w, cx)))
            .on_action(cx.listener(|this, _: &NextTrack, w, cx| this.advance(1, true, w, cx)))
            .on_action(cx.listener(|this, _: &PrevTrack, w, cx| this.advance(-1, true, w, cx)))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.go_back(cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, w, cx| this.search.update(cx, |s, cx| s.focus(w, cx))))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(self.render_sidebar(cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.render_header(cx))
                            .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(self.render_page(window, cx))),
                    )
                    .when(self.show_queue, |el| el.child(self.render_queue(cx))),
            )
            .child(self.render_player_bar(cx))
    }
}

impl MuzicApp {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let item = |id: &'static str, icon: Lucide, label: &'static str, page: Page, active: bool, cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .gap_3()
                .px_3()
                .py_2()
                .rounded(px(8.))
                .cursor_pointer()
                .when(active, |el| el.bg(cx.theme().list_active).font_semibold())
                .hover(|s| s.bg(cx.theme().list_hover))
                .child(Icon::new(icon).small())
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(page.clone(), cx)))
        };
        let page = &self.page;
        v_flex()
            .w(px(220.))
            .h_full()
            .flex_shrink_0()
            .p_3()
            .gap_1()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(h_flex().gap_2().px_3().py_3().child(Icon::new(Lucide::AudioLines).text_color(theme.primary)).child(div().text_xl().font_bold().child("Muzic")))
            .child(item("nav-home", Lucide::House, "Start", Page::Home, *page == Page::Home, cx))
            .child(item(
                "nav-lib",
                Lucide::Library,
                "Bibliothek",
                Page::Library(LibraryTab::Saved),
                matches!(page, Page::Library(_)),
                cx,
            ))
            .child(div().h(px(12.)))
            .child(div().px_3().text_xs().text_color(cx.theme().muted_foreground).child("QUELLEN"))
            .child(item("nav-src", Lucide::Globe, "Quellen", Page::Sources, *page == Page::Sources, cx))
            .child(item("nav-host", Lucide::FolderOpen, "Meine Quelle", Page::MySource, *page == Page::MySource, cx))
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
            ("lofty", "MIT / Apache-2.0", "Musik-Tags lesen"),
            ("souvlaki", "MIT", "Medientasten und Now-Playing"),
            ("tray-icon", "MIT / Apache-2.0", "Tray-Symbol"),
        ];
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        v_flex()
            .gap_4()
            .max_w(px(720.))
            .child(div().text_2xl().font_bold().child("Über Muzic"))
            .child(div().text_color(muted).child(format!("Version {} · MIT-Lizenz · github.com/eierman324/Muzic", env!("CARGO_PKG_VERSION"))))
            .child(div().text_lg().font_semibold().pt_2().child("Verwendete Open-Source-Software"))
            .child(v_flex().children(PARTS.iter().map(|(name, license, what)| {
                h_flex()
                    .py_2()
                    .gap_3()
                    .border_b_1()
                    .border_color(border)
                    .child(div().w(px(190.)).font_semibold().child(*name))
                    .child(div().w(px(130.)).child(*license))
                    .child(div().flex_1().text_color(muted).child(*what))
            })))
            .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_2()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("back")
                    .ghost()
                    .small()
                    .icon(Lucide::ChevronLeft)
                    .disabled(self.back.is_empty())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.go_back(cx))),
            )
            .child(div().flex_1().max_w(px(520.)).child(Input::new(&self.search).cleanable(true).prefix(Icon::new(Lucide::Search).small())))
            .child(div().flex_1())
            .child(
                Button::new("queue-toggle")
                    .ghost()
                    .small()
                    .icon(Lucide::ListMusic)
                    .selected(self.show_queue)
                    .tooltip("Warteschlange")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.show_queue = !this.show_queue;
                        cx.notify();
                    })),
            )
    }

    fn render_page(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let body = match &self.page {
            Page::Home => self.render_load(&self.home, "home", |this, s, cx| this.render_sections(s, "home", cx), cx),
            Page::Search(q) => {
                let title = div().text_2xl().font_bold().child(format!("Ergebnisse für „{q}“"));
                v_flex()
                    .gap_4()
                    .child(title)
                    .child(self.render_load(&self.search_res, "search", |this, s, cx| this.render_sections(s, "search", cx), cx))
                    .into_any_element()
            }
            Page::Browse(_) => self.render_load(&self.browse, "browse", |this, p, cx| this.render_browse(p, cx), cx),
            Page::Library(tab) => self.render_library(*tab, cx),
            Page::Sources => self.render_sources(cx),
            Page::MySource => self.render_my_source(window, cx),
            Page::About => self.render_about(cx),
        };
        div().p_6().pb_8().child(body).into_any_element()
    }

    fn render_load<T>(
        &self,
        load: &Load<T>,
        _id: &str,
        f: impl FnOnce(&Self, &T, &mut Context<Self>) -> AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match load {
            Load::Idle | Load::Loading => {
                h_flex().gap_2().text_color(cx.theme().muted_foreground).child(Icon::new(Lucide::LoaderCircle)).child("Lädt …").into_any_element()
            }
            Load::Failed(e) => self.render_empty("Das hat nicht geklappt", e, cx),
            Load::Ready(v) => f(self, v, cx),
        }
    }

    fn render_empty(&self, title: &str, text: &str, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .gap_2()
            .py_8()
            .items_center()
            .child(div().text_lg().font_semibold().child(title.to_string()))
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(text.to_string()))
            .into_any_element()
    }

    fn render_sections(&self, sections: &[Section], scope: &'static str, cx: &mut Context<Self>) -> AnyElement {
        if sections.is_empty() {
            return if self.core.active().is_empty() {
                v_flex()
                    .gap_3()
                    .items_center()
                    .py_8()
                    .child(div().text_xl().font_bold().child("Willkommen bei Muzic"))
                    .child(div().text_color(cx.theme().muted_foreground).child("Muzic bringt keine eigene Musik mit. Füge eine Quelle hinzu oder hoste deine eigene Musik."))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("go-src").primary().label("Quellen hinzufügen").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::Sources, cx))))
                            .child(Button::new("go-host").label("Eigene Musik hosten").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.navigate(Page::MySource, cx)))),
                    )
                    .into_any_element()
            } else {
                self.render_empty("Nichts gefunden", "Keine aktive Quelle hatte etwas dazu.", cx)
            };
        }
        let mut col = v_flex().gap_8();
        for (si, sec) in sections.iter().enumerate() {
            let mut head = h_flex().gap_2().child(div().text_xl().font_bold().child(sec.title.clone()));
            if let Some(src) = sec.src.as_ref().and_then(|id| self.core.by_id(id)) {
                head = head.child(self.badge(&src.short_name(), cx));
            }
            let content = match sec.layout {
                Layout::List => self.render_song_list(&sec.items, (scope, si), cx),
                Layout::Carousel => self.render_cards(&sec.items, (scope, si), cx),
            };
            col = col.child(v_flex().gap_3().when(!sec.title.is_empty(), |el| el.child(head)).child(content));
        }
        col.into_any_element()
    }

    fn badge(&self, text: &str, cx: &App) -> Div {
        div()
            .px_1p5()
            .rounded(px(4.))
            .text_xs()
            .bg(cx.theme().secondary)
            .text_color(cx.theme().secondary_foreground)
            .child(text.to_string())
    }

    fn render_song_list(&self, items: &[Item], key: (&'static str, usize), cx: &mut Context<Self>) -> AnyElement {
        let songs = songs_of(items);
        let current = self.pl.current().map(|s| s.key.clone());
        let mut list = v_flex();
        for (ix, song) in songs.iter().enumerate() {
            list = list.child(self.render_song_row(song, ix, songs.clone(), current.as_deref() == Some(song.key.as_str()), key, cx));
        }
        list.into_any_element()
    }

    fn render_song_row(&self, song: &Song, ix: usize, list: Rc<Vec<Song>>, playing: bool, key: (&'static str, usize), cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let fav = self.is_favorite(song);
        let fav_song = song.clone();
        let q_song = song.clone();
        let available = self.core.availability(song) != Some(false);
        let badges: Vec<String> = song.alts.iter().filter_map(|a| self.core.by_id(&a.src)).map(|s| s.short_name()).collect();
        h_flex()
            .id((SharedString::from(format!("{}-{}", key.0, key.1)), ix))
            .gap_3()
            .px_2()
            .py_1p5()
            .rounded(px(6.))
            .cursor_pointer()
            .when(!available, |el| el.opacity(0.45))
            .when(playing, |el| el.bg(theme.list_active))
            .hover(|s| s.bg(theme.list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(list.clone(), ix, w, cx)))
            .child(cover(song.thumb.as_deref(), 40., cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().when(playing, |el| el.text_color(cx.theme().primary)).font_medium().child(song.title.clone()))
                    .child(div().truncate().text_sm().text_color(cx.theme().muted_foreground).child(song.subtitle())),
            )
            .child(div().w(px(200.)).truncate().text_sm().text_color(cx.theme().muted_foreground).child(song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default()))
            .child(h_flex().gap_1().children(badges.into_iter().take(3).map(|b| self.badge(&b, cx))))
            .child(div().w(px(48.)).text_sm().text_right().text_color(cx.theme().muted_foreground).child(song.duration_text().unwrap_or_default()))
            .child(
                Button::new(("enqueue", ix))
                    .ghost()
                    .xsmall()
                    .icon(Lucide::ListPlus)
                    .tooltip("Als Nächstes spielen")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.enqueue(q_song.clone(), cx)
                    })),
            )
            .child(
                Button::new(("fav", ix))
                    .ghost()
                    .xsmall()
                    .icon(if fav { Lucide::HeartOff } else { Lucide::Heart })
                    .tooltip(if fav { "Aus Gespeichert entfernen" } else { "Speichern" })
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                        cx.stop_propagation();
                        this.toggle_favorite(&fav_song, w, cx)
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
        let mut row = h_flex().gap_4().items_start();
        for (ix, c) in cards.into_iter().enumerate() {
            let r = c.r#ref.clone();
            row = row.child(
                v_flex()
                    .id((SharedString::from(format!("card-{}-{}", key.0, key.1)), ix))
                    .w(px(160.))
                    .flex_shrink_0()
                    .gap_2()
                    .p_2()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(cx.theme().list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(Page::Browse(r.clone()), cx)))
                    .child(cover(c.thumb.as_deref(), 144., cx))
                    .child(div().truncate().font_medium().child(c.title.clone()))
                    .child(div().truncate().text_sm().text_color(cx.theme().muted_foreground).child(if c.subtitle.is_empty() { c.label().to_string() } else { c.subtitle.clone() })),
            );
        }
        // Gemischte Sektionen: Songs zusätzlich als Liste
        let mut col = v_flex().gap_3().child(div().id(SharedString::from(format!("cards-{}-{}", key.0, key.1))).overflow_x_scroll().child(row));
        if !songs.is_empty() {
            col = col.child(self.render_song_list(items, key, cx));
        }
        col.into_any_element()
    }

    fn render_browse(&self, page: &muzic_core::BrowsePage, cx: &mut Context<Self>) -> AnyElement {
        let h = &page.header;
        let all: Rc<Vec<Song>> = Rc::new(page.sections.iter().flat_map(|s| songs_of(&s.items).iter().cloned().collect::<Vec<_>>()).collect());
        let artists = h.artists.iter().map(|a| a.name.clone()).collect::<Vec<_>>().join(", ");
        let header = h_flex()
            .gap_6()
            .items_end()
            .child(cover(h.thumb.as_deref(), 180., cx))
            .child(
                v_flex()
                    .gap_2()
                    .min_w_0()
                    .child(div().text_sm().text_color(cx.theme().muted_foreground).child(h.subtitle.clone()))
                    .child(div().text_3xl().font_bold().child(h.title.clone()))
                    .when(!artists.is_empty(), |el| el.child(div().text_color(cx.theme().muted_foreground).child(artists)))
                    .when(!all.is_empty(), |el| {
                        el.child(
                            h_flex().gap_2().pt_2().child(
                                Button::new("play-all")
                                    .primary()
                                    .icon(Lucide::Play)
                                    .label("Abspielen")
                                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_list(all.clone(), 0, w, cx))),
                            ),
                        )
                    }),
            );
        v_flex().gap_8().child(header).child(self.render_sections(&page.sections, "browse", cx)).into_any_element()
    }

    fn render_library(&self, tab: LibraryTab, cx: &mut Context<Self>) -> AnyElement {
        let tab_btn = |id: &'static str, label: &'static str, t: LibraryTab, cx: &mut Context<Self>| {
            Button::new(id).label(label).selected(tab == t).when(tab == t, |b| b.primary()).when(tab != t, |b| b.ghost()).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.navigate(Page::Library(t), cx)))
        };
        let (songs, empty) = match tab {
            LibraryTab::Saved => (&self.favorites, "Noch nichts gespeichert. Tippe bei einem Song auf das Herz."),
            LibraryTab::History => (&self.history, "Noch nichts gehört."),
        };
        let items: Vec<Item> = songs.iter().cloned().map(Item::Song).collect();
        v_flex()
            .gap_4()
            .child(div().text_2xl().font_bold().child("Bibliothek"))
            .child(h_flex().gap_2().child(tab_btn("tab-saved", "Gespeichert", LibraryTab::Saved, cx)).child(tab_btn("tab-hist", "Zuletzt gehört", LibraryTab::History, cx)))
            .child(if items.is_empty() { self.render_empty("Leer", empty, cx) } else { self.render_song_list(&items, ("lib", 0), cx) })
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
            .child(div().text_2xl().font_bold().child("Quellen"))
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
            .child(div().text_2xl().font_bold().child("Meine Quelle"))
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
        let theme = cx.theme();
        let mut list = v_flex().gap_1();
        for (ix, s) in self.pl.queue.iter().enumerate() {
            let current = Some(ix) == self.pl.index;
            list = list.child(
                h_flex()
                    .id(("q", ix))
                    .gap_2()
                    .p_1p5()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(current, |el| el.bg(theme.list_active))
                    .hover(|st| st.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.play_index(ix, w, cx)))
                    .child(cover(s.thumb.as_deref(), 32., cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().text_sm().when(current, |el| el.text_color(cx.theme().primary)).child(s.title.clone()))
                            .child(div().truncate().text_xs().text_color(cx.theme().muted_foreground).child(s.subtitle())),
                    )
                    .when(!current, |el| {
                        el.child(Button::new(("q-rm", ix)).ghost().xsmall().icon(Lucide::X).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.remove_from_queue(ix, cx)
                        })))
                    }),
            );
        }
        v_flex()
            .w(px(300.))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(theme.border)
            .child(div().px_4().py_3().font_semibold().child("Warteschlange"))
            .child(div().flex_1().min_h_0().px_2().overflow_y_scrollbar().child(if self.pl.queue.is_empty() {
                div().p_4().text_sm().text_color(theme.muted_foreground).child("Leer").into_any_element()
            } else {
                list.into_any_element()
            }))
    }

    fn render_player_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let song = self.pl.current().cloned();
        let has = song.is_some();
        let playing = has && !self.pl.paused;
        let fav = song.as_ref().is_some_and(|s| self.is_favorite(s));

        let info = match &song {
            Some(s) => {
                let fav_song = s.clone();
                h_flex()
                    .gap_3()
                    .min_w_0()
                    .child(cover(s.thumb.as_deref(), 52., cx))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(div().truncate().font_semibold().child(s.title.clone()))
                            .child(div().truncate().text_sm().text_color(theme.muted_foreground).child(s.subtitle())),
                    )
                    .child(
                        Button::new("bar-fav")
                            .ghost()
                            .small()
                            .icon(if fav { Lucide::HeartOff } else { Lucide::Heart })
                            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.toggle_favorite(&fav_song, w, cx))),
                    )
                    .into_any_element()
            }
            None => div().text_sm().text_color(theme.muted_foreground).child(self.player_error.clone().unwrap_or_else(|| "Nichts ausgewählt".into())).into_any_element(),
        };

        // Quelle des aktuellen Songs + manuelle Wahl
        let mut sources = h_flex().gap_1();
        if let Some(s) = &song {
            for (ix, a) in s.alts.iter().enumerate() {
                let Some(src) = self.core.by_id(&a.src) else { continue };
                let active = self.pl.src.as_ref().is_some_and(|(id, _)| *id == src.id);
                let id = src.id.clone();
                sources = sources.child(
                    Button::new(("bar-src", ix))
                        .xsmall()
                        .label(src.short_name())
                        .tooltip(src.name.clone())
                        .when(active, |b| b.primary())
                        .when(!active, |b| b.ghost())
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.switch_source(id.clone(), w, cx))),
                );
            }
        }

        let dur = if self.pl.dur > 0.0 { fmt_duration(self.pl.dur) } else { "–:––".into() };
        h_flex()
            .h(px(84.))
            .px_4()
            .gap_6()
            .flex_shrink_0()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .child(div().w(px(300.)).min_w_0().child(info))
            .child(
                v_flex()
                    .flex_1()
                    .gap_1()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("prev").ghost().icon(Lucide::SkipBack).disabled(!has).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.advance(-1, true, w, cx))))
                            .child(
                                Button::new("play")
                                    .primary()
                                    .rounded(px(999.))
                                    .icon(if playing { Lucide::Pause } else { Lucide::Play })
                                    .loading(self.pl.loading && has)
                                    .disabled(!has)
                                    .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.toggle_play(w, cx))),
                            )
                            .child(Button::new("next").ghost().icon(Lucide::SkipForward).disabled(!has).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.advance(1, true, w, cx)))),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .max_w(px(640.))
                            .gap_2()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(div().w(px(40.)).text_right().child(fmt_duration(self.pl.pos)))
                            .child(div().flex_1().child(Slider::new(&self.seek).disabled(!has)))
                            .child(div().w(px(40.)).child(dur)),
                    ),
            )
            .child(
                h_flex()
                    .w(px(300.))
                    .gap_3()
                    .justify_end()
                    .child(sources)
                    .child(Icon::new(if self.pl.volume < 1.0 { Lucide::VolumeX } else { Lucide::Volume2 }).small().text_color(theme.muted_foreground))
                    .child(div().w(px(110.)).child(Slider::new(&self.volume))),
            )
    }
}
