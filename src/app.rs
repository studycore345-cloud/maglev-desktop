//! The Maglev Desktop window: navigation, Home, dialogs and the shared plumbing every
//! screen relies on. Downloads live in `app/home.rs`, the other screens in `app/pages.rs`,
//! and the drawing primitives in `app/widgets.rs`.

pub mod widgets;

mod home;
mod pages;
mod settings;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, Align, Align2, Area, CornerRadius, CursorIcon, Frame, Id, Label, Layout, Margin, Modal, Order, Panel, Rect,
    Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
};

use crate::browser::Browser;
use crate::clipboard;
use crate::engine::{Engine, QualityRequest, ToastKind};
use crate::models::*;
use crate::store;
use crate::theme::{self, tint, Fonts, Theme};
use widgets::*;

pub const NAV_WIDTH: f32 = 216.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Downloads,
    Browser,
    Torrents,
    Feeds,
    Subtitles,
    Settings,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Page::Home => "Home",
            Page::Downloads => "Downloads",
            Page::Browser => "Browser",
            Page::Torrents => "Torrents",
            Page::Feeds => "Feeds",
            Page::Subtitles => "Subtitles",
            Page::Settings => "Settings",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Page::Home => Icon::Home,
            Page::Downloads => Icon::Download,
            Page::Browser => Icon::Globe,
            Page::Torrents => Icon::Magnet,
            Page::Feeds => Icon::Rss,
            Page::Subtitles => Icon::Captions,
            Page::Settings => Icon::Gear,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DlFilter {
    All,
    InProgress,
    Finished,
}

pub struct LinkPending {
    pub before_len: usize,
    pub text: String,
    pub at: Instant,
}

pub struct ConfirmDelete {
    pub id: String,
    pub title: String,
    pub filename: String,
}

pub struct ToolInfo {
    pub yt_dlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
}

impl ToolInfo {
    pub fn probe() -> Self {
        Self { yt_dlp: store::find_tool("yt-dlp"), ffmpeg: store::find_tool("ffmpeg"), ffprobe: store::find_tool("ffprobe") }
    }
}

pub struct MaglevApp {
    pub engine: Arc<Engine>,
    pub page: Page,
    pub theme: Theme,
    pub theme_key: Option<(ThemeChoice, AccentChoice, FontStyle, bool)>,

    // Home
    pub link_input: String,
    pub link_pending: Option<LinkPending>,
    pub focus_link: bool,

    // Downloads
    pub dl_filter: DlFilter,
    pub dl_search: String,
    pub confirm_delete: Option<ConfirmDelete>,
    pub confirm_delete_file: bool,

    // Quality picker
    pub quality: Option<QualityRequest>,
    pub quality_pick: usize,
    pub quality_dir: Option<String>,

    // Torrents
    pub torrent_query: String,
    pub torrent_add: String,
    pub torrent_source: usize,

    // Feeds
    pub feed_input: String,
    pub feed_words: HashMap<String, String>,

    // Settings
    pub allow_text: String,
    pub allow_sig: Vec<String>,
    pub adblock_sig: (bool, Vec<String>),
    pub tools: ToolInfo,
    pub settings_dirty: bool,

    // Browser
    pub browser: Option<Browser>,
    pub browser_err: Option<String>,
    pub browser_started: bool,
    pub browser_addr: String,
    pub browser_synced_url: String,
    pub browser_show_media: bool,
    pub browser_fallback_addr: String,
    pub win: Option<Arc<winit::window::Window>>,

    // Clipboard
    pub clip_seq: u32,
    pub clip_inited: bool,

    pub startup: Vec<String>,
    pub first_frame: bool,
}

