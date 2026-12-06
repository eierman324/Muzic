//! Quellen aus dem Repo (`sources/`) per One-Click hosten: Wikimedia Commons,
//! Musopen, Audius und YouTube Music. Jede läuft als eigener Prozess unter der
//! mitgelieferten Deno-Laufzeit und wird automatisch in dieser App eingetragen;
//! auf Wunsch zusätzlich über einen Quick Tunnel öffentlich erreichbar.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use muzic_core::{Auth, Muzic};
use muzic_host::{QuickTunnel, RepoKind, RepoOptions, RepoSource, Runtime, Tunnel};
use serde::{Deserialize, Serialize};

use crate::rt::run;
use crate::state::MuzicApp;

const KEY_REPO: &str = "repoSources";

/// Gespeichert: was beim nächsten Start wieder laufen soll und welche
/// Quelle in der App zu welcher Repo-Quelle gehört.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RepoSettings {
    #[serde(default)]
    pub running: Vec<RepoKind>,
    #[serde(default)]
    pub source_ids: HashMap<RepoKind, String>,
    #[serde(default)]
    pub ytm_password: Option<String>,
    #[serde(default)]
    pub signing_secret: Option<String>,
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
    pub entries: HashMap<RepoKind, RepoEntry>,
    pub runtime: Result<Runtime, String>,
    pub ytm_pw: Entity<InputState>,
}

impl RepoUi {
    pub fn new(core: &Muzic, window: &mut Window, cx: &mut App) -> RepoUi {
        let settings: RepoSettings = core.store().get(KEY_REPO).unwrap_or_default();
        let ytm_pw = cx.new(|cx| {
            let s = InputState::new(window, cx).placeholder("Passwort (empfohlen für den Tunnel)").masked(true);
            match &settings.ytm_password {
                Some(pw) => s.default_value(pw.clone()),
                None => s,
            }
        });
        RepoUi {
            settings,
            entries: RepoKind::ALL.iter().map(|k| (*k, RepoEntry::default())).collect(),
            runtime: Runtime::locate().map_err(|e| e.to_string()),
            ytm_pw,
        }
    }

    pub fn is_running(&self, kind: RepoKind) -> bool {
        self.entries.get(&kind).is_some_and(|e| e.source.is_some())
    }

    /// Was fehlt, damit `kind` starten kann (None = startbereit).
    pub fn missing(&self, kind: RepoKind) -> Option<String> {
        match &self.runtime {
            Err(e) => Some(e.clone()),
            Ok(rt) => rt.check(kind).err(),
        }
    }

    /// Alle Prozesse sofort beenden (App wird geschlossen).
    pub fn kill_all(&mut self) {
        for e in self.entries.values_mut() {
            e.tunnel.take();
            e.source.take();
        }
    }
}

