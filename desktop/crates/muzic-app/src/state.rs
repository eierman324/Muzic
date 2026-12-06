//! App state and logic: pages, playback, sources.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::*;
use muzic_core::{BrowsePage, Item, Muzic, Ref, Section, Song, SourceConfig};
use muzic_player::{Event as PlayerEvent, Player};

use crate::rt::run;
use crate::t;

actions!(
    muzic,
    [
        PlayPause,
        NextTrack,
        PrevTrack,
        FocusSearch,
        GoBack,
        GoForward
    ]
);

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    Search(String),
    Browse(Ref),
    Library(LibraryTab),
    Sources,
    MySource,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryTab {
    Saved,
    History,
}

pub enum Load<T> {
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Default)]
pub struct PlayerUi {
    pub queue: Vec<Song>,
    pub index: Option<usize>,
    pub pos: f64,
    pub dur: f64,
    pub paused: bool,
    pub loading: bool,
    pub src: Option<(String, String)>, // (source ID, name)
    pub failed: Vec<String>,
    pub volume: f64,
    pub shuffle: bool,
    pub repeat: Repeat,
    token: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl PlayerUi {
    pub fn current(&self) -> Option<&Song> {
        self.index.and_then(|i| self.queue.get(i))
    }
}

pub struct MuzicApp {
    pub core: Muzic,
    pub focus: FocusHandle,
    pub page: Page,
    pub back: Vec<Page>,

    pub home: Load<Vec<Section>>,
    pub search_res: Load<Vec<Section>>,
    pub browse: Load<BrowsePage>,
    pub favorites: Vec<Song>,
    pub history: Vec<Song>,

    pub search: Entity<InputState>,
    pub add_url: Entity<InputState>,
    pub add_pw: Entity<InputState>,
    pub adding: bool,

    pub player: Option<Arc<Player>>,
    pub player_error: Option<String>,
    pub pl: PlayerUi,
    pub seek: Entity<SliderState>,
    pub volume: Entity<SliderState>,
    pub scrubbing: bool,
    pub show_queue: bool,
    /// Full-screen “Now playing” view
    pub now_playing: bool,
    pub forward: Vec<Page>,
    /// Base colors of covers (None = loading or no color)
    pub tints: std::collections::HashMap<String, Option<Hsla>>,
    /// Expanded song lists (“Show all”), key `scope-index`
    pub expanded: std::collections::HashSet<String>,

    pub repo: crate::repo::RepoUi,

