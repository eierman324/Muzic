//! A local audio file in its own window, looking like “Now playing”: cover, title and artist
//! of the recognized song on the left, its lyrics on the right.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme, Icon, TitleBar, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use muzic_core::api::Lyrics;
use muzic_core::model::fmt_duration;
use muzic_core::{Muzic, Song};
use muzic_player::{Event, Player};

use crate::rt::run;
use crate::state::{Load, PlayPause, ToggleFullscreen};
use crate::t;
use crate::ui::{self, LyricsHost};

/// Every player of the app, so only one is heard at a time.
static PLAYERS: Mutex<Vec<Weak<Player>>> = Mutex::new(Vec::new());

/// Pauses all players but `me`, which starts playing.
pub fn solo(me: &Arc<Player>) {
    let mut all = PLAYERS.lock().unwrap();
    all.retain(|p| p.strong_count() > 0);
    for p in all.iter().filter_map(Weak::upgrade).filter(|p| !Arc::ptr_eq(p, me)) {
        let _ = p.set_paused(true);
    }
    if !all.iter().any(|p| p.as_ptr() == Arc::as_ptr(me)) {
        all.push(Arc::downgrade(me));
    }
}

/// Opens a window playing `path`.
pub fn open(core: Muzic, path: PathBuf, cx: &mut App) {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let bounds = Bounds::centered(None, size(px(1100.), px(720.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(760.), px(600.))),
        titlebar: Some(TitlebarOptions { title: Some(name.into()), ..TitleBar::title_bar_options() }),
        ..TitleBar::window_options()
    };
    if let Err(e) = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| FileWindow::new(core, path, window, cx))) {
        eprintln!("could not open a window for the file: {e}");
    }
    cx.activate(true);
}

struct FileWindow {
    core: Muzic,
    path: PathBuf,
    focus: FocusHandle,
    /// Recognized song; `None` while looking
    song: Option<Song>,
    /// Why AcoustID did not name it, or why it cannot play
    note: Option<String>,
    tint: Option<Hsla>,
    player: Option<Arc<Player>>,
    pos: f64,
    dur: f64,
    pos_at: Instant,
    paused: bool,
    /// Played to the end: play loads the file again
    ended: bool,
    scrubbing: bool,
    seek: Entity<SliderState>,
    volume: Entity<SliderState>,
    lyrics: Load<Option<Lyrics>>,
    lyrics_n: u32,
    lyrics_scroll: ScrollHandle,
    lyrics_glide: Cell<(f32, Option<Instant>, Instant)>,
    _subs: Vec<Subscription>,
    _events: Task<()>,
}