/// Trägt eine lokal laufende Quelle in der App ein bzw. aktualisiert sie.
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

    /// Beim App-Start: was zuletzt lief, wieder starten; abgestürzte Prozesse erkennen.
    pub fn init_repo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for kind in self.repo.settings.running.clone() {
            self.repo_start(kind, window, cx);
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let alive = this.update(cx, |this, cx| {
                    let mut changed = false;
                    for (kind, e) in this.repo.entries.iter_mut() {
                        if let Some(src) = &mut e.source
                            && !src.is_running()
                        {
                            let tail = src.log_tail().into_iter().rev().take(3).rev().collect::<Vec<_>>().join(" · ");
                            e.error = Some(format!("{} wurde beendet. {tail}", kind.name()));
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

    pub fn repo_start(&mut self, kind: RepoKind, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(rt) = self.repo.runtime.clone() else { return };
        let entry = self.repo.entries.entry(kind).or_default();
        if entry.busy || entry.source.is_some() {
            return;
        }
        entry.busy = true;
        entry.error = None;

        let mut opts = RepoOptions::default();
        if kind.supports_password() {
            let pw = self.repo.ytm_pw.read(cx).value().trim().to_string();
            opts.password = (!pw.is_empty()).then_some(pw);
            self.repo.settings.ytm_password = opts.password.clone();
            // Fester Schlüssel, damit Audio-Links einen Neustart überleben
            opts.signing_secret = Some(self.repo.settings.signing_secret.get_or_insert_with(muzic_host::repo::new_secret).clone());
            self.save_repo_settings();
        }
        cx.notify();

        let core = self.core.clone();
        let existing = self.repo.settings.source_ids.get(&kind).cloned();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move {
                let src = RepoSource::start(kind, opts.clone(), &rt).await.map_err(|e| e.to_string())?;
                let id = register(core, existing, src.local_url(), opts.password).await?;
                Ok::<_, String>((src, id))
            })
            .await;
            this.update_in(cx, |this, window, cx| {
                let e = this.repo.entries.entry(kind).or_default();
                e.busy = false;
                match res {
                    Ok((src, id)) => {
                        e.source = Some(src);
                        this.repo.settings.source_ids.insert(kind, id);
                        if !this.repo.settings.running.contains(&kind) {
                            this.repo.settings.running.push(kind);
                        }
                        this.save_repo_settings();
                        // Startseite mit der neuen Quelle neu laden
                        if this.page == crate::state::Page::Home && !this.now_playing {
                            this.load_page(cx);
                        }
                    }
                    Err(err) => {
                        e.error = Some(err.clone());
                        window.push_notification(format!("{}: {err}", kind.name()), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn repo_stop(&mut self, kind: RepoKind, cx: &mut Context<Self>) {
        if let Some(e) = self.repo.entries.get_mut(&kind) {
            let (src, tunnel) = (e.source.take(), e.tunnel.take());
            // Prozesse auf der Tokio-Laufzeit beenden
            crate::rt::rt().spawn(async move { drop((src, tunnel)) });
            e.error = None;
        }
        if let Some(id) = self.repo.settings.source_ids.get(&kind) {
            self.core.update(id, |s| s.enabled = false);
        }
        self.repo.settings.running.retain(|k| *k != kind);
        self.save_repo_settings();
        cx.notify();
    }

    /// One-Click: alle startbereiten Quellen starten bzw. alle stoppen.
    pub fn repo_toggle_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let any_running = RepoKind::ALL.iter().any(|k| self.repo.is_running(*k));
        for kind in RepoKind::ALL {
            if any_running {
                self.repo_stop(kind, cx);
            } else if self.repo.missing(kind).is_none() {
                self.repo_start(kind, window, cx);
            }
        }
    }

    pub fn repo_toggle_tunnel(&mut self, kind: RepoKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.repo.entries.get_mut(&kind) else { return };
        if let Some(mut t) = e.tunnel.take() {
            t.stop();
            cx.notify();
            return;
        }
        let Some(port) = e.source.as_ref().map(|s| s.port()) else { return };
        if kind.supports_password() && self.repo.settings.ytm_password.is_none() {
            window.push_notification("Hinweis: Ohne Passwort kann jeder mit der Adresse über deinen Anschluss streamen.", cx);
        }
        e.tunnel_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let res = run(async move { QuickTunnel::start(port).await }).await;
            this.update_in(cx, |this, window, cx| {
                let e = this.repo.entries.entry(kind).or_default();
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

    // ---------- Darstellung ----------

    pub fn render_repo_sources(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let any_running = RepoKind::ALL.iter().any(|k| self.repo.is_running(*k));
        let any_busy = self.repo.entries.values().any(|e| e.busy);

        let mut col = v_flex().gap_3().child(
            h_flex()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .child(div().text_xl().font_bold().child("Quellen aus dem Repo"))
                        .child(div().text_sm().text_color(theme.muted_foreground).child("Die fertigen Quellen aus sources/ auf diesem Gerät betreiben – ohne Docker, Cloudflare-Konto oder Terminal.")),
                )
                .child(
                    Button::new("repo-all")
                        .when(any_running, |b| b.danger().icon(Lucide::CircleStop).label("Alle stoppen"))
                        .when(!any_running, |b| b.primary().icon(Lucide::Play).label("Alle starten"))
                        .loading(any_busy)
                        .disabled(self.repo.runtime.is_err())
                        .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.repo_toggle_all(w, cx))),
                ),
        );
        if let Err(e) = &self.repo.runtime {
            col = col.child(div().text_sm().text_color(theme.danger).child(format!("Nicht verfügbar: {e}")));
        }
        for kind in RepoKind::ALL {
            col = col.child(self.render_repo_card(kind, cx));
        }
        col.into_any_element()
    }

    fn render_repo_card(&self, kind: RepoKind, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let e = self.repo.entries.get(&kind);
        let running = e.is_some_and(|e| e.source.is_some());
        let busy = e.is_some_and(|e| e.busy);
        let missing = self.repo.missing(kind);
        let status: (Hsla, String) = if busy {
            (theme.warning, "Startet …".into())
        } else if let Some(src) = e.and_then(|e| e.source.as_ref()) {
            (theme.success, format!("Läuft · {}", src.local_url()))
        } else if let Some(m) = &missing {
            (theme.muted_foreground, format!("Nicht verfügbar: {m}"))
        } else {
            (theme.muted_foreground, "Gestoppt".into())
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
                            .child(div().font_semibold().child(kind.name()))
                            .child(div().text_sm().text_color(theme.muted_foreground).child(kind.description()))
                            .child(h_flex().gap_2().text_sm().child(div().size(px(8.)).rounded_full().bg(status.0)).child(status.1)),
                    )
                    .child(
                        Switch::new(("repo-run", kind as usize))
                            .checked(running || busy)
                            .disabled(busy || missing.is_some())
                            .on_change(cx.listener(move |this, on: &bool, w, cx| {
                                if *on {
                                    this.repo_start(kind, w, cx)
                                } else {
                                    this.repo_stop(kind, cx)
                                }
                            })),
                    ),
            );
        if kind.supports_password() {
            card = card.child(Input::new(&self.repo.ytm_pw).mask_toggle().disabled(running || busy));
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
                    .child(div().flex_1().text_sm().child("Von unterwegs erreichbar (Cloudflare-Tunnel)"))
                    .when(e.tunnel_busy, |el| el.child(Icon::new(Lucide::LoaderCircle).small()))
                    .child(Switch::new(("repo-tunnel", kind as usize)).checked(url.is_some()).disabled(e.tunnel_busy).on_change(cx.listener(move |this, _: &bool, w, cx| this.repo_toggle_tunnel(kind, w, cx)))),
            );
            if let Some(url) = url {
                let u2 = url.clone();
                card = card.child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().truncate().px_3().py_2().rounded(px(6.)).bg(theme.secondary).font_family("monospace").child(url))
                        .child(Button::new(("repo-copy", kind as usize)).icon(Lucide::Copy).label("Kopieren").on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.copy(u2.clone(), w, cx)))),
                );
            }
        }
        card.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{RepoKind, RepoSettings};

    #[test]
    fn settings_roundtrip() {
        let mut s = RepoSettings { running: vec![RepoKind::Audius, RepoKind::YoutubeMusic], ..Default::default() };
        s.source_ids.insert(RepoKind::YoutubeMusic, "abc".into());
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"youtube-music\":\"abc\""), "{json}");
        let back: RepoSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.running, s.running);
        assert_eq!(back.source_ids.get(&RepoKind::YoutubeMusic).map(String::as_str), Some("abc"));
    }
}