impl MaglevApp {
    pub fn new(cc: &eframe::CreationContext<'_>, engine: Arc<Engine>, startup: Vec<String>) -> Self {
        let settings = engine.state.lock().settings.clone();
        let theme = theme::apply(&cc.egui_ctx, &settings);
        let key = (settings.theme, settings.accent, settings.font_style, theme.dark);

        let waker_ctx = cc.egui_ctx.clone();
        engine.set_waker(Arc::new(move || waker_ctx.request_repaint()));
        engine.start();

        let allow_sig = settings.adblock_allowlist.clone();
        let allow_text = allow_sig.join("\n");
        let adblock_sig = (settings.adblock_enabled, allow_sig.clone());
        engine.adblock.set_enabled(settings.adblock_enabled);
        engine.adblock.set_allowlist(&allow_sig);
        engine.adblock.build_local();

        Self {
            engine,
            page: Page::Home,
            theme,
            theme_key: Some(key),
            link_input: String::new(),
            link_pending: None,
            focus_link: false,
            dl_filter: DlFilter::All,
            dl_search: String::new(),
            confirm_delete: None,
            confirm_delete_file: false,
            quality: None,
            quality_pick: 0,
            quality_dir: None,
            torrent_query: String::new(),
            torrent_add: String::new(),
            torrent_source: 0,
            feed_input: String::new(),
            feed_words: HashMap::new(),
            allow_text,
            allow_sig,
            adblock_sig,
            tools: ToolInfo::probe(),
            settings_dirty: false,
            browser: None,
            browser_err: None,
            browser_started: false,
            browser_addr: String::new(),
            browser_synced_url: String::new(),
            browser_show_media: false,
            browser_fallback_addr: String::new(),
            win: cc.winit_window().cloned(),
            clip_seq: 0,
            clip_inited: false,
            startup,
            first_frame: true,
        }
    }

    /// Edit persisted settings from any screen and schedule a save.
    pub fn edit_settings<R>(&mut self, f: impl FnOnce(&mut Settings) -> R) -> R {
        let mut st = self.engine.state.lock();
        let r = f(&mut st.settings);
        drop(st);
        self.settings_dirty = true;
        r
    }

    fn on_first_frame(&mut self) {
        if !self.startup.is_empty() {
            for link in std::mem::take(&mut self.startup) {
                self.engine.add_link(link, None);
            }
            self.page = Page::Downloads;
        }
    }

    /// Keeps typography and colours in sync with the saved settings.
    fn sync_theme(&mut self, ctx: &egui::Context) {
        let s = self.engine.state.lock().settings.clone();
        let ctx_dark = ctx.theme() == egui::Theme::Dark;
        let want_dark = match s.theme {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => ctx_dark,
        };
        let key = (s.theme, s.accent, s.font_style, want_dark);
        if self.theme_key != Some(key) {
            self.theme = theme::apply(ctx, &s);
            self.theme_key = Some((s.theme, s.accent, s.font_style, self.theme.dark));
        }
    }

    fn sync_after_frame(&mut self) {
        let s = self.engine.state.lock().settings.clone();
        let sig = (s.adblock_enabled, s.adblock_allowlist.clone());
        if self.adblock_sig != sig {
            self.engine.adblock.set_enabled(s.adblock_enabled);
            self.engine.adblock.set_allowlist(&s.adblock_allowlist);
            self.adblock_sig = sig.clone();
        }
        if self.allow_sig != s.adblock_allowlist && self.page != Page::Settings {
            self.allow_sig = s.adblock_allowlist.clone();
            self.allow_text = self.allow_sig.join("\n");
        }
        if self.settings_dirty {
            self.settings_dirty = false;
            self.engine.mark_dirty();
        }
    }

    fn poll_backend(&mut self, _ctx: &egui::Context) {
        // Pick up the next "choose a quality" request before any screen is drawn, so the
        // Browser can step aside for the dialog.
        if self.quality.is_none() {
            let next = {
                let mut q = self.engine.quality_requests.lock();
                if q.is_empty() {
                    None
                } else {
                    Some(q.remove(0))
                }
            };
            if let Some(req) = next {
                self.quality = Some(req);
                self.quality_pick = 0;
                self.quality_dir = None;
            }
        }
        // Resolve the "reading link" indicator as soon as the engine produces a result.
        if let Some(p) = self.link_pending.take() {
            let len = self.engine.state.lock().downloads.len();
            let got_quality = self.quality.is_some();
            let errored = {
                let toasts = self.engine.toasts.lock();
                toasts.iter().any(|t| t.kind == ToastKind::Error && t.created > p.at)
            };
            let done = len > p.before_len || got_quality || errored;
            if !done && p.at.elapsed() <= Duration::from_secs(45) {
                self.link_pending = Some(p);
            } else if (len > p.before_len || got_quality) && self.link_input.trim() == p.text {
                self.link_input.clear();
            }
        }
        // A save request raised inside the built-in browser (bridge mailbox).
        let pending = self.engine.browser.lock().pending_save.take();
        if let Some(save) = pending {
            self.engine.browser_save(save);
        }
    }

