//! App state and logic: pages, playback, sources.

use std::time::{Duration, Instant};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::WindowExt;
use gpui_kit::*;
use muzic_core::sync::SyncStatus;
use muzic_core::{BrowsePage, Card, Item, Muzic, Playlist, Ref, Section, Song, SourceConfig};
use muzic_player::{Event as PlayerEvent, Player};

use crate::rt::run;
use crate::t;

actions!(muzic, [PlayPause, NextTrack, PrevTrack, FocusSearch, GoBack, GoForward, ToggleFullscreen]);

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Home,
    Search(String),
    Browse(Ref),
    Library(LibraryTab),
    Playlist(i64),
    Sources,
    MySource,
    Settings,
    About,
}

/// Order of the songs on a playlist page (the stored order stays).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlSort {
    #[default]
    Custom,
    Title,
    Artist,
    Length,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryTab {
    /// Favorite songs
    Saved,
    History,
    /// The "Library" tile: own playlists and saved playlist pages, saved albums, saved artists
    Playlists,
    Albums,
    Artists,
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
    /// Codec and bitrate of that source's stream, e.g. “opus 160k”; empty if it says neither.
    pub quality: String,
    pub failed: Vec<String>,
    /// Songs in a row that could not be loaded; playback stops at 3.
    errors: u32,
    /// The current stream allows no crossfade (`Stream::exclusive`).
    exclusive: bool,
    /// Another player took the (exclusive) source: paused, and play asks the source again.
    taken: bool,
    pub volume: f64,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// Where the restored song continues (queue from the last run); 0 otherwise.
    resume_at: f64,
    token: u64,
}

/// Queue of the last run, so playback can continue after a restart.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct SavedQueue {
    queue: Vec<Song>,
    index: Option<usize>,
    pos: f64,
}

const KEY_QUEUE: &str = "queue";
const KEY_NP_LYRICS: &str = "npLyrics";

/// Sliders of the equalizer dialog (#66), created once.
pub struct FxUi {
    pub bands: Vec<Entity<SliderState>>,
    pub speed: Entity<SliderState>,
    pub pitch: Entity<SliderState>,
    pub reverb: Entity<SliderState>,
    pub echo: Entity<SliderState>,
    pub distortion: Entity<SliderState>,
    pub crossfade: Entity<SliderState>,
    pub preset_name: Entity<InputState>,
}
const KEY_LYRICS_PICK: &str = "lyricsPick";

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
    /// Counts search input changes; only the last one searches.
    search_gen: u64,
    pub browse: Load<BrowsePage>,
    pub favorites: Vec<Song>,
    /// Saved album, artist and playlist pages, newest first
    pub saved: Vec<Card>,
    pub history: Vec<Song>,
    pub playlists: Vec<Playlist>,
    /// Songs of the open playlist page
    pub playlist_songs: Vec<Song>,
    pub new_playlist: Entity<InputState>,
    pub import_url: Entity<InputState>,
    pub importing: bool,
    /// Search field and order on the playlist page
    pub pl_filter: Entity<InputState>,
    /// Name field while renaming the open playlist
    pub pl_name: Entity<InputState>,
    pub renaming: bool,
    pub pl_sort: PlSort,
    /// Playlist whose songs are being looked up in the sources
    matching: Option<i64>,
    /// Rows of the open playlist near the screen, and a counter that drops outdated lookups after scrolling
    pub vis: (usize, usize),
    vis_gen: u64,

    pub search: Entity<InputState>,
    pub add_url: Entity<InputState>,
    pub add_pw: Entity<InputState>,
    pub adding: bool,
    /// Account on the Sources page: address, code, where a code was sent to (and whether it is
    /// for deleting the account), message, whether the backend offers accounts
    pub acct_email: Entity<InputState>,
    pub acct_code: Entity<InputState>,
    pub acct_sent: Option<(String, bool)>,
    pub acct_busy: bool,
    pub acct_msg: Option<String>,
    pub acct_available: Option<bool>,
    /// Backend address on the Sources page and the result of the last check
    pub backend_url: Entity<InputState>,
    pub backend_msg: Option<String>,

    pub player: Option<Arc<Player>>,
    pub player_error: Option<String>,
    pub pl: PlayerUi,
    pub seek: Entity<SliderState>,
    pub volume: Entity<SliderState>,
    pub scrubbing: bool,
    pub show_queue: bool,
    /// Full-screen “Now playing” view
    pub now_playing: bool,
    /// Equalizer and effects (#66), saved per device
    pub fx: muzic_core::fx::AudioFx,
    pub fx_ui: FxUi,
    /// Volume may go up to 1000 %
    pub boost: bool,
    /// Download dialog: apply the current equalizer and effects
    pub dl_fx: bool,
    /// When the volume last went to mpv (throttles dragging)
    vol_sent: Instant,
    /// Filter chain and speed last handed to mpv (rebuilding the chain blocks and drops audio)
    fx_applied: (String, f64),
    /// Crossfade: volume factor last applied
    pub fade: f64,
    /// “Now playing” shows the lyrics instead of the queue (#31, kept)
    pub np_lyrics: bool,
    /// Lyrics of `lyrics_for` (song key, candidate)
    pub lyrics: Load<Option<muzic_core::api::Lyrics>>,
    pub lyrics_for: Option<(String, u32)>,
    /// Chosen candidate per song ("wrong lyrics" → next one)
    pub lyrics_pick: std::collections::HashMap<String, u32>,
    pub lyrics_scroll: ScrollHandle,
    /// Lyrics auto-scroll: offset last set, when the user last scrolled, last frame
    pub lyrics_glide: std::cell::Cell<(f32, Option<Instant>, Instant)>,
    /// “Now playing” layout: 0 = player centred (lyrics loading), 1 = beside lyrics or queue; last frame
    pub np_slide: std::cell::Cell<(f32, Instant)>,
    /// When `pl.pos` was last set, to move the lyrics on between position events
    pub pos_at: std::time::Instant,
    pub forward: Vec<Page>,
    /// Base colors of covers (None = loading or no color)
    pub tints: std::collections::HashMap<String, Option<Hsla>>,
    /// Expanded song lists (“Show all”), key `scope-index`
    pub expanded: std::collections::HashSet<String>,

    pub repo: crate::repo::RepoUi,
    /// Check for updates at start; newer version found
    pub update_check: bool,
    pub update: Option<crate::update::Update>,
    pub update_busy: bool,
    /// Installing an update: download progress 0.0–1.0
    pub update_progress: Option<f32>,

    media: Option<muzic_os::MediaKeys>,
    _tray: Option<muzic_os::Tray>,
    _subs: Vec<Subscription>,
    _tasks: Vec<Task<()>>,
}

const KEY_VOLUME: &str = "volume";
const KEY_BOOST: &str = "volumeBoost";