    media: Option<muzic_os::MediaKeys>,
    _tray: Option<muzic_os::Tray>,
    _subs: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

const KEY_VOLUME: &str = "volume";

impl MuzicApp {
    pub fn new(core: Muzic, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::i18n::init(core.store());
        let search = cx
            .new(|cx| InputState::new(window, cx).placeholder(t!("Search songs, albums, artists")));
        let add_url = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("Source address, e.g. music.example.org"))
        });
        let add_pw = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("Password (if needed)"))
                .masked(true)
        });
        let volume_val: f64 = core.store().get(KEY_VOLUME).unwrap_or(80.0);
        let seek = cx.new(|_| SliderState::new().min(0.).max(1000.).step(1.));
        let volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(volume_val as f32)
        });

        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this, state, ev: &InputEvent, _window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    let q = state.read(cx).value().trim().to_string();
                    if !q.is_empty() {
                        this.navigate(Page::Search(q), cx);
                    }
                }
            },
        ));
        subs.push(
            cx.subscribe_in(&add_url, window, |this, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.add_source(window, cx);
                }
            }),
        );
        subs.push(
            cx.subscribe_in(&seek, window, |this, _, ev: &SliderEvent, _, cx| match ev {
                SliderEvent::Change(v) => {
                    this.scrubbing = true;
                    this.pl.pos = v.start() as f64 / 1000.0 * this.pl.dur;
                    cx.notify();
                }
                SliderEvent::Release(v) => {
                    this.scrubbing = false;
                    let t = v.start() as f64 / 1000.0 * this.pl.dur;
                    if let Some(p) = &this.player {
                        let _ = p.seek(t);
                    }
                    cx.notify();
                }
            }),
        );
        subs.push(
            cx.subscribe_in(&volume, window, |this, _, ev: &SliderEvent, _, cx| {
                let v = match ev {
                    SliderEvent::Change(v) | SliderEvent::Release(v) => v.start() as f64,
                };
                this.pl.volume = v;
                if let Some(p) = &this.player {
                    let _ = p.set_volume(v);
                }
                if matches!(ev, SliderEvent::Release(_)) {
                    let _ = this.core.store().set(KEY_VOLUME, &v);
                }
                cx.notify();
            }),
        );

        // Start the player; events reach the UI through a channel.
        let (tx, rx) = async_channel::unbounded::<PlayerEvent>();
        let (player, player_error) = match Player::new(move |e| {
            let _ = tx.send_blocking(e);
        }) {
            Ok(p) => {
                let _ = p.set_volume(volume_val);
                (Some(Arc::new(p)), None)
            }
            Err(e) => (None, Some(e.to_string())),
        };
        let mut tasks = Vec::new();
        tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.on_player_event(ev, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));

        // Redraw when sources change
        let mut changes = core.subscribe();
        tasks.push(cx.spawn(async move |this, cx| {
            loop {
                let ok = run(async move {
                    let r = changes.changed().await.is_ok();
                    (r, changes)
                })
                .await;
                changes = ok.1;
                if !ok.0 || this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));

        // Media keys, Now Playing and tray
        let (os_tx, os_rx) = async_channel::unbounded::<muzic_os::Command>();
        let tx2 = os_tx.clone();
        let media = muzic_os::MediaKeys::new(window_hwnd(window), move |c| {
            let _ = os_tx.send_blocking(c);
        });
        let tray = muzic_os::Tray::new(move |c| {
            let _ = tx2.send_blocking(c);
        });
        tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok(c) = os_rx.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.on_os_command(c, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        }));

        let repo = crate::repo::RepoUi::new(&core, window, cx);

        // On quit, stop all child processes (sources, tunnels) right away
        subs.push(cx.on_app_quit(|this: &mut MuzicApp, _cx| {
            this.repo.kill_all();
            async {}
        }));

        let mut app = MuzicApp {
            core,
            focus: cx.focus_handle(),
            page: Page::Home,
            back: Vec::new(),
            home: Load::Idle,
            search_res: Load::Idle,
            browse: Load::Idle,
            favorites: Vec::new(),
            history: Vec::new(),
            search,
            add_url,
            add_pw,
            adding: false,
            player,
            player_error,
            pl: PlayerUi {
                volume: volume_val,
                ..Default::default()
            },
            seek,
            volume,
            scrubbing: false,
            show_queue: false,
            now_playing: false,
            forward: Vec::new(),
            tints: Default::default(),
            expanded: Default::default(),
            repo,
            media,
            _tray: tray,
            _subs: subs,
            _tasks: tasks,
        };
        app.focus.focus(window, cx);
        app.load_page(cx);
        app.init_repo(window, cx);
        // Check source reachability in the background
        for s in app.core.all() {
            let core = app.core.clone();
            cx.background_spawn(run(async move {
                core.check(&s.id).await;
            }))
            .detach();
        }
        app
    }

    // ---------- Navigation ----------

    pub fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        self.now_playing = false;
        if self.page != page {
            self.forward.clear();
            let old = std::mem::replace(&mut self.page, page);
            self.back.push(old);
            if self.back.len() > 50 {
                self.back.remove(0);
            }
        }
        self.load_page(cx);
        cx.notify();
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        if self.now_playing {
            self.now_playing = false;
            cx.notify();
            return;
        }
        if let Some(p) = self.back.pop() {
            let old = std::mem::replace(&mut self.page, p);
            self.forward.push(old);
            self.load_page(cx);
            cx.notify();
        }
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.forward.pop() {
            let old = std::mem::replace(&mut self.page, p);
            self.back.push(old);
            self.load_page(cx);
            cx.notify();
        }
    }

    /// A cover's base color; loaded in the background on first use.
    pub fn tint(&mut self, url: Option<&str>, cx: &mut Context<Self>) -> Option<Hsla> {
        let url = url?;
        if let Some(c) = self.tints.get(url) {
            return *c;
        }
        if self.tints.len() > 300 {
            self.tints.clear();
        }
        self.tints.insert(url.to_string(), None);
        let key = url.to_string();
        cx.spawn(async move |this, cx| {
            let c = crate::tint::of(key.clone()).await;
            if c.is_some() {
                this.update(cx, |this, cx| {
                    this.tints.insert(key, c);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        None
    }

    /// Loads the current page's data.
    pub fn load_page(&mut self, cx: &mut Context<Self>) {
        self.expanded.clear();
        let core = self.core.clone();
        match self.page.clone() {
            Page::Home => {
                self.home = Load::Loading;
                cx.spawn(async move |this, cx| {
                    let r = run(async move { core.home().await }).await;
                    this.update(cx, |this, cx| {
                        this.home = if r.value.is_empty() && !r.errors.is_empty() {
                            Load::Failed(
                                r.errors
                                    .iter()
                                    .map(|e| e.to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            )
                        } else {
                            Load::Ready(r.value)
                        };
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            Page::Search(q) => {
                self.search_res = Load::Loading;
                cx.spawn(async move |this, cx| {
                    let r = run(async move { core.search(&q).await }).await;
                    this.update(cx, |this, cx| {
                        this.search_res = if r.value.is_empty() && !r.errors.is_empty() {
                            Load::Failed(
                                r.errors
                                    .iter()
                                    .map(|e| e.to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            )
                        } else {
                            Load::Ready(r.value)
                        };
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            Page::Browse(r) => {
                self.browse = Load::Loading;
                cx.spawn(async move |this, cx| {
                    let res = run(async move { core.browse(&r).await }).await;
                    this.update(cx, |this, cx| {
                        this.browse = match res {
                            Ok(p) => Load::Ready(p),
                            Err(e) => Load::Failed(e.to_string()),
                        };
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
            Page::Library(_) => self.reload_library(),
            Page::Sources | Page::MySource | Page::About => {}
        }
    }

    pub fn reload_library(&mut self) {
        self.favorites = self.core.store().favorites().unwrap_or_default();
        self.history = self
            .core
            .store()
            .history(500)
            .unwrap_or_default()
            .into_iter()
            .map(|(s, _)| s)
            .collect();
    }

    // ---------- Favorites ----------

    pub fn is_favorite(&self, song: &Song) -> bool {
        self.core.store().is_favorite(&song.key)
    }

    pub fn toggle_favorite(&mut self, song: &Song, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.core.store();
        let res = if store.is_favorite(&song.key) {
            store.remove_favorite(&song.key)
        } else {
            store.add_favorite(song)
        };
        if let Err(e) = res {
            window.push_notification(t!("Saving failed: {}", e), cx);
        }
        if matches!(self.page, Page::Library(_)) {
            self.reload_library();
        }
        cx.notify();
    }

    // ---------- Playback ----------

    /// Plays `list` from position `start` (the list becomes the queue).
    pub fn play_list(
        &mut self,
        list: Rc<Vec<Song>>,
        start: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pl.queue = (*list).clone();
        self.pl.index = Some(start.min(self.pl.queue.len().saturating_sub(1)));
        self.load_current(None, window, cx);
    }

    pub fn play_index(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix < self.pl.queue.len() {
            self.pl.index = Some(ix);
            self.load_current(None, window, cx);
        }
    }

    pub fn enqueue(&mut self, song: Song, cx: &mut Context<Self>) {
        let at = self.pl.index.map(|i| i + 1).unwrap_or(self.pl.queue.len());
        self.pl.queue.insert(at.min(self.pl.queue.len()), song);
        cx.notify();
    }

    pub fn remove_from_queue(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix >= self.pl.queue.len() || Some(ix) == self.pl.index {
            return;
        }
        self.pl.queue.remove(ix);
        if let Some(i) = self.pl.index
            && ix < i
        {
            self.pl.index = Some(i - 1);
        }
        cx.notify();
    }

    /// Resolves the current song (source choice) and starts it.
    /// `only`: only this source (manual choice).
    pub fn load_current(
        &mut self,
        only: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut song) = self.pl.current().cloned() else {
            return;
        };
        let Some(player) = self.player.clone() else {
            window.push_notification(
                self.player_error
                    .clone()
                    .unwrap_or_else(|| t!("No player available").into()),
                cx,
            );
            return;
        };
        self.pl.token += 1;
        let token = self.pl.token;
        self.pl.loading = true;
        self.pl.pos = 0.0;
        self.pl.dur = song.dur.unwrap_or(0.0);
        self.pl.paused = false;
        let core = self.core.clone();
        let skip = self.pl.failed.clone();
        let start_at = 0.0;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move {
                let r = core.resolve(&mut song, only.as_deref(), &skip).await;
                (r, song)
            })
            .await;
            this.update_in(cx, |this, window, cx| {
                if this.pl.token != token {
                    return; // another song was picked in the meantime
                }
                let (r, song) = res;
                if let Some(i) = this.pl.index
                    && let Some(q) = this.pl.queue.get_mut(i)
                {
                    q.alts = song.alts.clone();
                }
                match r {
                    Ok(stream) => {
                        this.pl.src = Some((stream.src.clone(), stream.src_name.clone()));
                        if let Some(m) = &mut this.media {
                            m.set_track(
                                &song.title,
                                &song.subtitle(),
                                song.album.as_ref().map(|a| a.name.as_str()),
                                song.thumb.as_deref(),
                                song.dur,
                            );
                        }
                        if let Err(e) = player.load(&stream.url, start_at, false) {
                            window.push_notification(t!("Playback failed: {}", e), cx);
                        }
                        let _ = this.core.store().push_history(&song);
                    }
                    Err(e) => {
                        this.pl.loading = false;
                        window.push_notification(format!("“{}”: {e}", song.title), cx);
                        this.pl.failed.clear();
                        this.advance(1, false, window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Forward/back in the queue.
    pub fn advance(&mut self, delta: i64, user: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.pl.index else { return };
        if delta < 0 && self.pl.pos > 3.0 && user {
            // As usual: first back to the start of the song
            if let Some(p) = &self.player {
                let _ = p.seek(0.0);
            }
            return;
        }
        if !user && self.pl.repeat == Repeat::One {
            self.load_current(None, window, cx);
            return;
        }
        let mut next = i as i64 + delta;
        if self.pl.repeat == Repeat::All && !self.pl.queue.is_empty() {
            next = next.rem_euclid(self.pl.queue.len() as i64);
        }
        if next < 0 || next as usize >= self.pl.queue.len() {
            if !user {
                self.pl.loading = false;
                self.pl.paused = true;
                if let Some(p) = &self.player {
                    let _ = p.stop();
                }
                cx.notify();
            }
            return;
        }
        self.pl.failed.clear();
        self.pl.index = Some(next as usize);
        self.load_current(None, window, cx);
    }

    /// Shuffle: shuffles the songs after the current one.
    pub fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.pl.shuffle = !self.pl.shuffle;
        if self.pl.shuffle {
            let start = self.pl.index.map(|i| i + 1).unwrap_or(0);
            let len = self.pl.queue.len();
            shuffle(&mut self.pl.queue[start.min(len)..]);
        }
        cx.notify();
    }

    /// Play a whole list shuffled.
    pub fn play_shuffled(
        &mut self,
        list: Rc<Vec<Song>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut v = (*list).clone();
        shuffle(&mut v);
        self.pl.shuffle = true;
        self.play_list(Rc::new(v), 0, window, cx);
    }

    pub fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.pl.repeat = match self.pl.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        cx.notify();
    }

    pub fn toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pl.index.is_none() {
            return;
        }
        if self.pl.loading || self.pl.src.is_some() {
            if let Some(p) = &self.player {
                let _ = p.toggle_pause();
            }
        } else {
            self.load_current(None, window, cx);
        }
    }

    /// Manually pick another source for the current song.
    pub fn switch_source(&mut self, src: String, window: &mut Window, cx: &mut Context<Self>) {
        self.pl.failed.clear();
        self.load_current(Some(src), window, cx);
    }

    fn on_player_event(&mut self, ev: PlayerEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            PlayerEvent::Loading => self.pl.loading = true,
            PlayerEvent::Loaded => {
                self.pl.loading = false;
                if let Some(m) = &mut self.media {
                    m.set_state(Some(!self.pl.paused), 0.0);
                }
            }
            PlayerEvent::Buffering(b) => self.pl.loading = b,
            PlayerEvent::Paused(p) => {
                self.pl.paused = p;
                if let Some(m) = &mut self.media {
                    m.set_state(Some(!p), self.pl.pos);
                }
            }
            PlayerEvent::Duration(d) => self.pl.dur = d,
            PlayerEvent::Position(p) => {
                if self.scrubbing {
                    return;
                }
                self.pl.pos = p;
                let v = if self.pl.dur > 0.0 {
                    (p / self.pl.dur * 1000.0) as f32
                } else {
                    0.0
                };
                self.seek.update(cx, |s, cx| s.set_value(v, window, cx));
            }
            PlayerEvent::Ended => {
                // End: next song, otherwise load radio based on the last song
                let last = self.pl.index.is_some_and(|i| i + 1 >= self.pl.queue.len());
                if last {
                    self.fill_radio(window, cx);
                } else {
                    self.advance(1, false, window, cx);
                }
            }
            PlayerEvent::Failed(msg) => {
                // Source failed: try the next source at the same position
                if let Some((src, name)) = self.pl.src.take() {
                    self.pl.failed.push(src);
                    window.push_notification(t!("{}: {} – trying next source", name, msg), cx);
                }
                self.load_current(None, window, cx);
            }
        }
        cx.notify();
    }

    fn on_os_command(&mut self, c: muzic_os::Command, window: &mut Window, cx: &mut Context<Self>) {
        use muzic_os::Command as C;
        match c {
            C::Toggle => self.toggle_play(window, cx),
            C::Play if self.pl.paused => self.toggle_play(window, cx),
            C::Pause if !self.pl.paused => self.toggle_play(window, cx),
            C::Play | C::Pause => {}
            C::Next => self.advance(1, true, window, cx),
            C::Prev => self.advance(-1, true, window, cx),
            C::Stop => {
                if let Some(p) = &self.player {
                    let _ = p.set_paused(true);
                }
            }
            C::SeekTo(t) => {
                if let Some(p) = &self.player {
                    let _ = p.seek(t);
                }
            }
            C::SeekBy(d) => {
                if let Some(p) = &self.player {
                    let _ = p.seek((self.pl.pos + d).max(0.0));
                }
            }
            C::Show => window.activate_window(),
            C::Quit => cx.quit(),
        }
    }

    /// Append similar songs when the queue runs out.
    fn fill_radio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(song) = self.pl.current().cloned() else {
            return;
        };
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let more = run(async move { core.radio(&song).await }).await;
            this.update_in(cx, |this, window, cx| {
                let known: std::collections::HashSet<String> =
                    this.pl.queue.iter().map(|s| s.key.clone()).collect();
                let new: Vec<Song> = more
                    .into_iter()
                    .filter(|s| !known.contains(&s.key))
                    .take(25)
                    .collect();
                if new.is_empty() {
                    this.advance(1, false, window, cx);
                } else {
                    this.pl.queue.extend(new);
                    this.advance(1, false, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    // ---------- Sources ----------

    pub fn add_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.add_url.read(cx).value().trim().to_string();
        let pw = self.add_pw.read(cx).value().trim().to_string();
        if url.is_empty() || self.adding {
            return;
        }
        self.add_source_url(url, pw, window, cx);
    }

    pub fn add_source_url(
        &mut self,
        url: String,
        pw: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adding = true;
        let core = self.core.clone();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move {
                let r = core.add(&url, Some(&pw)).await;
                if let Ok(s) = &r {
                    core.check(&s.id).await;
                }
                r
            })
            .await;
            this.update_in(cx, |this, window, cx| {
                this.adding = false;
                match res {
                    Ok(s) => {
                        window.push_notification(t!("Added “{}”", s.name), cx);
                        this.add_url
                            .update(cx, |st, cx| st.set_value("", window, cx));
                        this.add_pw
                            .update(cx, |st, cx| st.set_value("", window, cx));
                    }
                    Err(e) => window.push_notification(e.to_string(), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn check_source(&mut self, id: String, cx: &mut Context<Self>) {
        let core = self.core.clone();
        cx.background_spawn(run(async move {
            core.check(&id).await;
        }))
        .detach();
    }

    pub fn move_source(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        self.core.move_to(id, to);
        cx.notify();
    }

    pub fn sources(&self) -> Vec<SourceConfig> {
        self.core.all()
    }

    pub fn copy(&self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        window.push_notification(t!("Copied"), cx);
    }

    /// Switches the UI language; inputs keep their text, only placeholders change.
    pub fn set_language(&mut self, german: bool, window: &mut Window, cx: &mut Context<Self>) {
        crate::i18n::set_german(self.core.store(), german);
        for (input, text) in [
            (&self.search, t!("Search songs, albums, artists")),
            (&self.add_url, t!("Source address, e.g. music.example.org")),
            (&self.add_pw, t!("Password (if needed)")),
        ] {
            input.update(cx, |s, cx| s.set_placeholder(text, window, cx));
        }
        for input in self.repo.passwords.values() {
            input.update(cx, |s, cx| {
                s.set_placeholder(t!("Password (recommended for the tunnel)"), window, cx)
            });
        }
        cx.notify();
    }
}

/// Window handle for the media keys on Windows.
fn window_hwnd(window: &Window) -> Option<*mut std::ffi::c_void> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window)
            .ok()
            .map(|h| h.as_raw())
        {
            Some(RawWindowHandle::Win32(h)) => Some(h.hwnd.get() as *mut std::ffi::c_void),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

/// Fisher-Yates with xorshift, without an extra dependency.
fn shuffle<T>(v: &mut [T]) {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
        | 1;
    for i in (1..v.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        v.swap(i, (seed % (i as u64 + 1)) as usize);
    }
}

pub fn songs_of(items: &[Item]) -> Rc<Vec<Song>> {
    Rc::new(
        items
            .iter()
            .filter_map(|i| match i {
                Item::Song(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
    )
}