    fn clipboard_watch(&mut self, _ctx: &egui::Context) {
        let enabled = self.engine.state.lock().settings.clipboard_watch;
        if !enabled {
            return;
        }
        let seq = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        if !self.clip_inited {
            self.clip_inited = true;
            self.clip_seq = seq;
            return;
        }
        if seq == self.clip_seq {
            return;
        }
        self.clip_seq = seq;
        let Some(raw) = clipboard::get_text() else { return };
        let text = raw.trim().to_string();
        if !looks_like_link(&text) {
            return;
        }
        let prev = {
            let mut seen = self.engine.clipboard_seen.lock();
            if *seen == text {
                return;
            }
            std::mem::replace(&mut *seen, text.clone())
        };
        let current = self.link_input.trim().to_string();
        if current.is_empty() || current == prev {
            self.link_input = text;
            if self.page == Page::Home && self.link_pending.is_none() {
                self.focus_link = true;
                self.engine.toast(ToastKind::Info, "Link pasted from your clipboard. Press Download to start.");
            }
        }
    }

    pub fn has_live_work(&self) -> bool {
        if self.link_pending.is_some() || self.engine.feed_checking_any.load(Ordering::Relaxed) {
            return true;
        }
        if !self.engine.toasts.lock().is_empty() {
            return true;
        }
        if self.engine.search.lock().loading || self.engine.subtitles.lock().loading || self.engine.subtitles.lock().download_id.is_some() {
            return true;
        }
        if let Some(b) = &self.browser {
            if b.shared.lock().loading {
                return true;
            }
        }
        self.engine.state.lock().downloads.iter().any(|d| d.is_active())
    }

    // -----------------------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------------------

