//! One-click hosting of the repo's sources (`sources/`). The list comes from
//! the sources' GitHub releases, loaded at app start (`muzic_host::sources`):
//! a new source or version shows up after a restart. Each runs as a child process of this app, is added
//! automatically and at first only used by this app. A second switch makes it public
//! through a Quick Tunnel; the first time it asks for a password (may stay empty). The
//! address can be copied or scanned as a QR code that adds it in the web player (#69).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use muzic_core::{Auth, Muzic};
use muzic_host::repo::source;
use muzic_host::{QuickTunnel, RepoOptions, RepoSource, SourceDef, Tunnel, sources};
use serde::{Deserialize, Serialize};

use crate::rt::run;
use crate::state::MuzicApp;
use crate::t;
use crate::ui::RAISED as RAISED_BG;

const KEY_REPO: &str = "repoSources";
/// Settings of the former built-in music source (before `sources/library`).
const KEY_OLD_HOST: &str = "host";

/// Saved: what should run again on next start, passwords, folders and which
/// source in the app belongs to which repo source. The key is the source ID
/// (folder name in `sources/`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RepoSettings {
    #[serde(default)]
    pub running: Vec<String>,
    #[serde(default)]
    pub source_ids: HashMap<String, String>,
    #[serde(default)]
    pub passwords: HashMap<String, String>,
    #[serde(default)]
    pub folders: HashMap<String, PathBuf>,
    #[serde(default)]
    pub signing_secret: Option<String>,
    /// Sources made public (tunnel), started again with the source
    #[serde(default)]
    pub public: Vec<String>,
    /// ID of each source at the backend's source index (fixed address), different per device
    #[serde(default)]
    pub index_ids: HashMap<String, String>,
    /// Addresses of the added source lists (besides the built-in one), loaded at app start
    #[serde(default)]
    pub lists: Vec<String>,
    /// Old: YouTube Music password (now in `passwords`).
    #[serde(default, skip_serializing)]
    ytm_password: Option<String>,
}

impl RepoSettings {
    /// Migrates old settings: the YouTube Music password and the built-in music source.
    fn migrate(&mut self, old_host: Option<serde_json::Value>) {
        if let Some(pw) = self.ytm_password.take() {
            self.passwords.entry("youtube-music".into()).or_insert(pw);
        }
        let Some(h) = old_host else { return };
        let Some(folder) = h["config"]["folder"].as_str().filter(|_| !self.folders.contains_key("library")) else { return };
        self.folders.insert("library".into(), folder.into());
        if let Some(pw) = h["config"]["password"].as_str() {
            self.passwords.insert("library".into(), pw.into());
        }
        if let Some(id) = h["source_id"].as_str() {
            self.source_ids.insert("library".into(), id.into());
        }
        if h["autostart"].as_bool() == Some(true) && !self.running.iter().any(|r| r == "library") {
            self.running.push("library".into());
        }
    }
}

#[derive(Default)]
pub struct RepoEntry {
    pub source: Option<RepoSource>,
    pub tunnel: Option<QuickTunnel>,
    pub busy: bool,
    pub tunnel_busy: bool,
    pub error: Option<String>,
    /// Fixed address at the source index while signed in (`MuzicApp::repo_report`)
    pub fixed: Option<String>,
}

pub struct RepoUi {
    pub settings: RepoSettings,
    pub entries: HashMap<&'static str, RepoEntry>,
    /// Password field per source.
    pub passwords: HashMap<&'static str, Entity<InputState>>,
    /// Why the list of sources could not be loaded (no internet at the first start).
    pub sources_error: Option<String>,
    /// Address field for a new source list, checking it, and why it was refused.
    pub list_input: Entity<InputState>,
    pub list_busy: bool,
    pub list_error: Option<String>,
}

/// The saved source list addresses, for `muzic_host::sources::load` at app start.
pub fn source_lists(core: &Muzic) -> Vec<String> {
    core.store().get::<RepoSettings>(KEY_REPO).map(|s| s.lists).unwrap_or_default()
}

