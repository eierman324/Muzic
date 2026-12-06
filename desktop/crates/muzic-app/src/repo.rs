//! One-click hosting of the repo's sources (`sources/`). The list comes from
//! `muzic_host::SOURCES` and is generated from `sources/`: a new source shows
//! up here by itself. Each runs in its own process of this app, is added
//! automatically and can be made public through a Quick Tunnel, with a
//! password. Sources with `folder` get a folder picker.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, Sizable, StyledExt, WindowExt, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::*;
use muzic_core::{Auth, Muzic};
use muzic_host::repo::source;
use muzic_host::{QuickTunnel, RepoOptions, RepoSource, Runtime, SOURCES, SourceDef, Tunnel};
use serde::{Deserialize, Serialize};

use crate::rt::run;
use crate::state::MuzicApp;
use crate::t;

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
        let Some(folder) = h["config"]["folder"]
            .as_str()
            .filter(|_| !self.folders.contains_key("library"))
        else {
            return;
        };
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
}

pub struct RepoUi {
    pub settings: RepoSettings,
    pub entries: HashMap<&'static str, RepoEntry>,
    pub runtime: Result<Runtime, String>,
    /// Password field per source.
    pub passwords: HashMap<&'static str, Entity<InputState>>,
}

impl RepoUi {
    pub fn new(core: &Muzic, window: &mut Window, cx: &mut App) -> RepoUi {
        let mut settings: RepoSettings = core.store().get(KEY_REPO).unwrap_or_default();
        settings.migrate(core.store().get(KEY_OLD_HOST));
        let _ = core.store().set(KEY_REPO, &settings);
        let passwords = SOURCES
            .iter()
            .map(|def| {
                let saved = settings.passwords.get(def.id).cloned();
                let input = cx.new(|cx| {
                    let s = InputState::new(window, cx)
                        .placeholder(t!("Password (recommended for the tunnel)"))
                        .masked(true);
                    match saved {
                        Some(pw) => s.default_value(pw),
                        None => s,
                    }
                });
                (def.id, input)
            })
            .collect();
        RepoUi {
            settings,
            entries: SOURCES
                .iter()
                .map(|d| (d.id, RepoEntry::default()))
                .collect(),
            runtime: Runtime::locate().map_err(|e| e.to_string()),
            passwords,
        }
    }