    fn nav(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();
        let (active_count, feed_fresh) = {
            let st = self.engine.state.lock();
            (
                st.downloads.iter().filter(|d| d.is_active()).count() as u32,
                st.feeds.iter().filter(|fd| !fd.paused && fd.episodes.iter().any(|e| !e.downloaded)).count() as u32,
            )
        };
        let mut go: Option<Page> = None;

        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            paint_logo(ui.painter(), rect, &theme);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(1.0);
                ui.label(RichText::new("MAGLEV").font(f.brand.clone()).color(c.text).extra_letter_spacing(0.6));
                ui.add_space(2.0);
                ui.label(RichText::new("DESKTOP").font(f.brand_small.clone()).color(c.faint).extra_letter_spacing(2.2));
            });
        });
        ui.add_space(20.0);

        Frame::new()
            .inner_margin(Margin { left: 10, right: 10, top: 0, bottom: 0 })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    section_label(ui, &theme, "Workspace");
                });
                ui.add_space(4.0);
                let items: [(Page, Option<u32>); 6] = [
                    (Page::Home, None),
                    (Page::Downloads, if active_count > 0 { Some(active_count) } else { None }),
                    (Page::Browser, None),
                    (Page::Torrents, None),
                    (Page::Feeds, if feed_fresh > 0 { Some(feed_fresh) } else { None }),
                    (Page::Subtitles, None),
                ];
                for (p, badge) in items {
                    if nav_item(ui, &theme, p.icon(), p.label(), self.page == p, badge).clicked() {
                        go = Some(p);
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    section_label(ui, &theme, "App");
                });
                ui.add_space(4.0);
                if nav_item(ui, &theme, Icon::Gear, "Settings", self.page == Page::Settings, None).clicked() {
                    go = Some(Page::Settings);
                }
            });
        if let Some(p) = go {
            if p != self.page {
                self.page = p;
                if p == Page::Torrents || p == Page::Home {
                    // keep whatever is typed
                }
            }
        }

        // Footer: honest runtime status, not decoration.
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(14.0);
            Frame::new()
                .inner_margin(Margin { left: 20, right: 14, top: 0, bottom: 0 })
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let ab_on = self.engine.adblock.enabled.load(Ordering::Relaxed);
                        let ready = self.engine.adblock.ready.load(Ordering::Relaxed);
                        let building = self.engine.adblock.building.load(Ordering::Relaxed);
                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                            icon(ui.painter(), Icon::Shield, ir, if ab_on && ready { c.accent_text } else { c.faint }, 2.0);
                            let txt = if !ab_on {
                                "Ad blocking off".to_string()
                            } else if building && !ready {
                                "Ad blocking starting".to_string()
                            } else if ready {
                                format!("Ads blocked: {}", self.engine.adblock.stats.blocked.load(Ordering::Relaxed))
                            } else {
                                "Ad blocking unavailable".to_string()
                            };
                            ui.label(RichText::new(txt).font(f.mono_small.clone()).color(if ab_on && ready { c.muted } else { c.faint }));
                        });
                        ui.label(
                            RichText::new(format!("Free & open source · v{}", APP_VERSION))
                                .font(f.mono_small.clone())
                                .color(c.faint),
                        );
                    });
                });
        });
    }

    // -----------------------------------------------------------------------------------
    // Toasts
    // -----------------------------------------------------------------------------------

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let toasts = self.engine.toasts.lock().clone();
        if toasts.is_empty() {
            return;
        }
        let theme = self.theme.clone();
        let c = &theme.c;
        let mut dismiss: Option<u64> = None;
        Area::new(Id::unique("maglev_toasts"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-22.0, -20.0))
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(430.0);
                ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for t in toasts.iter().rev().take(3) {
                        let (color, ic) = match t.kind {
                            ToastKind::Info => (c.accent_text, Icon::Info),
                            ToastKind::Success => (c.success, Icon::Check),
                            ToastKind::Error => (c.danger, Icon::Alert),
                        };
                        Frame::new()
                            .fill(c.raised)
                            .stroke(Stroke::new(1.0, tint(color, 0.55)))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin { left: 14, right: 8, top: 9, bottom: 9 })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                    icon(ui.painter(), ic, ir, color, 2.0);
                                    ui.add(Label::new(RichText::new(&t.text).font(theme.f.body_small.clone()).color(c.text)).wrap());
                                    if icon_button(ui, &theme, Icon::X, "Dismiss", false).clicked() {
                                        dismiss = Some(t.id);
                                    }
                                });
                            });
                    }
                });
            });
        if let Some(id) = dismiss {
            self.engine.toasts.lock().retain(|t| t.id != id);
        }
    }

    // -----------------------------------------------------------------------------------
    // Quality picker
    // -----------------------------------------------------------------------------------

    fn quality_modal(&mut self, ctx: &egui::Context) {
        if self.quality.is_none() {
            let next = {
                let mut q = self.engine.quality_requests.lock();
                if q.is_empty() {
                    None
                } else {
                    Some(q.remove(0))
                }
            };
            if let Some(req) = next {
                self.quality = Some(req);
                self.quality_pick = 0;
                self.quality_dir = None;
            }
        }
        let Some(req) = self.quality.clone() else { return };
        if req.info.qualities.is_empty() {
            self.engine.toast(ToastKind::Error, "No downloadable formats were found for this link.");
            self.quality = None;
            return;
        }
        if self.quality_pick >= req.info.qualities.len() {
            self.quality_pick = 0;
        }
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();
        let dir = self.quality_dir.clone().unwrap_or_else(|| self.engine.download_dir());

        #[derive(PartialEq)]
        enum Act {
            None,
            Cancel,
            Confirm,
        }
        let mut act = Act::None;
        let mut picked: Option<usize> = None;
        let mut new_dir: Option<String> = None;

        let modal = Modal::new(Id::unique("maglev_quality"))
            .frame(
                Frame::new()
                    .fill(c.surface)
                    .stroke(Stroke::new(1.0, c.border))
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(540.0);
                ui.label(RichText::new("Choose a quality").font(Fonts::sized(&f.heading, 22.0)).color(c.text));
                ui.add_space(3.0);
                ui.label(
                    RichText::new("Pick the format to save. Video comes with sound, or choose audio only.")
                        .font(f.body_small.clone())
                        .color(c.muted),
                );
                ui.add_space(14.0);

                Frame::new()
                    .fill(c.raised)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (tr, _) = ui.allocate_exact_size(vec2(58.0, 42.0), Sense::hover());
                            ui.painter().rect_filled(tr, CornerRadius::same(8), tint(c.accent, 0.12));
                            icon(ui.painter(), Icon::Film, Rect::from_center_size(tr.center(), vec2(22.0, 22.0)), c.accent_text, 1.8);
                            ui.add_space(2.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.set_max_width(430.0);
                                ui.add(Label::new(RichText::new(&req.info.title).font(f.body_strong.clone()).color(c.text)).truncate());
                                let mut meta: Vec<String> = Vec::new();
                                if !req.info.uploader.trim().is_empty() {
                                    meta.push(req.info.uploader.clone());
                                }
                                if !req.info.extractor.trim().is_empty() {
                                    meta.push(req.info.extractor.clone());
                                }
                                if req.info.duration_secs.unwrap_or(0) > 0 {
                                    meta.push(format_duration(req.info.duration_secs));
                                }
                                ui.label(RichText::new(meta.join(" · ")).font(f.mono_small.clone()).color(c.muted));
                            });
                        });
                    });
                ui.add_space(12.0);

                ScrollArea::vertical().id_salt("quality_rows").max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (i, q) in req.info.qualities.iter().enumerate() {
                        let selected = i == self.quality_pick;
                        let fill = if selected { tint(c.accent, 0.09) } else { c.surface };
                        let stroke = Stroke::new(1.0, if selected { c.accent } else { c.border });
                        let inner_w = ui.available_width();
                        let resp = Frame::new()
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_min_width((inner_w - 26.0).max(10.0));
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                    let ring = if selected { c.accent } else { c.border_strong };
                                    ui.painter().circle_stroke(r.center(), 7.5, Stroke::new(1.5, ring));
                                    if selected {
                                        ui.painter().circle_filled(r.center(), 3.8, c.accent);
                                    }
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.horizontal(|ui| {
                                            let fg = if selected { c.accent_text } else { c.text };
                                            ui.label(RichText::new(&q.label).font(f.body_strong.clone()).color(fg));
                                            if let Some(b) = &q.badge {
                                                tag(ui, &theme, b, c.accent_text);
                                            }
                                        });
                                        if !q.note.trim().is_empty() {
                                            ui.label(RichText::new(&q.note).font(f.body_small.clone()).color(c.muted));
                                        }
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let size = q
                                            .estimated_bytes
                                            .map(|b| format!("≈ {}", format_size(b)))
                                            .unwrap_or_else(|| "—".to_string());
                                        ui.label(RichText::new(size).font(f.mono.clone()).color(if selected { c.text } else { c.muted }));
                                    });
                                });
                            })
                            .response;
                        let click = ui.interact(resp.rect, ui.scope_id().with(("qrow", i, req.request_id)), Sense::click());
                        let click = click.on_hover_cursor(CursorIcon::PointingHand);
                        if click.clicked() {
                            picked = Some(i);
                        }
                    }
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("SAVES TO").font(f.mono_small.clone()).color(c.faint).extra_letter_spacing(1.2));
                    ui.add(Label::new(RichText::new(&dir).font(f.mono_small.clone()).color(c.muted)).truncate());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button_small(ui, &theme, Some(Icon::Folder), "Change", BtnKind::Ghost).clicked() {
                            if let Some(p) = rfd::FileDialog::new().set_directory(&dir).pick_folder() {
                                new_dir = Some(p.to_string_lossy().into_owned());
                            }
                        }
                    });
                });
                ui.add_space(10.0);
                hline(ui, &theme);
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let audio = req.info.qualities.get(self.quality_pick).map(|q| q.audio_only).unwrap_or(false);
                    let label = if audio { "Download audio" } else { "Download video" };
                    if button(ui, &theme, label, BtnKind::Primary).clicked() {
                        act = Act::Confirm;
                    }
                    if button(ui, &theme, "Cancel", BtnKind::Ghost).clicked() {
                        act = Act::Cancel;
                    }
                });
            });

        if let Some(i) = picked {
            self.quality_pick = i;
        }
        if let Some(d) = new_dir {
            self.quality_dir = Some(d);
        }
        if act == Act::Confirm {
            let q = req.info.qualities[self.quality_pick].clone();
            self.engine.confirm_quality(&req.info, &q, req.origin.clone(), self.quality_dir.clone());
            self.quality = None;
            self.quality_dir = None;
            self.page = Page::Downloads;
            self.dl_filter = DlFilter::All;
        } else if act == Act::Cancel || (modal.should_close() && picked.is_none()) {
            self.quality = None;
            self.quality_dir = None;
        }
    }

    // -----------------------------------------------------------------------------------
    // Delete confirmation
    // -----------------------------------------------------------------------------------

    fn delete_modal(&mut self, ctx: &egui::Context) {
        let Some(cd) = self.confirm_delete.as_ref() else { return };
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();
        let title = cd.title.clone();
        let filename = cd.filename.clone();
        let id = cd.id.clone();
        let item_active = self.engine.item(&id).map(|d| d.is_active()).unwrap_or(false);

        #[derive(PartialEq)]
        enum Act {
            None,
            Cancel,
            Remove,
        }
        let mut act = Act::None;
        let modal = Modal::new(Id::unique("maglev_delete"))
            .frame(
                Frame::new()
                    .fill(c.surface)
                    .stroke(Stroke::new(1.0, c.border))
                    .corner_radius(CornerRadius::same(20))
                    .inner_margin(Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new(if item_active { "Stop and remove?" } else { "Remove download?" }).font(Fonts::sized(&f.heading, 20.0)).color(c.text));
                ui.add_space(6.0);
                ui.add(Label::new(RichText::new(&title).font(f.body.clone()).color(c.text)).wrap());
                if filename != title && !filename.is_empty() {
                    ui.label(RichText::new(&filename).font(f.mono_small.clone()).color(c.muted));
                }
                ui.add_space(10.0);
                if item_active {
                    ui.add(
                        Label::new(
                            RichText::new("The transfer stops right away and leaves the list. Any partial file is removed.")
                                .font(f.body_small.clone())
                                .color(c.muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.checkbox(&mut self.confirm_delete_file, RichText::new("Also delete partial files").font(f.body_small.clone()).color(c.text));
                } else {
                    ui.add(
                        Label::new(
                            RichText::new("This only takes it off the list. The saved file stays in your download folder unless you tick the box below.")
                                .font(f.body_small.clone())
                                .color(c.muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    if toggle(ui, &theme, &mut self.confirm_delete_file).changed() {}
                    ui.label(RichText::new("Also delete the file from disk").font(f.body.clone()).color(c.text));
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, &theme, if item_active { "Stop and remove" } else { "Remove" }, BtnKind::Danger).clicked() {
                        act = Act::Remove;
                    }
                    if button(ui, &theme, "Cancel", BtnKind::Secondary).clicked() {
                        act = Act::Cancel;
                    }
                });
            });

        if act == Act::Remove {
            self.engine.remove(&id, self.confirm_delete_file);
            self.confirm_delete = None;
            self.confirm_delete_file = false;
        } else if act == Act::Cancel || modal.should_close() {
            self.confirm_delete = None;
            self.confirm_delete_file = false;
        }
    }
}

impl eframe::App for MaglevApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.win.is_none() {
            self.win = frame.winit_window().cloned();
        }
        if self.first_frame {
            self.first_frame = false;
            self.on_first_frame();
        }

        // Files dropped on the window: .torrent files are added straight away.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() {
            let mut any = false;
            for p in dropped {
                let s = p.to_string_lossy().into_owned();
                let is_torrent = p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("torrent")).unwrap_or(false);
                if is_torrent {
                    self.engine.add_link(s, None);
                    any = true;
                } else {
                    self.engine.toast(ToastKind::Error, "Only .torrent files can be dropped on the window. Paste links on Home.");
                }
            }
            if any {
                self.page = Page::Downloads;
                self.dl_filter = DlFilter::All;
            }
        }

        self.sync_theme(&ctx);
        self.poll_backend(&ctx);

        let theme = self.theme.clone();
        Panel::left("maglev_nav")
            .exact_size(NAV_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(theme.c.sidebar))
            .show(ui, |ui| self.nav(ui));

        egui::CentralPanel::default().frame(Frame::new().fill(theme.c.bg)).show(ui, |ui| match self.page {
            Page::Home => self.home_page(ui),
            Page::Downloads => self.downloads_page(ui),
            Page::Browser => self.browser_page(ui),
            Page::Torrents => self.torrents_page(ui),
            Page::Feeds => self.feeds_page(ui),
            Page::Subtitles => self.subtitles_page(ui),
            Page::Settings => self.settings_page(ui),
        });

        if self.page != Page::Browser {
            if let Some(b) = self.browser.as_mut() {
                b.set_visible(false);
            }
        }

        self.quality_modal(&ctx);
        self.delete_modal(&ctx);
        self.toasts_ui(&ctx);
        self.clipboard_watch(&ctx);
        self.sync_after_frame();

        if self.has_live_work() {
            ctx.request_repaint_after(Duration::from_millis(220));
        }
    }

    fn on_exit(&mut self) {
        self.engine.save_now();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.theme.c.bg;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}