impl RepoUi {
    pub fn new(core: &Muzic, sources_error: Option<String>, window: &mut Window, cx: &mut App) -> RepoUi {
        let mut settings: RepoSettings = core.store().get(KEY_REPO).unwrap_or_default();
        settings.migrate(core.store().get(KEY_OLD_HOST));
        let _ = core.store().set(KEY_REPO, &settings);
        let passwords = sources()
            .iter()
            .map(|def| {
                let saved = settings.passwords.get(def.id.as_str()).cloned();
                let input = cx.new(|cx| {
                    let s = InputState::new(window, cx).placeholder(t!("Password (empty = none)")).masked(true);
                    match saved {
                        Some(pw) => s.default_value(pw),
                        None => s,
                    }
                });
                (def.id.as_str(), input)
            })
            .collect();
        let list_input = cx.new(|cx| InputState::new(window, cx).placeholder("https://…/sources.json"));
        RepoUi { settings, entries: sources().iter().map(|d| (d.id.as_str(), RepoEntry::default())).collect(), passwords, sources_error, list_input, list_busy: false, list_error: None }
    }

    /// What is missing for `def` to start (None = ready).
    pub fn missing(&self, def: &SourceDef) -> Option<String> {
        (def.folder && !self.settings.folders.contains_key(def.id.as_str())).then(|| t!("No folder chosen yet").into())
    }

    /// Stop all processes right away (the app is closing).
    pub fn kill_all(&mut self) {
        for e in self.entries.values_mut() {
            e.tunnel.take();
            e.source.take();
        }
    }
}

/// Adds a locally running source to the app or updates it.
async fn register(core: Muzic, existing: Option<String>, url: String, password: Option<String>) -> Result<String, String> {
    let id = match existing.and_then(|id| core.by_id(&id)) {
        Some(s) => {
            core.update(&s.id, |s| {
                s.url = url.clone();
                s.password = password.clone();
                s.auth = if password.is_some() { Auth::Password } else { Auth::None };
                s.enabled = true;
            });
            s.id
        }
        None => core.add(&url, password.as_deref()).await.map_err(|e| e.to_string())?.id,
    };
    core.refresh_manifest(&id).await;
    core.check(&id).await;
    Ok(id)
}

impl MuzicApp {
    fn save_repo_settings(&self) {
        let _ = self.core.store().set(KEY_REPO, &self.repo.settings);
    }