impl MuzicApp {
    pub fn new(core: Muzic, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::i18n::init(core.store());
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search songs, albums, artists")));
        let add_url = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Source address, e.g. music.example.org")));
        let add_pw = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Password (if needed)")).masked(true));
        let backend_url = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Backend address (empty = off)")).default_value(core.backend().url()));
        let acct_email = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Email address")));
        let acct_code = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Code from the mail")));
        let (np_lyrics, lyrics_pick) = (core.store().get(KEY_NP_LYRICS).unwrap_or(false), core.store().get(KEY_LYRICS_PICK).unwrap_or_default());
        let new_playlist = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Name of the new playlist")));
        let import_url = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Link to a playlist, album or song")));
        let pl_filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search in playlist")));
        let pl_name = cx.new(|cx| InputState::new(window, cx));
        let boost: bool = core.store().get(KEY_BOOST).unwrap_or(false);
        let volume_val: f64 = core.store().get::<f64>(KEY_VOLUME).unwrap_or(80.0).min(if boost { 1000.0 } else { 100.0 });
        let seek = cx.new(|_| SliderState::new().min(0.).max(1000.).step(1.));
        let volume = cx.new(|_| SliderState::new().min(0.).max(if boost { 1000. } else { 100. }).step(1.).default_value(volume_val as f32));

        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(&search, window, |this, state, ev: &InputEvent, _window, cx| {
            if let InputEvent::Change = ev {
                // Results while typing, once the input rests for a moment
                this.search_gen += 1;
                let (ticket, q) = (this.search_gen, state.read(cx).value().trim().to_string());
                if q.chars().count() >= 2 {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(350)).await;
                        this.update(cx, |this, cx| {
                            if this.search_gen == ticket {
                                this.live_search(q, cx);
                            }
                        })
                        .ok();
                    })
                    .detach();
                }
            }
            if let InputEvent::PressEnter { .. } = ev {
                this.search_gen += 1;
                let q = state.read(cx).value().trim().to_string();
                if !q.is_empty() {
                    this.navigate(Page::Search(q), cx);
                }
            }
        }));
        subs.push(cx.subscribe_in(&add_url, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.add_source(window, cx);
            }
        }));
        subs.push(cx.subscribe_in(&backend_url, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.save_backend(cx);
            }
        }));
        subs.push(cx.subscribe_in(&acct_email, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.send_code(cx);
            }
        }));
        subs.push(cx.subscribe_in(&acct_code, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.submit_code(cx);
            }
        }));
        subs.push(cx.subscribe_in(&new_playlist, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.create_playlist(window, cx);
            }
        }));
        subs.push(cx.subscribe_in(&import_url, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.import_link(window, cx);
            }
        }));
        subs.push(cx.subscribe_in(&pl_name, window, |this, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.rename_playlist(cx);
            }
        }));
        subs.push(cx.subscribe_in(&pl_filter, window, |_, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        }));
        subs.push(cx.subscribe_in(&seek, window, |this, _, ev: &SliderEvent, _, cx| match ev {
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
        }));
        subs.push(cx.subscribe_in(&volume, window, |this, _, ev: &SliderEvent, _, cx| {
            let v = match ev {
                SliderEvent::Change(v) | SliderEvent::Release(v) => v.start() as f64,
            };
            this.pl.volume = v;
            // While dragging at most every 40 ms: each call waits for mpv on the UI thread
            let release = matches!(ev, SliderEvent::Release(_));
            if let Some(p) = &this.player
                && (release || this.vol_sent.elapsed() >= Duration::from_millis(40))
            {
                let _ = p.set_volume(v * this.fade);
                this.vol_sent = Instant::now();
            }
            if release {
                let _ = this.core.store().set(KEY_VOLUME, &v);
            }
            cx.notify();
        }));

        let fx: muzic_core::fx::AudioFx = core.store().get(muzic_core::fx::KEY).unwrap_or_default();
        let slider = |cx: &mut Context<Self>, min: f32, max: f32, step: f32, v: f32| cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(v));
        let fx_ui = FxUi {
            bands: fx.eq.iter().map(|g| slider(cx, -12., 12., 0.5, *g)).collect(),
            speed: slider(cx, 50., 200., 5., fx.speed * 100.),
            pitch: slider(cx, -12., 12., 1., fx.pitch),
            reverb: slider(cx, 0., 100., 1., fx.reverb),
            echo: slider(cx, 0., 100., 1., fx.echo),
            distortion: slider(cx, 0., 100., 1., fx.distortion),
            crossfade: slider(cx, 0., 12., 1., fx.crossfade),
            preset_name: cx.new(|cx| InputState::new(window, cx).placeholder(t!("Name of the preset"))),
        };
        for (i, b) in fx_ui.bands.iter().enumerate() {
            subs.push(cx.subscribe_in(b, window, move |this, _, ev: &SliderEvent, _, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = ev;
                this.fx.eq[i] = v.start();
                this.fx.preset.clear();
                this.slide_fx(ev, cx);
            }));
        }
        #[allow(clippy::type_complexity)]
        let knobs: [(&Entity<SliderState>, fn(&mut muzic_core::fx::AudioFx, f32)); 6] = [
            (&fx_ui.speed, |f, v| f.speed = v / 100.),
            (&fx_ui.pitch, |f, v| f.pitch = v),
            (&fx_ui.reverb, |f, v| f.reverb = v),
            (&fx_ui.echo, |f, v| f.echo = v),
            (&fx_ui.distortion, |f, v| f.distortion = v),
            (&fx_ui.crossfade, |f, v| f.crossfade = v),
        ];
        for (k, set) in knobs {
            subs.push(cx.subscribe_in(k, window, move |this, _, ev: &SliderEvent, _, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = ev;
                set(&mut this.fx, v.start());
                this.slide_fx(ev, cx);
            }));
        }

        // Start the player; events reach the UI through a channel.
        let (tx, rx) = async_channel::unbounded::<PlayerEvent>();
        let (player, player_error) = match Player::new(move |e| {
            let _ = tx.send_blocking(e);
        }) {
            Ok(p) => {
                let _ = p.set_volume(volume_val);
                let _ = p.set_af(&muzic_player::with_boost(&fx.mpv_af(), boost));
                let _ = p.set_speed(fx.mpv_speed());
                (Some(Arc::new(p)), None)
            }
            Err(e) => (None, Some(e.to_string())),
        };
        let mut tasks = Vec::new();
        tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok(ev) = rx.recv().await {
                if this.update_in(cx, |this, window, cx| this.on_player_event(ev, window, cx)).is_err() {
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
                let up = this.update(cx, |this, cx| {
                    this.reload_library();
                    // Presets may have come from another device
                    if let Some(f) = this.core.store().get::<muzic_core::fx::AudioFx>(muzic_core::fx::KEY) {
                        this.fx.custom = f.custom;
                    }
                    cx.notify();
                });
                if !ok.0 || up.is_err() {
                    break;
                }
            }
        }));

        // Sync: a few seconds after a change of the library, and every 5 minutes
        let sync_core = core.clone();
        tasks.push(cx.background_spawn(run(async move {
            let mut last: Option<std::time::Instant> = None;
            loop {
                if sync_core.needs_sync() || last.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(300)) {
                    let _ = sync_core.sync_now().await;
                    last = Some(std::time::Instant::now());
                }
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        })));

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
                if this.update_in(cx, |this, window, cx| this.on_os_command(c, window, cx)).is_err() {
                    break;
                }
            }
        }));

        // The hostable sources: newest releases from GitHub, otherwise the list from the last start
        let sources_dir = muzic_core::Store::default_dir().unwrap_or_else(std::env::temp_dir).join("sources");
        let sources_err = crate::rt::rt().block_on(muzic_host::sources::load(&sources_dir, &crate::repo::source_lists(&core))).err().map(|e| e.to_string());
        let repo = crate::repo::RepoUi::new(&core, sources_err, window, cx);
        let update_check = crate::update::enabled(core.store());

        // On quit, stop all child processes (sources, tunnels) right away
        subs.push(cx.on_app_quit(|this: &mut MuzicApp, _cx| {
            this.save_queue();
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
            search_gen: 0,
            browse: Load::Idle,
            favorites: Vec::new(),
            saved: Vec::new(),
            history: Vec::new(),
            playlists: Vec::new(),
            playlist_songs: Vec::new(),
            new_playlist,
            import_url,
            importing: false,
            pl_filter,
            pl_name,
            renaming: false,
            pl_sort: PlSort::Custom,
            matching: None,
            vis: (usize::MAX, 0),
            vis_gen: 0,
            search,
            add_url,
            add_pw,
            adding: false,
            acct_email,
            acct_code,
            acct_sent: None,
            acct_busy: false,
            acct_msg: None,
            acct_available: None,
            backend_url,
            backend_msg: None,
            player,
            player_error,
            pl: PlayerUi { volume: volume_val, ..Default::default() },
            seek,
            volume,
            scrubbing: false,
            show_queue: false,
            now_playing: false,
            np_lyrics,
            fx_applied: (muzic_player::with_boost(&fx.mpv_af(), boost), fx.mpv_speed()),
            fx,
            fx_ui,
            boost,
            dl_fx: false,
            vol_sent: Instant::now(),
            fade: 1.0,
            lyrics: Load::Idle,
            lyrics_for: None,
            lyrics_pick,
            lyrics_scroll: ScrollHandle::new(),
            lyrics_glide: std::cell::Cell::new((0.0, None, Instant::now())),
            np_slide: std::cell::Cell::new((1.0, Instant::now())),
            pos_at: std::time::Instant::now(),
            forward: Vec::new(),
            tints: Default::default(),
            expanded: Default::default(),
            repo,
            update_check,
            update: None,
            update_busy: false,
            update_progress: None,
            media,
            _tray: tray,
            _subs: subs,
            _tasks: tasks,
        };
        app.focus.focus(window, cx);
        if let Some(q) = app.core.store().get::<SavedQueue>(KEY_QUEUE).filter(|q| q.index.is_some_and(|i| i < q.queue.len())) {
            app.pl.queue = q.queue;
            app.pl.index = q.index;
            app.pl.pos = q.pos;
            app.pl.resume_at = q.pos;
            app.pl.paused = true;
        }
        app.load_page(cx);
        app.init_repo(window, cx);
        if app.update_check {
            app.check_update(false, window, cx);
        }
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
            self.renaming = false;
            self.forward.clear();
            let old = std::mem::replace(&mut self.page, page);
            self.back.push(old);
            if self.back.len() > 50 {
                self.back.remove(0);
            }
        }
        if self.page == Page::Settings {
            self.check_backend(cx);
        }
        self.load_page(cx);
        cx.notify();
    }

    /// Search while typing: one history entry per search, later letters replace it.
    fn live_search(&mut self, q: String, cx: &mut Context<Self>) {
        if self.page == Page::Search(q.clone()) {
            return;
        }
        if matches!(self.page, Page::Search(_)) {
            self.page = Page::Search(q);
            self.load_page(cx);
            cx.notify();
        } else {
            self.navigate(Page::Search(q), cx);
        }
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
                            Load::Failed(r.errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))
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
                            Load::Failed(r.errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))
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
            Page::Playlist(id) => {
                self.reload_library();
                self.vis = (usize::MAX, 0);
                let _ = id;
            }
            Page::Sources | Page::MySource | Page::Settings | Page::About => {}
        }
    }

    pub fn reload_library(&mut self) {
        self.favorites = self.core.store().favorites().unwrap_or_default();
        self.saved = self.core.store().saved_at().unwrap_or_default().into_iter().map(|(c, _)| c).collect();
        self.history = self.core.store().history(500).unwrap_or_default().into_iter().map(|(s, _)| s).collect();
        self.playlists = self.core.store().playlists().unwrap_or_default();
        if let Page::Playlist(id) = self.page {
            self.playlist_songs = self.core.store().playlist_songs(id).unwrap_or_default();
        }
    }

    /// Saves or removes an album, artist or playlist page in the library.
    pub fn toggle_saved_page(&mut self, card: Card, cx: &mut Context<Self>) {
        let store = self.core.store();
        let r = if store.is_saved(&card.r#ref) { store.unsave(&card.r#ref) } else { store.save_card(&card, muzic_core::store::now()) };
        if let Err(e) = r {
            eprintln!("Saving the page failed: {e}");
        }
        self.reload_library();
        cx.notify();
    }

    // ---------- Account and sync (Sources page) ----------

    /// Runs an account action in the background and shows its result.
    fn acct_task<F, Fut>(&mut self, cx: &mut Context<Self>, f: F, done: impl FnOnce(&mut Self, Result<(), String>) + 'static)
    where
        F: FnOnce(Muzic) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Result<(), muzic_core::Error>> + Send + 'static,
    {
        if self.acct_busy {
            return;
        }
        self.acct_busy = true;
        self.acct_msg = None;
        let core = self.core.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = run(async move { f(core).await.map_err(|e| e.to_string()) }).await;
            this.update(cx, |this, cx| {
                this.acct_busy = false;
                done(this, r);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn acct_error(e: &str) -> String {
        match e {
            "invalid code" => t!("Wrong or expired code").into(),
            "too many requests" => t!("Too many tries, please wait a bit").into(),
            "invalid email" => t!("This is not an email address").into(),
            e => t!("That didn't work: {}", e),
        }
    }

    pub fn send_code(&mut self, cx: &mut Context<Self>) {
        let email = self.acct_email.read(cx).value().trim().to_string();
        if email.is_empty() {
            return;
        }
        let e2 = email.clone();
        self.acct_task(cx, move |core| async move { core.send_code(&e2).await }, move |this, r| match r {
            Ok(()) => this.acct_sent = Some((email, false)),
            Err(e) => this.acct_msg = Some(Self::acct_error(&e)),
        });
    }

    /// The code was entered: log in, or delete the account.
    pub fn submit_code(&mut self, cx: &mut Context<Self>) {
        let Some((email, delete)) = self.acct_sent.clone() else { return };
        let code = self.acct_code.read(cx).value().trim().to_string();
        if code.is_empty() {
            return;
        }
        self.acct_task(
            cx,
            move |core| async move { if delete { core.delete_account(&code).await } else { core.login(&email, &code).await } },
            move |this, r| match r {
                Ok(()) => {
                    this.acct_sent = None;
                    this.acct_msg = Some(if delete { t!("Account deleted").into() } else { t!("Logged in. Your library is synced.").into() });
                    this.reload_library();
                }
                Err(e) => this.acct_msg = Some(Self::acct_error(&e)),
            },
        );
    }

    pub fn logout(&mut self, cx: &mut Context<Self>) {
        self.acct_task(
            cx,
            |core| async move {
                core.logout().await;
                Ok(())
            },
            |this, _| this.acct_msg = Some(t!("Logged out. Your library stays on this device.").into()),
        );
    }

    /// First step of deleting the account: a code goes to the account's address.
    pub fn start_delete_account(&mut self, cx: &mut Context<Self>) {
        let Some(email) = self.core.account().map(|a| a.email) else { return };
        let e2 = email.clone();
        self.acct_task(cx, move |core| async move { core.send_code(&e2).await }, move |this, r| match r {
            Ok(()) => this.acct_sent = Some((email, true)),
            Err(e) => this.acct_msg = Some(Self::acct_error(&e)),
        });
    }

    pub fn sync_now(&mut self, cx: &mut Context<Self>) {
        self.acct_task(cx, |core| async move { core.sync_now().await }, |this, r| {
            if let Err(e) = r {
                this.acct_msg = Some(Self::acct_error(&e));
            }
        });
    }

    /// Line under the account: state of the last sync.
    pub fn sync_line(&self) -> Option<String> {
        match self.core.sync_status() {
            SyncStatus::Idle => None,
            SyncStatus::Syncing => Some(t!("Syncing …").into()),
            SyncStatus::Ok(at) => {
                let ago = (muzic_core::store::now() - at).max(0) / 60;
                Some(if ago == 0 { t!("Synced just now").into() } else { t!("Synced {} min ago", ago) })
            }
            SyncStatus::Failed(e) => Some(t!("Sync failed: {}", e)),
        }
    }

    // ---------- Library file (docs/SONG-FORMAT.md) ----------

    pub fn export_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_new_path(&std::env::home_dir().unwrap_or_default(), Some("muzicstream-library.json"));
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let res = muzic_core::library::export(core.store(), &core.all())
                .and_then(|json| std::fs::write(&path, json).map_err(|e| muzic_core::Error::Store(e.to_string())));
            this.update_in(cx, |_, window, cx| {
                let msg = match res {
                    Ok(()) => t!("Library saved to {}", path.display()),
                    Err(e) => t!("Saving failed: {}", e),
                };
                window.push_notification(msg, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Saves a song as a file: as the source delivers it (lossless, nothing re-encoded), or with
    /// the current equalizer and effects applied as FLAC (lossless after the effects).
    pub fn download(&mut self, song: Song, with_fx: bool, window: &mut Window, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let (af, speed) = (self.fx.mpv_af(), self.fx.mpv_speed());
        window.push_notification(t!("Preparing download …"), cx);
        cx.spawn_in(window, async move |this, cx| {
            let mut s = song.clone();
            let stream = match run(async move { core.resolve(&mut s, None, &[]).await }).await {
                Ok(st) => st,
                Err(e) => {
                    this.update_in(cx, |_, w, cx| w.push_notification(t!("Download failed: {}", e), cx)).ok();
                    return;
                }
            };
            if stream.exclusive {
                this.update_in(cx, |_, w, cx| w.push_notification(t!("Recorded in real time: this can take as long as the song"), cx)).ok();
            }
            let ext = if with_fx { "flac" } else { file_ext(stream.mime.as_deref(), stream.codec.as_deref()) };
            let name: String = format!("{} - {}.{ext}", song.subtitle(), song.title).chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect();
            let dir = std::env::home_dir().map(|h| h.join("Downloads")).filter(|d| d.is_dir()).or_else(std::env::home_dir).unwrap_or_default();
            let Ok(rx) = this.update(cx, |_, cx| cx.prompt_for_new_path(&dir, Some(&name))) else { return };
            let Ok(Ok(Some(path))) = rx.await else { return };
            let p = path.clone();
            let res: Result<(), String> = if with_fx {
                let url = stream.url.clone();
                run(async move { tokio::task::spawn_blocking(move || muzic_player::render(&url, &p, &af, speed).map_err(|e| e.to_string())).await.unwrap_or_else(|e| Err(e.to_string())) }).await
            } else {
                let http = this.update(cx, |this, _| this.core.http().clone()).ok();
                let url = stream.url.clone();
                run(async move {
                    let Some(http) = http else { return Err("closed".to_string()) };
                    let mut r = http.get(&url).send().await.map_err(|e| e.to_string())?;
                    if !r.status().is_success() {
                        let status = r.status();
                        let v: serde_json::Value = r.json().await.unwrap_or_default();
                        return Err(v["error"].as_str().map_or_else(|| status.to_string(), str::to_string));
                    }
                    let mut f = tokio::fs::File::create(&p).await.map_err(|e| e.to_string())?;
                    while let Some(chunk) = r.chunk().await.map_err(|e| e.to_string())? {
                        tokio::io::AsyncWriteExt::write_all(&mut f, &chunk).await.map_err(|e| e.to_string())?;
                    }
                    tokio::io::AsyncWriteExt::flush(&mut f).await.map_err(|e| e.to_string())
                })
                .await
            };
            if res.is_err() {
                let _ = std::fs::remove_file(&path);
            }
            this.update_in(cx, |_, w, cx| {
                w.push_notification(
                    match res {
                        Ok(()) => t!("Saved to {}", path.display()),
                        Err(e) => t!("Download failed: {}", e),
                    },
                    cx,
                )
            })
            .ok();
        })
        .detach();
    }

    pub fn import_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(t!("Import").into()) });
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let res = std::fs::read_to_string(&path)
                .map_err(|e| muzic_core::Error::Store(e.to_string()))
                .and_then(|json| muzic_core::library::import(core.store(), &core.all(), &json));
            this.update_in(cx, |this, window, cx| {
                let msg = match res {
                    Ok(s) => {
                        this.reload_library();
                        t!("Imported: {} favorites, {} playlists, {} playlist songs, {} plays", s.favorites, s.playlists, s.songs, s.history)
                    }
                    Err(e) => t!("Import failed: {}", e),
                };
                window.push_notification(msg, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------- Equalizer and effects (#66) ----------

    /// Hands the settings to mpv; `save` also stores them (on slider release).
    /// Allows volume up to 1000 %; switched off, anything above 100 % drops to 100 %.
    pub fn set_boost(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.boost = on;
        let _ = self.core.store().set(KEY_BOOST, &on);
        let v = if on { self.pl.volume } else { self.pl.volume.min(100.0) };
        self.volume.update(cx, |s, cx| {
            *s = std::mem::replace(s, SliderState::new()).max(if on { 1000. } else { 100. });
            s.set_value(v as f32, window, cx);
        });
        if v != self.pl.volume {
            self.pl.volume = v;
            let _ = self.core.store().set(KEY_VOLUME, &v);
            if let Some(p) = &self.player {
                let _ = p.set_volume(v * self.fade);
            }
        }
        // Adds or removes the boost filter
        self.apply_fx(false, cx);
    }

    /// While a slider is dragged only the labels follow; the sound changes on release.
    fn slide_fx(&mut self, ev: &SliderEvent, cx: &mut Context<Self>) {
        match ev {
            SliderEvent::Release(_) => self.apply_fx(true, cx),
            SliderEvent::Change(_) => cx.notify(),
        }
    }

    pub fn apply_fx(&mut self, save: bool, cx: &mut Context<Self>) {
        if let Some(p) = &self.player {
            // An exclusive stream comes in real time: it cannot play faster or slower
            let speed = if self.pl.exclusive { 1.0 } else { self.fx.mpv_speed() };
            let af = muzic_player::with_boost(&self.fx.mpv_af(), self.boost);
            if af != self.fx_applied.0 {
                let _ = p.set_af(&af);
                let _ = p.set_volume(self.pl.volume * self.fade);
            }
            if speed != self.fx_applied.1 {
                let _ = p.set_speed(speed);
            }
            self.fx_applied = (af, speed);
        }
        if save {
            let _ = self.core.store().set(muzic_core::fx::KEY, &self.fx);
        }
        cx.notify();
    }

    /// Moves all sliders to `self.fx` (after a preset or reset).
    pub fn sync_fx_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fx = self.fx.clone();
        for (b, g) in self.fx_ui.bands.iter().zip(fx.eq) {
            b.update(cx, |s, cx| s.set_value(g, window, cx));
        }
        for (k, v) in [(&self.fx_ui.speed, fx.speed * 100.), (&self.fx_ui.pitch, fx.pitch), (&self.fx_ui.reverb, fx.reverb), (&self.fx_ui.echo, fx.echo), (&self.fx_ui.distortion, fx.distortion), (&self.fx_ui.crossfade, fx.crossfade)] {
            k.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        self.apply_fx(true, cx);
    }

    /// Crossfade: fades in at the start and out at the end of a song.
    /// shortcut: one mpv instance, so the songs don't overlap; a second player would be needed for that.
    fn crossfade_volume(&mut self) {
        let x = if self.pl.exclusive { 0.0 } else { self.fx.crossfade as f64 };
        let (pos, dur) = (self.pl.pos, self.pl.dur);
        let f = if x > 0.0 && dur > (2.0 * x).max(20.0) { (pos / x).min((dur - pos) / x).clamp(0.0, 1.0) } else { 1.0 };
        if (f - self.fade).abs() > 0.02 || (f == 1.0 && self.fade != 1.0) {
            self.fade = f;
            if let Some(p) = &self.player {
                let _ = p.set_volume(self.pl.volume * f);
            }
        }
    }

    // ---------- Lyrics (#31) ----------

    pub fn set_np_lyrics(&mut self, on: bool, cx: &mut Context<Self>) {
        self.np_lyrics = on;
        let _ = self.core.store().set(KEY_NP_LYRICS, &on);
        cx.notify();
    }

    /// Playback position in ms, moved on since the last position event while playing.
    pub fn pos_ms(&self) -> f64 {
        let extra = if self.pl.paused || self.pl.loading { 0.0 } else { self.pos_at.elapsed().as_secs_f64().min(1.0) };
        (self.pl.pos + extra) * 1000.0
    }

    pub fn seek_ms(&mut self, ms: f64) {
        if let Some(p) = &self.player {
            let _ = p.seek(ms / 1000.0);
        }
    }

    /// Loads the lyrics of the current song when shown and not loaded yet.
    pub fn ensure_lyrics(&mut self, cx: &mut Context<Self>) {
        let Some(song) = self.pl.current().cloned() else { return };
        let n = self.lyrics_pick.get(&song.key).copied().unwrap_or(0);
        let want = (song.key.clone(), n);
        if self.lyrics_for.as_ref() == Some(&want) {
            return;
        }
        self.lyrics_for = Some(want.clone());
        // A new song starts at the top
        self.lyrics_scroll.set_offset(point(px(0.), px(0.)));
        self.lyrics_glide.set((0.0, None, Instant::now()));
        if !self.core.has("lyrics") {
            self.lyrics = Load::Failed(t!("No source with lyrics").into());
            return;
        }
        self.lyrics = Load::Loading;
        let core = self.core.clone();
        cx.spawn(async move |this, cx| {
            let r = run(async move { core.lyrics(&song, n).await }).await;
            this.update(cx, |this, cx| {
                if this.lyrics_for.as_ref() == Some(&want) {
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

    /// "Wrong lyrics": the next candidate, remembered for this song.
    pub fn next_lyrics(&mut self, cx: &mut Context<Self>) {
        let (Some(song), Load::Ready(Some(l))) = (self.pl.current(), &self.lyrics) else { return };
        let n = (l.n + 1) % l.candidates.max(1);
        self.lyrics_pick.insert(song.key.clone(), n);
        let _ = self.core.store().set(KEY_LYRICS_PICK, &self.lyrics_pick);
        self.ensure_lyrics(cx);
        cx.notify();
    }

    // ---------- Playlists ----------

    pub fn create_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.new_playlist.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        match self.core.store().create_playlist(&name, None, None) {
            Ok(id) => {
                self.new_playlist.update(cx, |st, cx| st.set_value("", window, cx));
                self.navigate(Page::Playlist(id), cx);
            }
            Err(e) => window.push_notification(t!("Saving failed: {}", e), cx),
        }
    }

    /// Playlist from a link that a source with the import feature understands.
    pub fn import_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.import_url.read(cx).value().trim().to_string();
        if link.is_empty() || self.importing {
            return;
        }
        let name = Some(self.new_playlist.read(cx).value().trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| t!("Import").to_string());
        self.importing = true;
        cx.notify();
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move {
                let mut p = core.import(&link).await?;
                if p.name.is_empty() {
                    p.name = name;
                }
                if p.songs.is_empty() {
                    return Err(muzic_core::Error::Invalid("No songs found in it".into()));
                }
                Ok((p, 0))
            })
            .await;
            this.update_in(cx, |this, window, cx| this.finish_import(res, window, cx)).ok();
        })
        .detach();
    }

    /// One playlist per chosen M3U or CSV file (#13), e.g. Exportify's Spotify exports.
    pub fn import_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t!("Import").into()) });
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            for path in paths {
                // Exportify names files like "Liked_Songs.csv"
                let name = path.file_stem().map(|n| n.to_string_lossy().replace('_', " ")).unwrap_or_else(|| t!("Import").to_string());
                this.update(cx, |this, cx| {
                    this.importing = true;
                    cx.notify();
                })
                .ok();
                let core = core.clone();
                let res = run(async move {
                    let text = std::fs::read(&path).map_err(|e| muzic_core::Error::Store(e.to_string()))?;
                    let items = muzic_core::listfile::parse(&String::from_utf8_lossy(&text));
                    let (songs, failed) = songs_of_items(&core, &items).await?;
                    Ok::<_, muzic_core::Error>((muzic_core::Imported { name, thumb: None, url: String::new(), songs, truncated: false }, failed))
                })
                .await;
                this.update_in(cx, |this, window, cx| this.finish_import(res, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Saves an imported playlist and opens it.
    fn finish_import(&mut self, res: Result<(muzic_core::Imported, usize), muzic_core::Error>, window: &mut Window, cx: &mut Context<Self>) {
        self.importing = false;
        let store = self.core.store().clone();
        let saved = res.and_then(|(p, failed)| {
            let origin = Some(p.url.as_str()).filter(|u| !u.is_empty());
            let id = store.create_playlist(&p.name, origin, p.thumb.as_deref())?;
            store.add_to_playlist(id, &p.songs)?;
            Ok((id, p, failed))
        });
        match saved {
            Ok((id, p, failed)) => {
                let mut msg = t!("Imported “{}” with {} songs", p.name, p.songs.len());
                if p.truncated {
                    msg = format!("{msg}. {}", t!("The source only read the first songs of the list."));
                }
                if failed > 0 {
                    msg = format!("{msg}. {}", t!("{} songs couldn't be read.", failed));
                }
                self.new_playlist.update(cx, |st, cx| st.set_value("", window, cx));
                self.import_url.update(cx, |st, cx| st.set_value("", window, cx));
                window.push_notification(msg, cx);
                self.navigate(Page::Playlist(id), cx);
            }
            Err(e) => window.push_notification(crate::i18n::tr(&e.to_string()).to_string(), cx),
        }
        cx.notify();
    }

    /// The rows `first..last` of the shown playlist are on screen: looks up their cover and locations in the sources
    /// (answers stay in the database cache for 48 hours). Waits until scrolling stops; other rows cost nothing.
    pub fn show_rows(&mut self, songs: Rc<Vec<Song>>, first: usize, last: usize, cx: &mut Context<Self>) {
        if self.vis == (first, last) {
            return;
        }
        self.vis = (first, last);
        self.vis_gen += 1;
        cx.notify();
        let Page::Playlist(id) = self.page else { return };
        let end = last.min(songs.len());
        let todo: Vec<Song> = songs.get(first.min(end)..end).unwrap_or_default().iter().filter(|s| s.thumb.is_none() && s.alts.is_empty()).cloned().collect();
        if todo.is_empty() || self.core.active().is_empty() {
            return;
        }
        let (core, generation) = (self.core.clone(), self.vis_gen);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            if this.update(cx, |this, _| this.vis_gen != generation || this.page != Page::Playlist(id)).unwrap_or(true) {
                return;
            }
            this.update(cx, |this, cx| {
                this.matching = Some(id);
                cx.notify();
            })
            .ok();
            let found = run(async move {
                let mut songs = todo;
                core.resolve_alts(&mut songs, Duration::from_secs(60)).await;
                songs.into_iter().filter(|s| s.thumb.is_some() || !s.alts.is_empty()).collect::<Vec<Song>>()
            })
            .await;
            this.update(cx, |this, cx| {
                this.matching = None;
                // Only on screen: the playlist in the database stays as imported, the cache keeps the answers
                if this.page == Page::Playlist(id) {
                    for f in found {
                        if let Some(s) = this.playlist_songs.iter_mut().find(|s| s.key == f.key) {
                            *s = f;
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn is_matching(&self) -> bool {
        self.matching.is_some()
    }

    pub fn add_to_playlist(&mut self, id: i64, song: &Song, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
        match self.core.store().add_to_playlist(id, std::slice::from_ref(song)) {
            Ok(0) => window.push_notification(t!("Already in “{}”", name), cx),
            Ok(_) => window.push_notification(t!("Added to “{}”", name), cx),
            Err(e) => window.push_notification(t!("Saving failed: {}", e), cx),
        }
        self.reload_library();
        cx.notify();
    }

    pub fn remove_from_playlist(&mut self, id: i64, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.core.store().remove_from_playlist(id, key) {
            window.push_notification(t!("Saving failed: {}", e), cx);
        }
        self.reload_library();
        cx.notify();
    }

    pub fn start_rename(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming = true;
        self.pl_name.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub fn rename_playlist(&mut self, cx: &mut Context<Self>) {
        let name = self.pl_name.read(cx).value().trim().to_string();
        if let (Page::Playlist(id), false) = (self.page.clone(), name.is_empty())
            && let Some(p) = self.playlists.iter().find(|p| p.id == id)
        {
            let songs = self.core.store().playlist_songs(id).unwrap_or_default();
            let _ = self.core.store().replace_playlist(id, &name, p.origin.as_deref(), p.thumb.as_deref(), &songs);
            self.reload_library();
        }
        self.renaming = false;
        cx.notify();
    }

    /// Moves a song of the open playlist from position `from` to `to` (custom order).
    pub fn move_in_playlist(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let Page::Playlist(id) = self.page.clone() else { return };
        let Some(p) = self.playlists.iter().find(|p| p.id == id) else { return };
        let mut songs = self.core.store().playlist_songs(id).unwrap_or_default();
        if from >= songs.len() || to >= songs.len() || from == to {
            return;
        }
        let s = songs.remove(from);
        songs.insert(to, s);
        let _ = self.core.store().replace_playlist(id, &p.name, p.origin.as_deref(), p.thumb.as_deref(), &songs);
        self.reload_library();
        cx.notify();
    }

    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        let _ = self.core.store().clear_history();
        self.reload_library();
        cx.notify();
    }

    /// Remembers queue, song and position for the next start (at most 300 songs around the current one).
    fn save_queue(&self) {
        let Some(i) = self.pl.index else { return };
        let start = i.saturating_sub(100);
        let queue: Vec<Song> = self.pl.queue.iter().skip(start).take(300).cloned().collect();
        let _ = self.core.store().set(KEY_QUEUE, &SavedQueue { queue, index: Some(i - start), pos: self.pl.pos });
    }

    pub fn delete_playlist(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.core.store().delete_playlist(id) {
            window.push_notification(t!("Saving failed: {}", e), cx);
            return;
        }
        self.navigate(Page::Library(LibraryTab::Playlists), cx);
        // Don't come back to the deleted page
        self.back.retain(|p| *p != Page::Playlist(id));
    }

    // ---------- Favorites ----------

    pub fn is_favorite(&self, song: &Song) -> bool {
        self.core.store().is_favorite(&song.key)
    }

    pub fn toggle_favorite(&mut self, song: &Song, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.core.store();
        let res = if store.is_favorite(&song.key) { store.remove_favorite(&song.key) } else { store.add_favorite(song) };
        if let Err(e) = res {
            window.push_notification(t!("Saving failed: {}", e), cx);
        }
        if matches!(self.page, Page::Library(_) | Page::Playlist(_)) {
            self.reload_library();
        }
        cx.notify();
    }

    // ---------- Playback ----------

    /// Plays `list` from position `start` (the list becomes the queue).
    pub fn play_list(&mut self, list: Rc<Vec<Song>>, start: usize, window: &mut Window, cx: &mut Context<Self>) {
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
        self.save_queue();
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
        self.save_queue();
        cx.notify();
    }

    /// Resolves the current song (source choice) and starts it.
    /// `only`: only this source (manual choice).
    pub fn load_current(&mut self, only: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut song) = self.pl.current().cloned() else { return };
        let Some(player) = self.player.clone() else {
            window.push_notification(self.player_error.clone().unwrap_or_else(|| t!("No player available").into()), cx);
            return;
        };
        self.pl.token += 1;
        let token = self.pl.token;
        self.pl.taken = false;
        self.pl.loading = true;
        let start_at = std::mem::take(&mut self.pl.resume_at);
        self.pl.pos = start_at;
        self.pl.dur = song.dur.unwrap_or(0.0);
        self.pl.paused = false;
        let core = self.core.clone();
        let skip = self.pl.failed.clone();
        self.save_queue();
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
                    if q.thumb.is_none() {
                        q.thumb = song.thumb.clone();
                    }
                }
                match r {
                    Ok(stream) => {
                        this.pl.errors = 0;
                        this.pl.exclusive = stream.exclusive;
                        this.apply_fx(false, cx);
                        if let Some(url) = stream.events.clone() {
                            this.follow_events(url, token, window, cx);
                        }
                        this.pl.src = Some((stream.src.clone(), stream.src_name.clone()));
                        this.pl.quality = [stream.codec.clone(), stream.bitrate.map(|b| format!("{b:.0}k"))].into_iter().flatten().collect::<Vec<_>>().join(" ");
                        if let Some(m) = &mut this.media {
                            m.set_track(&song.title, &song.subtitle(), song.album.as_ref().map(|a| a.name.as_str()), song.thumb.as_deref(), song.dur);
                        }
                        crate::filewin::solo(&player);
                        if let Err(e) = player.set_live(stream.exclusive).and_then(|_| player.load(&stream.url, start_at, false)) {
                            window.push_notification(t!("Playback failed: {}", e), cx);
                        }
                        let _ = this.core.store().push_history(&song);
                        this.prefetch_next(cx);
                    }
                    Err(e) => {
                        this.pl.loading = false;
                        window.push_notification(format!("“{}”: {e}", song.title), cx);
                        this.pl.failed.clear();
                        this.pl.errors += 1;
                        if this.pl.errors < 3 {
                            this.advance(1, false, window, cx);
                        } else {
                            this.pl.errors = 0;
                            this.pl.paused = true;
                            window.push_notification(t!("Several songs in a row failed – check your sources"), cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Carries out what the source reports for the current stream (pause or skip in the app it records),
    /// until another song starts.
    fn follow_events(&mut self, url: String, token: u64, window: &mut Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded::<serde_json::Value>();
        let core = self.core.clone();
        cx.background_spawn(run(async move { core.stream_events(&url, |v| tx.send_blocking(v).is_ok()).await })).detach();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(v) = rx.recv().await {
                use muzic_os::Command as C;
                let c = match v["type"].as_str() {
                    Some("pause") => Some(C::Pause),
                    Some("play") => Some(C::Play),
                    Some("next") => Some(C::Next),
                    Some("seek") => Some(C::SeekTo(v["position"].as_f64().unwrap_or(0.0))),
                    _ => None,
                };
                let taken = v["type"] == "taken";
                let go = this.update_in(cx, |this, window, cx| {
                    if this.pl.token != token {
                        return false;
                    }
                    if taken && !this.pl.taken {
                        if !this.pl.paused {
                            this.on_os_command(C::Pause, window, cx);
                        }
                        this.pl.taken = true;
                        let name = this.pl.src.as_ref().map(|s| s.1.clone()).unwrap_or_default();
                        window.push_notification(t!("{} now plays in another player", name), cx);
                        cx.notify();
                    }
                    if let Some(c) = c {
                        this.on_os_command(c, window, cx);
                        cx.notify();
                    }
                    true
                });
                if !matches!(go, Ok(true)) {
                    break; // dropping `rx` ends the connection
                }
            }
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
    pub fn play_shuffled(&mut self, list: Rc<Vec<Song>>, window: &mut Window, cx: &mut Context<Self>) {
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
        if self.pl.taken {
            // Another player took the source: ask it again at the same position
            self.pl.resume_at = self.pl.pos;
            return self.load_current(None, window, cx);
        }
        if self.pl.loading || self.pl.src.is_some() {
            if let Some(p) = &self.player {
                if self.pl.paused {
                    crate::filewin::solo(p);
                }
                let _ = p.toggle_pause();
            }
        } else {
            self.load_current(None, window, cx);
        }
    }

    /// Manually pick another source for the current song.
    /// Asks every source for the current song again, for the source menu.
    pub fn search_sources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut song) = self.pl.current().cloned() else { return };
        let core = self.core.clone();
        window.push_notification(t!("Searching …"), cx);
        cx.spawn(async move |this, cx| {
            let song = run(async move {
                core.resolve_alts(std::slice::from_mut(&mut song), std::time::Duration::from_secs(8)).await;
                song
            })
            .await;
            this.update(cx, |this, cx| {
                for q in this.pl.queue.iter_mut().filter(|q| q.key == song.key) {
                    q.alts = song.alts.clone();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn switch_source(&mut self, src: String, window: &mut Window, cx: &mut Context<Self>) {
        self.pl.failed.clear();
        self.load_current(Some(src), window, cx);
    }

    fn on_player_event(&mut self, ev: PlayerEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An exclusive stream cut off early may have been taken by another player, whose message can come a moment later
        let early = matches!(ev, PlayerEvent::Failed(_)) || (matches!(ev, PlayerEvent::Ended) && self.pl.dur - self.pl.pos > 5.0);
        if self.pl.exclusive && !self.pl.taken && early {
            let token = self.pl.token;
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.pl.token == token {
                        this.handle_player_event(ev, window, cx);
                    }
                });
            })
            .detach();
            return;
        }
        self.handle_player_event(ev, window, cx);
    }

    fn handle_player_event(&mut self, ev: PlayerEvent, window: &mut Window, cx: &mut Context<Self>) {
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
                if p {
                    self.save_queue();
                }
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
                self.pos_at = std::time::Instant::now();
                self.crossfade_volume();
                // Every song rebuilds the filters, the boost among them: send it again
                if self.pl.volume > 100.0
                    && let Some(pl) = &self.player
                {
                    let _ = pl.set_volume(self.pl.volume * self.fade);
                }
                let v = if self.pl.dur > 0.0 { (p / self.pl.dur * 1000.0) as f32 } else { 0.0 };
                self.seek.update(cx, |s, cx| s.set_value(v, window, cx));
            }
            // Cut off because another player took the source: stay paused
            PlayerEvent::Ended | PlayerEvent::Failed(_) if self.pl.taken => {}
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
        let Some(song) = self.pl.current().cloned() else { return };
        let core = self.core.clone();
        cx.spawn_in(window, async move |this, cx| {
            let more = run(async move { core.radio(&song).await }).await;
            this.update_in(cx, |this, window, cx| {
                let known: std::collections::HashSet<String> = this.pl.queue.iter().map(|s| s.key.clone()).collect();
                let new: Vec<Song> = more.into_iter().filter(|s| !known.contains(&s.key)).take(25).collect();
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

    pub fn add_source_url(&mut self, url: String, pw: String, window: &mut Window, cx: &mut Context<Self>) {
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
                        this.add_url.update(cx, |st, cx| st.set_value("", window, cx));
                        this.add_pw.update(cx, |st, cx| st.set_value("", window, cx));
                    }
                    Err(e) => window.push_notification(e.to_string(), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Saves the backend address and checks it (an empty address turns the backend off).
    pub fn save_backend(&mut self, cx: &mut Context<Self>) {
        let input = self.backend_url.read(cx).value().trim().to_string();
        if let Err(e) = self.core.backend().set_url(&input) {
            self.backend_msg = Some(e.to_string());
            cx.notify();
            return;
        }
        self.check_backend(cx);
    }

    pub fn check_backend(&mut self, cx: &mut Context<Self>) {
        if self.core.backend().url().is_empty() {
            self.backend_msg = Some(t!("Off – no account and sync").into());
            self.acct_available = None;
            cx.notify();
            return;
        }
        self.backend_msg = Some(t!("Checking …").into());
        self.acct_available = None;
        let core = self.core.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = run(async move { core.backend().info().await }).await;
            this.update(cx, |this, cx| {
                // None while unknown or unreachable; the account section says so.
                this.acct_available = r.as_ref().ok().map(|i| i.features.iter().any(|f| f == "sync"));
                this.backend_msg = Some(match r {
                    Ok(i) => format!("{} · {}", i.name, t!("online")),
                    Err(e) => format!("{}: {e}", t!("Not reachable")),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Looks up the next 3 songs of the queue in advance, so the next song starts without waiting.
    fn prefetch_next(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.pl.index else { return };
        let next: Vec<Song> = self.pl.queue.iter().skip(i + 1).take(3).filter(|s| s.alts.is_empty()).cloned().collect();
        if next.is_empty() {
            return;
        }
        let core = self.core.clone();
        cx.spawn(async move |this, cx| {
            let done = run(async move {
                let mut songs = next;
                core.prepare(&mut songs).await;
                songs
            })
            .await;
            this.update(cx, |this, _| {
                for s in done {
                    if let Some(q) = this.pl.queue.iter_mut().find(|q| q.link == s.link && q.alts.is_empty()) {
                        q.alts = s.alts;
                        q.isrc = q.isrc.take().or(s.isrc);
                    }
                }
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
        for (input, text) in [(&self.search, t!("Search songs, albums, artists")), (&self.add_url, t!("Source address, e.g. music.example.org")), (&self.add_pw, t!("Password (if needed)")), (&self.backend_url, t!("Backend address (empty = off)")), (&self.acct_email, t!("Email address")), (&self.acct_code, t!("Code from the mail")), (&self.new_playlist, t!("Name of the new playlist")), (&self.import_url, t!("Link to a playlist, album or song")), (&self.pl_filter, t!("Search in playlist"))] {
            input.update(cx, |s, cx| s.set_placeholder(text, window, cx));
        }
        for input in self.repo.passwords.values() {
            input.update(cx, |s, cx| s.set_placeholder(t!("Password (recommended for the tunnel)"), window, cx));
        }
        cx.notify();
    }

    // ---------- Updates ----------

    pub fn set_update_check(&mut self, on: bool, cx: &mut Context<Self>) {
        self.update_check = on;
        crate::update::set_enabled(self.core.store(), on);
        cx.notify();
    }

    /// Looks for a newer version; `manual` also reports "up to date" and errors.
    pub fn check_update(&mut self, manual: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(crate::update::newer()).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.update_busy = false;
                match res {
                    Ok(Some(u)) => {
                        if manual {
                            window.push_notification(t!("MuzicStream {} is available – see Settings", u.version), cx);
                        } else {
                            let app = cx.entity().downgrade();
                            let v = u.version.clone();
                            window.open_alert_dialog(cx, move |alert, _, _| {
                                let app = app.clone();
                                alert
                                    .confirm()
                                    .title(t!("Update available"))
                                    .description(t!("MuzicStream {} is available. Install it now? MuzicStream restarts afterwards.", v))
                                    .ok_text(t!("Update"))
                                    .cancel_text(t!("Later"))
                                    .on_ok(move |_, window, cx| {
                                        app.update(cx, |this, cx| this.install_update(window, cx)).ok();
                                        true
                                    })
                            });
                        }
                        this.update = Some(u);
                    }
                    Ok(None) if manual => window.push_notification(t!("MuzicStream is up to date"), cx),
                    Err(e) if manual => window.push_notification(t!("Update check failed: {}", e), cx),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl MuzicApp {
    /// Downloads and installs the found update, then quits: the new version starts by itself.
    /// Without an installer for this system the release page opens instead.
    pub fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(u) = self.update.clone() else { return };
        if self.update_progress.is_some() {
            return;
        }
        if !u.installable() {
            cx.open_url(&u.page);
            return;
        }
        self.update_progress = Some(0.0);
        cx.notify();
        let (tx, rx) = async_channel::unbounded::<f32>();
        cx.spawn(async move |this, cx| {
            while let Ok(p) = rx.recv().await {
                if this.update(cx, |this, cx| {
                    this.update_progress = Some(p);
                    cx.notify();
                })
                .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move {
                let file = crate::update::download(&u, move |p| {
                    let _ = tx.try_send(p);
                })
                .await?;
                crate::update::install(&file)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| match res {
                Ok(()) => cx.quit(),
                Err(e) => {
                    this.update_progress = None;
                    window.push_notification(t!("Update failed: {}", e), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// Window handle for the media keys on Windows.
fn window_hwnd(window: &Window) -> Option<*mut std::ffi::c_void> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).ok().map(|h| h.as_raw()) {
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
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
    for i in (1..v.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        v.swap(i, (seed % (i as u64 + 1)) as usize);
    }
}

/// Height of a song row with cover on a playlist page; the visible rows are worked out from it.
pub const PLAYLIST_ROW: f32 = 58.;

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

/// Songs for the items of a list file: items with a link become songs as they are (the list already says everything),
/// the others are found with the sources' `lookup`. Returns the songs and how many could not be made.
async fn songs_of_items(core: &Muzic, items: &[muzic_core::listfile::ImportItem]) -> Result<(Vec<Song>, usize), muzic_core::Error> {
    if items.is_empty() {
        return Err(muzic_core::Error::Invalid("No songs found in it".into()));
    }
    let direct: Vec<Option<Song>> = items.iter().map(|i| i.song()).collect();
    let rest: Vec<muzic_core::listfile::ImportItem> = items.iter().zip(&direct).filter(|(_, d)| d.is_none()).map(|(i, _)| i.clone()).collect();
    let mut found = if rest.is_empty() { Vec::new() } else { core.match_items(&rest).await }.into_iter();
    let (mut songs, mut failed) = (Vec::new(), 0);
    for d in direct {
        match d.or_else(|| found.next().flatten()) {
            Some(s) => songs.push(s),
            None => failed += 1,
        }
    }
    if songs.is_empty() {
        return Err(muzic_core::Error::Invalid("None of the songs were found in the sources".into()));
    }
    Ok((songs, failed))
}

/// File extension for a stream's MIME type or codec.
fn file_ext(mime: Option<&str>, codec: Option<&str>) -> &'static str {
    let m = mime.unwrap_or_default().to_ascii_lowercase();
    let c = codec.unwrap_or_default().to_ascii_lowercase();
    match () {
        _ if m.contains("flac") || c == "flac" => "flac",
        _ if m.contains("mpeg") || c == "mp3" => "mp3",
        _ if m.contains("webm") => "webm",
        _ if m.contains("ogg") || c == "opus" || c == "vorbis" => "ogg",
        _ if m.contains("wav") => "wav",
        _ if m.contains("mp4") || m.contains("aac") || m.contains("m4a") || c.contains("aac") || c.contains("mp4a") => "m4a",
        _ => "audio",
    }
}

#[cfg(test)]
mod file_ext_tests {
    #[test]
    fn ext_from_mime() {
        assert_eq!(super::file_ext(Some("audio/mp4"), None), "m4a");
        assert_eq!(super::file_ext(Some("audio/webm; codecs=opus"), None), "webm");
        assert_eq!(super::file_ext(None, Some("flac")), "flac");
        assert_eq!(super::file_ext(None, None), "audio");
    }
}