    /// What is missing for `def` to start (None = ready).
    pub fn missing(&self, def: &SourceDef) -> Option<String> {
        match &self.runtime {
            Err(e) => Some(e.clone()),
            Ok(_) if def.folder && !self.settings.folders.contains_key(def.id) => {
                Some(t!("No folder chosen yet").into())
            }
            Ok(rt) => rt.check(def).err(),
        }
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
async fn register(
    core: Muzic,
    existing: Option<String>,
    url: String,
    password: Option<String>,
) -> Result<String, String> {
    let id = match existing.and_then(|id| core.by_id(&id)) {
        Some(s) => {
            core.update(&s.id, |s| {
                s.url = url.clone();
                s.password = password.clone();
                s.auth = if password.is_some() {
                    Auth::Password
                } else {
                    Auth::None
                };
                s.enabled = true;
            });
            s.id
        }
        None => {
            core.add(&url, password.as_deref())
                .await
                .map_err(|e| e.to_string())?
                .id
        }
    };
    core.refresh_manifest(&id).await;
    core.check(&id).await;
    Ok(id)
}

impl MuzicApp {
    fn save_repo_settings(&self) {
        let _ = self.core.store().set(KEY_REPO, &self.repo.settings);
    }

    /// On app start: restart what ran last; detect crashed processes.
    pub fn init_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for def in self
            .repo
            .settings
            .running
            .clone()
            .iter()
            .filter_map(|id| source(id))
        {
            self.repo_start(def, window, cx);
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let alive = this.update(cx, |this, cx| {
                    let mut changed = false;
                    for e in this.repo.entries.values_mut() {
                        if let Some(src) = &mut e.source
                            && !src.is_running()
                        {
                            let tail = src
                                .log_tail()
                                .into_iter()
                                .rev()
                                .take(3)
                                .rev()
                                .collect::<Vec<_>>()
                                .join(" · ");
                            e.error = Some(t!("{} stopped. {}", src.def().name, tail));
                            e.source = None;
                            e.tunnel = None;
                            changed = true;
                        }
                        if let Some(t) = &mut e.tunnel
                            && !t.is_running()
                        {
                            e.tunnel = None;
                            changed = true;
                        }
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

    pub fn repo_start(
        &mut self,
        def: &'static SourceDef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(rt) = self.repo.runtime.clone() else {
            return;
        };
        let entry = self.repo.entries.entry(def.id).or_default();
        if entry.busy || entry.source.is_some() {
            return;
        }
        entry.busy = true;
        entry.error = None;

        let pw = self
            .repo
            .passwords
            .get(def.id)
            .map(|i| i.read(cx).value().trim().to_string())
            .unwrap_or_default();
        let password = (!pw.is_empty()).then_some(pw);
        match &password {
            Some(pw) => self
                .repo
                .settings
                .passwords
                .insert(def.id.into(), pw.clone()),
            None => self.repo.settings.passwords.remove(def.id),
        };
        let opts = RepoOptions {
            password,
            // Fixed key so audio links survive a restart
            signing_secret: Some(
                self.repo
                    .settings
                    .signing_secret
                    .get_or_insert_with(muzic_host::repo::new_secret)
                    .clone(),
            ),
            folder: self.repo.settings.folders.get(def.id).cloned(),
        };
        self.save_repo_settings();
        cx.notify();

        let core = self.core.clone();
        let existing = self.repo.settings.source_ids.get(def.id).cloned();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move {
                let src = RepoSource::start(def, opts.clone(), &rt)
                    .await
                    .map_err(|e| e.to_string())?;
                let id = register(core, existing, src.local_url(), opts.password).await?;
                Ok::<_, String>((src, id))
            })
            .await;
            this.update_in(cx, |this, window, cx| {
                let e = this.repo.entries.entry(def.id).or_default();
                e.busy = false;
                match res {
                    Ok((src, id)) => {
                        e.source = Some(src);
                        this.repo.settings.source_ids.insert(def.id.into(), id);
                        if !this.repo.settings.running.iter().any(|r| r == def.id) {
                            this.repo.settings.running.push(def.id.into());
                        }
                        this.save_repo_settings();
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
        if let Some(e) = self.repo.entries.get_mut(def.id) {
            let (src, tunnel) = (e.source.take(), e.tunnel.take());
            // Stop the processes on the Tokio runtime
            crate::rt::rt().spawn(async move { drop((src, tunnel)) });
            e.error = None;
        }
        if let Some(id) = self.repo.settings.source_ids.get(def.id) {
            self.core.update(id, |s| s.enabled = false);
        }
        self.repo.settings.running.retain(|r| r != def.id);
        self.save_repo_settings();
        cx.notify();
    }

    /// Pick the folder for a source with `folder`; if it's running, restart it with it.
    pub fn repo_pick_folder(
        &mut self,
        def: &'static SourceDef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("Choose folder").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(folder) = paths.into_iter().next()
            {
                this.update_in(cx, |this, window, cx| {
                    this.repo.settings.folders.insert(def.id.into(), folder);
                    this.save_repo_settings();
                    if this
                        .repo
                        .entries
                        .get(def.id)
                        .is_some_and(|e| e.source.is_some())
                    {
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

    pub fn repo_toggle_tunnel(
        &mut self,
        def: &'static SourceDef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(e) = self.repo.entries.get_mut(def.id) else {
            return;
        };
        if let Some(mut t) = e.tunnel.take() {
            t.stop();
            cx.notify();
            return;
        }
        let Some(port) = e.source.as_ref().map(|s| s.port()) else {
            return;
        };
        if !self.repo.settings.passwords.contains_key(def.id) {
            window.push_notification(t!("Note: without a password, anyone with the address can stream over your connection."), cx);
        }
        e.tunnel_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move { QuickTunnel::start(port).await }).await;
            this.update_in(cx, |this, window, cx| {
                let e = this.repo.entries.entry(def.id).or_default();
                e.tunnel_busy = false;
                match res {
                    Ok(t) => e.tunnel = Some(t),
                    Err(err) => window.push_notification(err.to_string(), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ---------- Rendering ----------

    pub fn render_repo_sources(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let mut col = v_flex().gap_3();
        if let Err(e) = &self.repo.runtime {
            col = col.child(
                div()
                    .text_sm()
                    .text_color(theme.danger)
                    .child(t!("Not available: {}", e)),
            );
        }
        for (ix, def) in SOURCES.iter().enumerate() {
            col = col.child(self.render_repo_card(ix, def, cx));
        }
        col.into_any_element()
    }

    fn render_repo_card(
        &self,
        ix: usize,
        def: &'static SourceDef,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let e = self.repo.entries.get(def.id);
        let running = e.is_some_and(|e| e.source.is_some());
        let busy = e.is_some_and(|e| e.busy);
        let missing = self.repo.missing(def);
        let status: (Hsla, String) = if busy {
            (theme.warning, t!("Starting …").into())
        } else if let Some(src) = e.and_then(|e| e.source.as_ref()) {
            (theme.success, t!("Running · {}", src.local_url()))
        } else if let Some(m) = &missing {
            (theme.muted_foreground, m.clone())
        } else {
            (theme.muted_foreground, t!("Stopped").into())
        };

        let mut card = v_flex()
            .gap_3()
            .p_4()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().font_semibold().child(def.name))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(def.description),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .text_sm()
                                    .child(div().size(px(8.)).rounded_full().bg(status.0))
                                    .child(status.1),
                            ),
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
            );
        if def.folder {
            let folder = self
                .repo
                .settings
                .folders
                .get(def.id)
                .map(|f| f.display().to_string());
            card = card.child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .px_3()
                            .py_2()
                            .rounded(px(6.))
                            .bg(theme.secondary)
                            .child(folder.unwrap_or_else(|| t!("No folder chosen yet").into())),
                    )
                    .child(
                        Button::new(("repo-folder", ix))
                            .icon(Lucide::FolderOpen)
                            .label(t!("Choose folder …"))
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                                this.repo_pick_folder(def, w, cx)
                            })),
                    ),
            );
        }
        if let Some(pw) = self.repo.passwords.get(def.id) {
            card = card.child(Input::new(pw).mask_toggle().disabled(running || busy));
        }
        if let Some(err) = e.and_then(|e| e.error.clone()) {
            card = card.child(div().text_sm().text_color(theme.danger).child(err));
        }
        if running {
            let e = e.unwrap();
            let url = e.tunnel.as_ref().map(|t| t.public_url().to_string());
            card = card.child(
                h_flex()
                    .gap_3()
                    .pt_1()
                    .child(div().flex_1().text_sm().child(t!(
                        "Publicly reachable (Cloudflare tunnel, no port forwarding)"
                    )))
                    .when(e.tunnel_busy, |el| {
                        el.child(Icon::new(Lucide::LoaderCircle).small())
                    })
                    .child(
                        Switch::new(("repo-tunnel", ix))
                            .checked(url.is_some())
                            .disabled(e.tunnel_busy)
                            .on_change(cx.listener(move |this, _: &bool, w, cx| {
                                this.repo_toggle_tunnel(def, w, cx)
                            })),
                    ),
            );
            if let Some(url) = url {
                let u2 = url.clone();
                card = card.child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .px_3()
                                .py_2()
                                .rounded(px(6.))
                                .bg(theme.secondary)
                                .font_family("monospace")
                                .child(url),
                        )
                        .child(
                            Button::new(("repo-copy", ix))
                                .icon(Lucide::Copy)
                                .label(t!("Copy"))
                                .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| {
                                    this.copy(u2.clone(), w, cx)
                                })),
                        ),
                );
                card = card.child(div().text_sm().text_color(theme.muted_foreground).child(t!("Add this address as a source in the web app or another Muzic app, with the password above. It changes every time the tunnel starts.")));
                if !self.repo.settings.passwords.contains_key(def.id) {
                    card = card.child(div().text_sm().text_color(theme.warning).child(t!("Warning: without a password, anyone who knows the address can use this source.")));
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