// ---------------------------------------------------------------------------
// Free helpers shared by the pages
// ---------------------------------------------------------------------------

fn looks_like_link(text: &str) -> bool {
    let t = text.trim();
    if t.len() < 8 || t.contains('\n') || t.contains('\r') {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("magnet:")
        || (lower.ends_with(".torrent") && !lower.contains(' '))
}

fn paint_logo(painter: &egui::Painter, rect: Rect, theme: &Theme) {
    let c = &theme.c;
    painter.rect_filled(rect, CornerRadius::same(9), c.accent);
    let s = rect.width() / 30.0;
    let p = |x: f32, y: f32| pos2(rect.left() + x * s, rect.top() + y * s);
    // Two stacked chevrons: the "lev" in Maglev.
    let stroke = Stroke::new((2.8 * s).max(2.0), c.on_accent);
    painter.add(egui::Shape::line(vec![p(8.0, 14.0), p(15.0, 7.5), p(22.0, 14.0)], stroke));
    painter.add(egui::Shape::line(vec![p(8.0, 21.5), p(15.0, 15.0), p(22.0, 21.5)], stroke));
}

fn nav_item(ui: &mut Ui, theme: &Theme, which: Icon, label: &str, active: bool, badge: Option<u32>) -> Response {
    let c = &theme.c;
    let f = &theme.f;
    let full_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(full_w, 38.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if active {
        p.rect_filled(rect, CornerRadius::same(10), c.raised);
        let bar = Rect::from_min_size(pos2(rect.left() + 1.0, rect.center().y - 9.0), vec2(3.0, 18.0));
        p.rect_filled(bar, CornerRadius::same(2), c.accent);
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(10), tint(c.text, 0.05));
    }
    let fg = if active || resp.hovered() { c.text } else { c.muted };
    let ic_color = if active { c.accent_text } else { fg };
    let ir = Rect::from_min_size(pos2(rect.left() + 16.0, rect.center().y - 9.5), vec2(19.0, 19.0));
    icon(p, which, ir, ic_color, 1.9);
    let font = if active { f.body_strong.clone() } else { f.body.clone() };
    let g = p.layout_no_wrap(label.to_string(), font, fg);
    p.galley(pos2(rect.left() + 48.0, rect.center().y - g.size().y / 2.0), g, fg);
    if let Some(n) = badge {
        if n > 0 {
            let txt = n.to_string();
            let fg_b = if active { c.accent_text } else { c.muted };
            let gb = p.layout_no_wrap(txt, f.mono_small.clone(), fg_b);
            let w = gb.size().x + 14.0;
            let br = Rect::from_min_size(pos2(rect.right() - 10.0 - w, rect.center().y - 10.0), vec2(w, 20.0));
            p.rect_filled(br, CornerRadius::same(10), if active { tint(c.accent, 0.16) } else { c.raised });
            p.galley(pos2(br.center().x - gb.size().x / 2.0, br.center().y - gb.size().y / 2.0), gb, fg_b);
        }
    }
    if resp.has_focus() {
        p.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.5, c.accent_text), StrokeKind::Inside);
    }
    resp
}