impl FileWindow {
    fn new(core: Muzic, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Starts at the main player's volume; changes here stay in this window
        let vol = core.store().get::<f64>("volume").unwrap_or(80.0).min(100.0);
        let seek = cx.new(|_| SliderState::new().min(0.).max(1000.).step(1.));
        let volume = cx.new(|_| SliderState::new().min(0.).max(100.).step(1.).default_value(vol as f32));
        let subs = vec![
            cx.subscribe_in(&seek, window, |this: &mut Self, _, ev: &SliderEvent, _, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = ev;
                this.pos = v.start() as f64 / 1000.0 * this.dur;
                this.scrubbing = matches!(ev, SliderEvent::Change(_));
                if !this.scrubbing {
                    this.seek_ms(this.pos * 1000.0);
                }
                cx.notify();
            }),
            cx.subscribe_in(&volume, window, |this: &mut Self, _, ev: &SliderEvent, _, _| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = ev;
                if let Some(p) = &this.player {
                    let _ = p.set_volume(v.start() as f64);
                }
            }),
        ];

        let (tx, rx) = async_channel::unbounded::<Event>();
        let mut note = None;
        let player = match Player::new(move |e| {
            let _ = tx.send_blocking(e);
        }) {
            Ok(p) => {
                let _ = p.set_volume(vol);
                Some(Arc::new(p))
            }
            Err(e) => {
                note = Some(e.to_string());
                None
            }
        };
        let events = cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                if this.update_in(cx, |this, window, cx| this.on_event(ev, window, cx)).is_err() {
                    break;
                }
            }
        });

        let (c, p) = (core.clone(), path.clone());
        cx.spawn(async move |this, cx| {
            let (song, why) = run(async move { crate::identify::song(&c, &p).await }).await;
            let thumb = song.thumb.clone();
            this.update(cx, |this, cx| {
                this.note = this.note.take().or(why);
                this.song = Some(song);
                this.load_lyrics(cx);
                cx.notify();
            })
            .ok();
            let Some(url) = thumb else { return };
            let tint = crate::tint::of(url).await;
            this.update(cx, |this, cx| {
                this.tint = tint;
                cx.notify();
            })
            .ok();
        })
        .detach();

        let mut me = FileWindow {
            core,
            path,
            focus: cx.focus_handle(),
            song: None,
            note,
            tint: None,
            player,
            pos: 0.,
            dur: 0.,
            pos_at: Instant::now(),
            paused: false,
            ended: false,
            scrubbing: false,
            seek,
            volume,
            lyrics: Load::Idle,
            lyrics_n: 0,
            lyrics_scroll: ScrollHandle::new(),
            lyrics_glide: Cell::new((0.0, None, Instant::now())),
            _subs: subs,
            _events: events,
        };
        me.focus.focus(window, cx);
        me.start();
        me
    }

    fn start(&mut self) {
        let Some(p) = &self.player else { return };
        solo(p);
        self.ended = false;
        if let Err(e) = p.load(&self.path.to_string_lossy(), 0.0, false) {
            self.note = Some(e.to_string());
        }
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.ended {
            self.start();
        } else if let Some(p) = &self.player {
            if self.paused {
                solo(p);
            }
            let _ = p.toggle_pause();
        }
        cx.notify();
    }

    fn on_event(&mut self, ev: Event, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            Event::Position(p) if !self.scrubbing => {
                self.pos = p;
                self.pos_at = Instant::now();
                if self.dur > 0.0 {
                    let v = (p / self.dur * 1000.0) as f32;
                    self.seek.update(cx, |s, cx| s.set_value(v, window, cx));
                }
            }
            Event::Duration(d) => self.dur = d,
            Event::Paused(p) => self.paused = p,
            Event::Ended => {
                self.ended = true;
                self.pos = 0.0;
                self.seek.update(cx, |s, cx| s.set_value(0., window, cx));
            }
            Event::Failed(e) => {
                self.ended = true;
                self.note = Some(e);
            }
            _ => return,
        }
        cx.notify();
    }

    fn load_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(song) = self.song.clone() else { return };
        if !self.core.has("lyrics") {
            self.lyrics = Load::Failed(t!("No source with lyrics").into());
            return;
        }
        self.lyrics = Load::Loading;
        self.lyrics_scroll.set_offset(point(px(0.), px(0.)));
        self.lyrics_glide.set((0.0, None, Instant::now()));
        let (core, n) = (self.core.clone(), self.lyrics_n);
        cx.spawn(async move |this, cx| {
            let r = run(async move { core.lyrics(&song, n).await }).await;
            this.update(cx, |this, cx| {
                if this.lyrics_n == n {
                    this.lyrics = match r {
                        Ok(l) => Load::Ready(l),
                        Err(e) => Load::Failed(e.to_string()),
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl LyricsHost for FileWindow {
    fn seek_ms(&mut self, ms: f64) {
        if let Some(p) = &self.player {
            let _ = p.seek(ms / 1000.0);
        }
    }

    fn next_lyrics(&mut self, cx: &mut Context<Self>) {
        let Load::Ready(Some(l)) = &self.lyrics else { return };
        self.lyrics_n = (l.n + 1) % l.candidates.max(1);
        self.load_lyrics(cx);
        cx.notify();
    }
}

impl Render for FileWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playing = !self.paused && !self.ended;
        // Synced lyrics move on between position events: draw every frame while playing
        if playing && matches!(&self.lyrics, Load::Ready(Some(l)) if l.sync != "none") {
            window.request_animation_frame();
        }
        let tint = self.tint.unwrap_or_else(|| cx.theme().primary.opacity(0.35));
        let dark = hsla(tint.h, tint.s, tint.l * 0.55, 1.);
        let view = window.viewport_size();
        const GAP: f32 = 72.;
        let art = (view.height.as_f32() - 400.).clamp(220., 520.);
        let side_w = (view.width.as_f32() - 3. * GAP - art).max(240.);
        let white = gpui_kit::white();

        let file = self.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let song = self.song.as_ref();
        let title = song.map_or(file, |s| s.title.clone());
        let artists = song.map_or(t!("Recognizing …").to_string(), |s| s.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "));
        let album = song.and_then(|s| s.album.as_ref()).map(|a| a.name.clone());

        let left = v_flex()
            .w(px(art))
            .flex_shrink_0()
            .gap_5()
            .child(ui::cover(song.and_then(|s| s.thumb.as_deref()), art, 18., cx).shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.55),
                offset: point(px(0.), px(24.)),
                blur_radius: px(60.),
                spread_radius: px(0.),
                inset: false,
            }]))
            .child(
                v_flex()
                    .min_w_0()
                    .gap_1()
                    .child(div().truncate().text_size(px(28.)).font_weight(FontWeight::BOLD).child(title))
                    .child(div().truncate().text_lg().text_color(white.opacity(0.7)).child(artists))
                    .when_some(album, |el, a| el.child(div().truncate().text_color(white.opacity(0.5)).child(a)))
                    .when_some(self.note.clone(), |el, n| el.child(div().text_xs().text_color(white.opacity(0.5)).child(n))),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .text_xs()
                    .text_color(ui::MUTED)
                    .child(div().w(px(40.)).text_right().child(fmt_duration(self.pos)))
                    .child(div().flex_1().child(Slider::new(&self.seek)))
                    .child(div().w(px(40.)).child(if self.dur > 0.0 { fmt_duration(self.dur) } else { "–:––".into() })),
            )
            .child(
                h_flex().justify_center().child(
                    div()
                        .id("file-play")
                        .size(px(72.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .bg(white)
                        .text_color(ui::BG)
                        .hover(|st| st.opacity(0.9))
                        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                        .child(Icon::new(if playing { Lucide::Pause } else { Lucide::Play }).size(px(32.)))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle(cx))),
                ),
            )
            .child(h_flex().justify_center().gap_2().child(Icon::new(Lucide::Volume2).text_color(ui::MUTED)).child(div().w(px(140.)).child(Slider::new(&self.volume))));

        let ms = (self.pos + if playing { self.pos_at.elapsed().as_secs_f64().min(1.0) } else { 0.0 }) * 1000.0;
        let right = v_flex().w(px(side_w)).flex_shrink_0().h_full().child(ui::lyrics_view(&self.lyrics, ms, &self.lyrics_scroll, &self.lyrics_glide, window, cx));

        v_flex()
            .size_full()
            .bg(ui::BG)
            .text_color(cx.theme().foreground)
            .key_context("MuzicStream")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PlayPause, _, cx| this.toggle(cx)))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
            .child(TitleBar::new().h(px(46.)).bg(dark).border_color(dark))
            .child(
                div()
                    .image_cache(retain_all("file-img"))
                    .flex_1()
                    .min_h_0()
                    .bg(linear_gradient(160., linear_color_stop(dark, 0.), linear_color_stop(ui::BG, 1.)))
                    .child(h_flex().size_full().px(px(GAP)).py_8().gap(px(GAP)).items_center().justify_center().child(left).child(right)),
            )
    }
}