    /// Adds the source list in the address field after loading it once to check it (used from the next start on).
    fn repo_add_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.repo.list_input.read(cx).value().trim().to_string();
        if url.is_empty() || self.repo.list_busy {
            return;
        }
        if self.repo.settings.lists.contains(&url) {
            self.repo.list_error = Some(t!("This list is already added.").into());
            cx.notify();
            return;
        }
        self.repo.list_busy = true;
        self.repo.list_error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let u = url.clone();
            let res = run(async move { muzic_host::sources::fetch_list(&u).await }).await;
            this.update_in(cx, |this, window, cx| {
                this.repo.list_busy = false;
                match res {
                    Ok(_) => {
                        this.repo.settings.lists.push(url);
                        this.save_repo_settings();
                        this.repo.list_input.update(cx, |st, cx| st.set_value("", window, cx));
                    }
                    Err(e) => this.repo.list_error = Some(e.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn repo_remove_list(&mut self, url: &str, cx: &mut Context<Self>) {
        self.repo.settings.lists.retain(|l| l != url);
        self.save_repo_settings();
        cx.notify();
    }

    /// On app start: restart what ran last; detect crashed processes.
    pub fn init_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for def in self.repo.settings.running.clone().iter().filter_map(|id| source(id)) {
            self.repo_start(def, window, cx);
        }
        cx.spawn(async move |this, cx| {
            for tick in 1u64.. {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let alive = this.update(cx, |this, cx| {
                    let mut changed = false;
                    // Every 5 minutes, and when a tunnel ended: tell the source index
                    let mut report: Vec<&'static str> =
                        if tick % 60 == 0 { this.repo.entries.iter().filter(|(_, e)| e.tunnel.is_some()).map(|(id, _)| *id).collect() } else { vec![] };
                    for (id, e) in this.repo.entries.iter_mut() {
                        if let Some(src) = &mut e.source
                            && !src.is_running()
                        {
                            let tail = src.log_tail().into_iter().rev().take(3).rev().collect::<Vec<_>>().join(" · ");
                            e.error = Some(t!("{} stopped. {}", src.def().name, tail));
                            e.source = None;
                            changed = true;
                            if e.tunnel.take().is_some() {
                                report.push(*id);
                            }
                        }
                        if let Some(t) = &mut e.tunnel
                            && !t.is_running()
                        {
                            e.tunnel = None;
                            changed = true;
                            report.push(*id);
                        }
                    }
                    for id in report {
                        this.repo_report(id, cx);
                    }
                    if changed {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn repo_start(&mut self, def: &'static SourceDef, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self.repo.entries.entry(def.id.as_str()).or_default();
        if entry.busy || entry.source.is_some() {
            return;
        }
        entry.busy = true;
        entry.error = None;

        let password = self.repo.settings.passwords.get(def.id.as_str()).filter(|p| !p.is_empty()).cloned();
        let opts = RepoOptions {
            password,
            // Fixed key so audio links survive a restart
            signing_secret: Some(self.repo.settings.signing_secret.get_or_insert_with(muzic_host::repo::new_secret).clone()),
            folder: self.repo.settings.folders.get(def.id.as_str()).cloned(),
        };
        self.save_repo_settings();
        cx.notify();

        let core = self.core.clone();
        let existing = self.repo.settings.source_ids.get(def.id.as_str()).cloned();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move {
                let src = RepoSource::start(def, opts.clone()).await.map_err(|e| e.to_string())?;
                let id = register(core, existing, src.local_url(), opts.password).await?;
                Ok::<_, String>((src, id))
            })
            .await;
            this.update_in(cx, |this, window, cx| {
                let e = this.repo.entries.entry(def.id.as_str()).or_default();
                e.busy = false;
                match res {
                    Ok((src, id)) => {
                        e.source = Some(src);
                        this.repo.settings.source_ids.insert(def.id.as_str().into(), id);
                        if !this.repo.settings.running.iter().any(|r| r == def.id.as_str()) {
                            this.repo.settings.running.push(def.id.as_str().into());
                        }
                        this.save_repo_settings();
                        if this.repo.settings.public.iter().any(|r| r == def.id.as_str()) {
                            this.repo_start_tunnel(def, window, cx);
                        }
                        // Reload the home page with the new source
                        if this.page == crate::state::Page::Home && !this.now_playing {
                            this.load_page(cx);
                        }
                    }
                    Err(err) => {
                        e.error = Some(err.clone());
                        window.push_notification(format!("{}: {err}", def.name), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn repo_stop(&mut self, def: &'static SourceDef, cx: &mut Context<Self>) {
        if let Some(e) = self.repo.entries.get_mut(def.id.as_str()) {
            let (src, tunnel) = (e.source.take(), e.tunnel.take());
            // Stop the processes on the Tokio runtime
            crate::rt::rt().spawn(async move { drop((src, tunnel)) });
            e.error = None;
        }
        self.repo_report(def.id.as_str(), cx);
        if let Some(id) = self.repo.settings.source_ids.get(def.id.as_str()) {
            self.core.update(id, |s| s.enabled = false);
        }
        self.repo.settings.running.retain(|r| r != def.id.as_str());
        self.save_repo_settings();
        cx.notify();
    }

    /// Pick the folder for a source with `folder`; if it's running, restart it with it.
    pub fn repo_pick_folder(&mut self, def: &'static SourceDef, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(t!("Choose folder").into()) });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(folder) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| {
                    this.repo.settings.folders.insert(def.id.as_str().into(), folder);
                    this.save_repo_settings();
                    if this.repo.entries.get(def.id.as_str()).is_some_and(|e| e.source.is_some()) {
                        this.repo_stop(def, cx);
                        this.repo_start(def, window, cx);
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn repo_start_tunnel(&mut self, def: &'static SourceDef, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.repo.entries.get_mut(def.id.as_str()) else { return };
        let Some(port) = e.source.as_ref().map(|s| s.port()) else { return };
        if e.tunnel.is_some() || e.tunnel_busy {
            return;
        }
        e.tunnel_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move { QuickTunnel::start(port).await }).await;
            this.update_in(cx, |this, window, cx| {
                let e = this.repo.entries.entry(def.id.as_str()).or_default();
                e.tunnel_busy = false;
                match res {
                    Ok(t) => {
                        e.tunnel = Some(t);
                        this.repo_report(def.id.as_str(), cx);
                    }
                    Err(err) => window.push_notification(err.to_string(), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Tells the backend's source index where a public source runs now (its tunnel address changes on
    /// every start) or that it went offline. While signed in, the source keeps a fixed address there.
    fn repo_report(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let Some(e) = self.repo.entries.get(id) else { return };
        let url = e.tunnel.as_ref().map(|t| t.public_url().to_string());
        if self.core.account().is_none() || (url.is_none() && e.fixed.is_none()) {
            return;
        }
        let key = self.repo.settings.index_ids.entry(id.into()).or_insert_with(|| muzic_host::repo::new_secret()[..16].to_string()).clone();
        self.save_repo_settings();
        let core = self.core.clone();
        cx.spawn(async move |this, cx| {
            let res = run(async move { core.report_source(&key, url.as_deref()).await.map(|f| f.filter(|_| url.is_some())) }).await;
            this.update(cx, |this, cx| {
                let e = this.repo.entries.entry(id).or_default();
                match res {
                    // A tunnel that ended in the meantime gets reported by its own call
                    Ok(fixed) => e.fixed = fixed.filter(|_| e.tunnel.is_some()),
                    Err(err) => eprintln!("Source index: {err}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The "public" switch: first time without a saved password, ask for one.
    pub fn repo_set_public(&mut self, def: &'static SourceDef, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = def.id.as_str();
        if !on {
            self.repo.settings.public.retain(|r| r != id);
            self.save_repo_settings();
            if let Some(mut t) = self.repo.entries.get_mut(id).and_then(|e| e.tunnel.take()) {
                t.stop();
            }
            self.repo_report(def.id.as_str(), cx);
            cx.notify();
            return;
        }
        if !self.repo.settings.passwords.contains_key(id) {
            return self.repo_open_settings(def, true, window, cx);
        }
        if !self.repo.settings.public.iter().any(|r| r == id) {
            self.repo.settings.public.push(id.into());
            self.save_repo_settings();
        }
        self.repo_start_tunnel(def, window, cx);
    }

    /// Saves the password from the dialog; a running source restarts with it.
    fn repo_save_password(&mut self, def: &'static SourceDef, make_public: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = def.id.as_str();
        let pw = self.repo.passwords.get(id).map(|i| i.read(cx).value().trim().to_string()).unwrap_or_default();
        let changed = self.repo.settings.passwords.get(id) != Some(&pw);
        self.repo.settings.passwords.insert(id.into(), pw);
        if make_public && !self.repo.settings.public.iter().any(|r| r == id) {
            self.repo.settings.public.push(id.into());
        }
        self.save_repo_settings();
        let running = self.repo.entries.get(id).is_some_and(|e| e.source.is_some());
        if running && changed {
            // repo_start opens the tunnel again when the source is public
            self.repo_stop(def, cx);
            self.repo_start(def, window, cx);
        } else if running && make_public {
            self.repo_start_tunnel(def, window, cx);
        }
        cx.notify();
    }

    /// Gear dialog of a source: password (asked like this before going public) and folder.
    pub fn repo_open_settings(&mut self, def: &'static SourceDef, make_public: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.repo.passwords.get(def.id.as_str()).cloned() else { return };
        let saved = self.repo.settings.passwords.get(def.id.as_str()).cloned().unwrap_or_default();
        input.update(cx, |st, cx| st.set_value(saved, window, cx));
        let app = cx.entity().downgrade();
        let first = std::cell::Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.focus_handle(cx).focus(window, cx);
            }
            let folder = app.upgrade().and_then(|a| a.read(cx).repo.settings.folders.get(def.id.as_str()).map(|f| f.display().to_string()));
            let (a, b) = (app.clone(), app.clone());
            let muted = cx.theme().muted_foreground;
            let secondary = cx.theme().secondary;
            dialog
                .title(def.name.clone())
                .w(px(500.))
                .child(
                    v_flex()
                        .gap_3()
                        .child(div().font_semibold().child(t!("Password")))
                        .child(div().text_sm().text_color(muted).child(if make_public {
                            t!("The source will be reachable from the internet. With a password only people who know it can listen. Leave it empty for no password.")
                        } else {
                            t!("Needed to add the source elsewhere. Empty = anyone with the address can listen.")
                        }))
                        .child(Input::new(&input).mask_toggle())
                        .when(def.folder, |el| {
                            el.child(div().font_semibold().pt_2().child(t!("Folder"))).child(
                                h_flex()
                                    .gap_2()
                                    .child(div().flex_1().truncate().px_3().py_2().rounded(px(6.)).bg(secondary).child(folder.unwrap_or_else(|| t!("No folder chosen yet").into())))
                                    .child(Button::new("repo-dlg-folder").icon(Lucide::FolderOpen).label(t!("Choose folder …")).on_click(move |_, w, cx| {
                                        w.close_dialog(cx);
                                        a.update(cx, |this, cx| this.repo_pick_folder(def, w, cx)).ok();
                                    })),
                            )
                        }),
                )
                .footer(
                    h_flex().w_full().justify_end().child(
                        Button::new("repo-dlg-save")
                            .primary()
                            .label(if make_public { t!("Make public") } else { t!("Save") })
                            .on_click(move |_, w, cx| {
                                w.close_dialog(cx);
                                b.update(cx, |this, cx| this.repo_save_password(def, make_public, w, cx)).ok();
                            }),
                    ),
                )
        });
    }

    /// Link that adds the source in the web player (for the QR code); the password rides in the fragment.
    fn repo_share_link(&self, def: &SourceDef, url: &str) -> String {
        let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
        let mut link = format!("https://muzic.stream/#/add?u={}", enc(url));
        if let Some(pw) = self.repo.settings.passwords.get(def.id.as_str()).filter(|p| !p.is_empty()) {
            link += &format!("&p={}", enc(pw));
        }
        link
    }

    fn repo_open_qr(&mut self, def: &'static SourceDef, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.repo_share_link(def, &url);
        let Ok(code) = qrcode::QrCode::new(link.as_bytes()) else { return };
        let colors = code.to_colors();
        let n = (colors.len() as f64).sqrt() as usize;
        window.open_dialog(cx, move |dialog, _, cx| {
            let muted = cx.theme().muted_foreground;
            // Modules as divs on white with a quiet zone, 6 px each
            let mut grid = v_flex().p(px(24.)).bg(gpui_kit::white()).rounded(px(12.));
            for row in colors.chunks(n) {
                grid = grid.child(h_flex().children(row.iter().map(|c| div().size(px(6.)).when(*c == qrcode::Color::Dark, |el| el.bg(gpui_kit::black())))));
            }
            dialog.title(def.name.clone()).w(px(440.)).child(
                v_flex()
                    .gap_4()
                    .items_center()
                    .child(grid)
                    .child(div().text_sm().text_color(muted).child(t!("Scan with the phone camera: the web player opens and adds the source, with the password.")))
                    .child(div().w_full().truncate().text_xs().font_family("monospace").text_color(muted).child(url.clone())),
            )
        });
    }

    // ---------- Rendering ----------

    pub fn render_repo_sources(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let mut col = v_flex().gap_3();
        if let Some(e) = &self.repo.sources_error {
            col = col.child(div().text_sm().text_color(theme.danger).child(t!("Could not load the sources, check the internet connection and restart the app. ({})", e)));
        }
        let mut grid = div().flex().flex_wrap().gap_3();
        for (ix, def) in sources().iter().enumerate() {
            grid = grid.child(self.render_repo_card(ix, def, cx));
        }
        col.child(grid).child(self.render_source_lists(cx)).into_any_element()
    }

    /// The built-in source list (fixed) and the added ones, with a field to add more.
    fn render_source_lists(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let row = |label: String| h_flex().gap_2().min_h(px(32.)).child(div().flex_1().min_w_0().truncate().text_sm().child(label));
        let mut col = v_flex()
            .gap_2()
            .pt_4()
            .max_w(px(760.))
            .child(div().font_semibold().child(t!("Source lists")))
            .child(div().text_sm().text_color(theme.warning).child(t!("Only add lists you trust: their sources run as programs on this computer.")))
            .child(div().text_sm().text_color(muted).child(t!("Changes apply after restarting the app.")))
            .child(h_flex().child(Button::new("repo-list-find").ghost().icon(Lucide::ExternalLink).label(t!("Find source lists on GitHub")).on_click(|_, _, cx| cx.open_url("https://github.com/topics/muzicstream-source-lists"))))
            .child(row(t!("Built-in (MuzicStream repo)").into()).child(div().text_xs().text_color(muted).child(t!("fixed"))));
        for (ix, url) in self.repo.settings.lists.iter().enumerate() {
            let u = url.clone();
            col = col.child(row(url.clone()).child(Button::new(("repo-list-rm", ix)).ghost().small().icon(Lucide::Trash).tooltip(t!("Remove")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.repo_remove_list(&u, cx)))));
        }
        for e in muzic_host::sources::list_errors() {
            col = col.child(div().text_sm().text_color(danger).line_clamp(2).child(t!("Could not load list {}", e)));
        }
        col.child(
            h_flex()
                .gap_2()
                .child(div().flex_1().child(Input::new(&self.repo.list_input)))
                .child(Button::new("repo-list-add").icon(Lucide::Plus).label(t!("Add")).loading(self.repo.list_busy).on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.repo_add_list(w, cx)))),
        )
        .when_some(self.repo.list_error.clone(), |el, e| el.child(div().text_sm().text_color(danger).child(e)))
        .into_any_element()
    }

    fn render_repo_card(&self, ix: usize, def: &'static SourceDef, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let e = self.repo.entries.get(def.id.as_str());
        let running = e.is_some_and(|e| e.source.is_some());
        let busy = e.is_some_and(|e| e.busy);
        let tunnel_busy = e.is_some_and(|e| e.tunnel_busy);
        let url = e.and_then(|e| e.tunnel.as_ref()).map(|t| e.and_then(|e| e.fixed.clone()).unwrap_or_else(|| t.public_url().to_string()));
        let fixed = e.is_some_and(|e| e.fixed.is_some());
        let public = url.is_some() || tunnel_busy;
        let missing = self.repo.missing(def);
        let status: (Hsla, String) = if busy {
            (theme.warning, t!("Starting …").into())
        } else if running && tunnel_busy {
            (theme.warning, t!("Going public …").into())
        } else if running && public {
            (theme.success, t!("Public").into())
        } else if running {
            (theme.success, t!("On, only in this app").into())
        } else if let Some(m) = &missing {
            (theme.muted_foreground, m.clone())
        } else {
            (theme.muted_foreground, t!("Off").into())
        };
        // Short description: the first sentence
        let short = def.description.split_inclusive(". ").next().unwrap_or(&def.description).trim().to_string();

        let mut card = v_flex()
            .id(("repo-card", ix))
            .w(px(340.))
            .gap_3()
            .p_4()
            .rounded(px(12.))
            .bg(RAISED_BG)
            .border_1()
            .border_color(if running { theme.success.opacity(0.5) } else { theme.border })
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().truncate().font_semibold().text_lg().child(def.name.clone()))
                    .child(
                        Button::new(("repo-gear", ix))
                            .ghost()
                            .small()
                            .icon(Lucide::Settings)
                            .tooltip(t!("Settings"))
                            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.repo_open_settings(def, false, w, cx))),
                    )
                    .child(
                        Switch::new(("repo-run", ix))
                            .checked(running || busy)
                            .disabled(busy || (!running && missing.is_some()))
                            .on_change(cx.listener(move |this, on: &bool, w, cx| {
                                if *on {
                                    this.repo_start(def, w, cx)
                                } else {
                                    this.repo_stop(def, cx)
                                }
                            })),
                    ),
            )
            .when_some(def.list.clone(), |el, l| el.child(div().text_xs().text_color(theme.muted_foreground).truncate().child(t!("from {}", l))))
            .child(div().h(px(40.)).text_sm().text_color(theme.muted_foreground).line_clamp(2).child(short))
            .child(h_flex().gap_2().text_sm().child(div().size(px(8.)).rounded_full().bg(status.0)).child(status.1));
        if def.folder && missing.is_some() {
            card = card.child(Button::new(("repo-folder", ix)).icon(Lucide::FolderOpen).label(t!("Choose folder …")).disabled(busy).on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.repo_pick_folder(def, w, cx))));
        }
        if let Some(err) = e.and_then(|e| e.error.clone()) {
            card = card.child(div().text_sm().text_color(theme.danger).line_clamp(3).child(err));
        }
        if running
            && let Some(page) = def.setup.as_deref()
            && let Some(src) = e.and_then(|e| e.source.as_ref())
        {
            let url = format!("{}{}", src.local_url(), page.trim_start_matches('/'));
            card = card.child(Button::new(("repo-setup", ix)).icon(Lucide::ExternalLink).label(t!("Set up …")).on_click(move |_, _, cx| cx.open_url(&url)));
        }
        if running {
            card = card.child(
                h_flex()
                    .gap_3()
                    .pt_1()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(Icon::new(Lucide::Globe).small().text_color(theme.muted_foreground))
                    .child(div().flex_1().text_sm().child(t!("Public (internet)")))
                    .when(tunnel_busy, |el| el.child(Icon::new(Lucide::LoaderCircle).small()))
                    .child(Switch::new(("repo-tunnel", ix)).checked(public).disabled(tunnel_busy).on_change(cx.listener(move |this, on: &bool, w, cx| this.repo_set_public(def, *on, w, cx)))),
            );
            if let Some(url) = url {
                let (u2, u3) = (url.clone(), url.clone());
                card = card.child(
                    h_flex()
                        .gap_1()
                        .child(div().flex_1().min_w_0().truncate().px_2().py_1p5().rounded(px(6.)).bg(theme.secondary).text_xs().font_family("monospace").child(url))
                        .child(Button::new(("repo-copy", ix)).ghost().small().icon(Lucide::Copy).tooltip(t!("Copy address")).on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.copy(u2.clone(), w, cx))))
                        .child(Button::new(("repo-qr", ix)).ghost().small().icon(Lucide::QrCode).tooltip(t!("QR code for the phone")).on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.repo_open_qr(def, u3.clone(), w, cx)))),
                );
                if !fixed {
                    card = card.child(div().text_xs().text_color(theme.muted_foreground).child(t!("This address changes every time the tunnel starts. Sign in to get one that stays.")));
                }
                if self.repo.settings.passwords.get(def.id.as_str()).is_none_or(|p| p.is_empty()) {
                    card = card.child(div().text_xs().text_color(theme.warning).child(t!("Without a password, anyone who knows the address can use this source.")));
                }
            }
        }
        card.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::RepoSettings;
    use serde_json::json;

    #[test]
    fn settings_roundtrip_and_migration() {
        // Saved by the version with fixed sources and the built-in music source
        let mut s: RepoSettings = serde_json::from_value(json!({ "running": ["audius"], "source_ids": { "youtube-music": "abc" }, "ytm_password": "pw" })).unwrap();
        s.migrate(Some(json!({ "config": { "folder": "C:/Musik", "password": "geheim" }, "autostart": true, "source_id": "lib1" })));
        assert_eq!(s.passwords["youtube-music"], "pw");
        assert_eq!(s.passwords["library"], "geheim");
        assert_eq!(s.folders["library"].to_str(), Some("C:/Musik"));
        assert_eq!(s.source_ids["library"], "lib1");
        assert_eq!(s.running, ["audius", "library"]);

        let back: RepoSettings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.running, s.running);
        assert_eq!(back.source_ids["youtube-music"], "abc");
        // A second migration changes nothing
        let mut again = back.clone();
        again.migrate(Some(json!({ "config": { "folder": "D:/Anders" } })));
        assert_eq!(again.folders["library"].to_str(), Some("C:/Musik"));
    }
}