pub fn open_path_in_explorer(path: &Path) {
    if path.exists() {
        let arg = format!("/select,{}", path.display());
        if std::process::Command::new("explorer").arg(arg).spawn().is_err() {
            if let Some(parent) = path.parent() {
                let _ = open::that(parent);
            }
        }
    } else if let Some(parent) = path.parent() {
        if parent.exists() {
            let _ = open::that(parent);
        }
    }
}

pub fn open_download_dir(engine: &Engine) {
    let dir = engine.download_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Err(e) = open::that(&dir) {
        engine.toast(ToastKind::Error, format!("Couldn't open the download folder: {e}"));
    }
}

pub fn open_saved_file(engine: &Engine, path: &str) {
    let p = Path::new(path);
    if !p.exists() {
        engine.toast(ToastKind::Error, "That file isn't in your download folder anymore.");
        return;
    }
    if let Err(e) = open::that(p) {
        engine.toast(ToastKind::Error, format!("Couldn't open the file: {e}"));
    }
}

pub fn kind_icon(kind: TaskKind) -> Icon {
    match kind {
        TaskKind::File => Icon::File,
        TaskKind::Video => Icon::Film,
        TaskKind::Audio => Icon::Music,
        TaskKind::Torrent => Icon::Magnet,
    }
}
