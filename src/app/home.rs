//! Home and Downloads: the two screens people use most.

use std::path::PathBuf;
use std::time::Instant;

use egui::{
    vec2, Align, CornerRadius, FontFamily, FontId, Frame, Label, Layout, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui,
};

use super::widgets::*;
use super::*;

impl MaglevApp {
    // -----------------------------------------------------------------------------------
    // Home
    // -----------------------------------------------------------------------------------

    pub fn home_page(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();
        let download_dir = self.engine.download_dir();
        let seen_welcome = self.engine.state.lock().settings.seen_welcome;

        ScrollArea::vertical().id_salt("home_scroll").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 28 })
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(1080.0));
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);

                    // Header
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.label(RichText::new("Download anything").font(Fonts::sized(&f.display, 28.0)).color(c.text));
                            ui.label(
                                RichText::new("Videos, music, web files, magnets and torrents from one place.")
                                    .font(f.body.clone())
                                    .color(c.muted),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, &theme, "Open downloads folder", BtnKind::Secondary).clicked() {
                                open_download_dir(&self.engine);
                            }
                        });
                    });
                    ui.add_space(14.0);

                    if !seen_welcome {
                        self.welcome_card(ui, &theme);
                        ui.add_space(12.0);
                    }

                    // Hero: paste a link
                    let mut submit = false;
                    Frame::new()
                        .fill(c.surface)
                        .stroke(Stroke::new(1.0, c.border))
                        .corner_radius(CornerRadius::same(20))
                        .inner_margin(Margin::same(22))
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width()).max(100.0));
                            section_label(ui, &theme, "Paste a link");
                            ui.add_space(2.0);
                            ui.label(RichText::new("What do you want to save?").font(Fonts::sized(&f.heading, 20.0)).color(c.text));
                            ui.add_space(8.0);

                            let pending = self.link_pending.is_some();
                            ui.add_enabled_ui(!pending, |ui| {
                                let btn_w = 142.0;
                                let input_w = (ui.available_width() - btn_w - 10.0).max(160.0);
                                let font = FontId::new(15.0, FontFamily::Proportional);
                                let frame = Frame::new()
                                    .fill(c.raised)
                                    .stroke(Stroke::new(1.0, c.border))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(14, 10));
                                let resp = ui.add(
                                    TextEdit::singleline(&mut self.link_input)
                                        .id_salt("home_link")
                                        .hint_text(
                                            RichText::new("https://…   magnet:?xt=…   or drop a .torrent file")
                                                .font(font.clone())
                                                .color(c.faint),
                                        )
                                        .font(font)
                                        .text_color(c.text)
                                        .frame(frame)
                                        .desired_width(input_w),
                                );
                                if self.focus_link {
                                    resp.request_focus();
                                    self.focus_link = false;
                                }
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    submit = true;
                                }
                                if button_lg(ui, &theme, Some(Icon::Download), "Download", BtnKind::Primary).clicked() {
                                    submit = true;
                                }
                            });

                            ui.add_space(8.0);
                            if pending {
                                loading_row(ui, &theme, "Reading the link…", c.accent_text);
                            } else {
                                ui.horizontal(|ui| {
                                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    icon(ui.painter(), Icon::Info, ir, c.faint, 2.0);
                                    ui.label(
                                        RichText::new(
                                            "Videos ask which quality to save first. Files and magnets start right away. Ctrl+V pastes.",
                                        )
                                        .font(f.body_small.clone())
                                        .color(c.faint),
                                    );
                                });
                            }

                            ui.add_space(14.0);
                            hline(ui, &theme);
                            ui.add_space(12.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                ui.label(RichText::new("Works with").font(f.mono_small.clone()).color(c.faint));
                                ui.add_space(2.0);
                                for name in ["YouTube", "Instagram", "X", "TikTok", "Vimeo", "SoundCloud", "Other video sites"] {
                                    tag(ui, &theme, name, c.muted);
                                }
                                tag(ui, &theme, "Direct files", c.download);
                                tag(ui, &theme, "Magnet & .torrent", c.accent_text);
                            });
                        });
                    ui.add_space(18.0);

                    if submit && self.link_pending.is_none() {
                        let text = self.link_input.trim().to_string();
                        if text.is_empty() {
                            self.focus_link = true;
                            self.engine.toast(ToastKind::Info, "Paste a link first.");
                        } else {
                            let before_len = self.engine.state.lock().downloads.len();
                            self.engine.add_link(text.clone(), None);
                            self.link_pending = Some(LinkPending { before_len, text, at: Instant::now() });
                        }
                    }

                    // Active transfers
                    let items = self.engine.state.lock().downloads.clone();
                    let active: Vec<DownloadItem> = items.iter().filter(|d| d.is_active()).cloned().collect();
                    let mut recent: Vec<DownloadItem> = items.iter().filter(|d| d.status == TaskStatus::Done).cloned().collect();
                    recent.sort_by(|a, b| b.completed_at.unwrap_or(0).cmp(&a.completed_at.unwrap_or(0)));

                    ui.horizontal(|ui| {
                        section_label(ui, &theme, "Downloading now");
                        if !active.is_empty() {
                            ui.label(RichText::new(format!("· {}", active.len())).font(f.mono_small.clone()).color(c.faint));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button_small(ui, &theme, None, "View all", BtnKind::Ghost).clicked() {
                                self.page = Page::Downloads;
                            }
                        });
                    });
                    ui.add_space(2.0);
                    if active.is_empty() {
                        let mut go_browser = false;
                        card_full(ui, &theme, |ui| {
                            go_browser = empty_state(
                                ui,
                                &theme,
                                Icon::Download,
                                "Nothing downloading right now",
                                "Paste a link above, or open the Browser to play a page video and save it.",
                                Some(("Open Browser", BtnKind::OutlineAccent)),
                            );
                        });
                        if go_browser {
                            self.page = Page::Browser;
                        }
                    } else {
                        for d in active.iter().take(4) {
                            self.download_card(ui, &theme, d);
                            ui.add_space(8.0);
                        }
                        if active.len() > 4 {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("and {} more on the Downloads screen", active.len() - 4))
                                        .font(f.body_small.clone())
                                        .color(c.muted),
                                );
                                if button_small(ui, &theme, None, "Show all", BtnKind::Ghost).clicked() {
                                    self.page = Page::Downloads;
                                }
                            });
                        }
                    }

                    // Recently finished
                    if !recent.is_empty() {
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            section_label(ui, &theme, "Recently finished");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button_small(ui, &theme, None, "Open folder", BtnKind::Ghost).clicked() {
                                    open_download_dir(&self.engine);
                                }
                            });
                        });
                        ui.add_space(2.0);
                        for d in recent.iter().take(3) {
                            let mut open: Option<String> = None;
                            let mut reveal: Option<String> = None;
                            Frame::new()
                                .fill(c.surface)
                                .stroke(Stroke::new(1.0, c.border))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(14, 10))
                                .show(ui, |ui| {
                                    ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                        icon(ui.painter(), Icon::Check, ir, c.accent_text, 2.0);
                                        ui.add(Label::new(RichText::new(&d.title).font(f.body.clone()).color(c.text)).truncate());
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if icon_button(ui, &theme, Icon::Folder, "Show in folder", false).clicked() {
                                                reveal = d.output_path.clone();
                                            }
                                            if icon_button(ui, &theme, Icon::External, "Open file", false).clicked() {
                                                open = d.output_path.clone();
                                            }
                                            ui.label(
                                                RichText::new(format!("{} · {}", d.display_size(), format_date_ago(d.completed_at.unwrap_or(d.created_at))))
                                                    .font(f.mono_small.clone())
                                                    .color(c.muted),
                                            );
                                        });
                                    });
                                });
                            if let Some(p) = open {
                                open_saved_file(&self.engine, &p);
                            }
                            if let Some(p) = reveal {
                                open_path_in_explorer(std::path::Path::new(&p));
                            }
                            ui.add_space(6.0);
                        }
                    }

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        icon(ui.painter(), Icon::Folder, ir, c.faint, 2.0);
                        ui.label(RichText::new("Saving to").font(f.mono_small.clone()).color(c.faint));
                        ui.add(Label::new(RichText::new(&download_dir).font(f.mono_small.clone()).color(c.muted)).truncate());
                        if button_small(ui, &theme, None, "Change", BtnKind::Ghost).clicked() {
                            self.page = Page::Settings;
                        }
                    });
                });
        });
    }

    fn welcome_card(&mut self, ui: &mut Ui, theme: &Theme) {
        let c = &theme.c;
        let f = &theme.f;
        let mut dismissed = false;
        Frame::new()
            .fill(tint(c.accent, 0.06))
            .stroke(Stroke::new(1.0, tint(c.accent, 0.45)))
            .corner_radius(CornerRadius::same(20))
            .inner_margin(Margin::same(20))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new("Welcome to Maglev").font(Fonts::sized(&f.heading, 19.0)).color(c.text));
                        ui.add(
                            Label::new(
                                RichText::new(
                                    "One window for the links you paste, the videos you find in the Browser, and torrents. Here is the short version:",
                                )
                                .font(f.body.clone())
                                .color(c.muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(6.0);
                        for (n, text) in [
                            ("1", "Paste a video, file or magnet link above. Videos ask which quality to save."),
                            ("2", "Open the Browser to visit a site. Ads and trackers are blocked, and Save this video grabs what is playing."),
                            ("3", "Search torrents across six public sources, or open Feeds to auto-download new episodes of a series."),
                        ] {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(6), tint(c.accent, 0.16));
                                let g = ui.painter().layout_no_wrap(n.to_string(), f.mono_bold.clone(), c.accent_text);
                                ui.painter().galley(
                                    r.center() - g.size() / 2.0,
                                    g,
                                    c.accent_text,
                                );
                                ui.add(Label::new(RichText::new(text).font(f.body_small.clone()).color(c.text)).wrap());
                            });
                        }
                    });
                    ui.with_layout(Layout::top_down(Align::Max), |ui| {
                        if button_small(ui, theme, Some(Icon::Check), "Got it", BtnKind::Secondary).clicked() {
                            dismissed = true;
                        }
                    });
                });
            });
        if dismissed {
            self.edit_settings(|s| s.seen_welcome = true);
        }
    }

    // -----------------------------------------------------------------------------------
    // Downloads
    // -----------------------------------------------------------------------------------

    pub fn downloads_page(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        let f = theme.f.clone();
        let items = self.engine.state.lock().downloads.clone();
        let active_count = items.iter().filter(|d| d.is_active()).count();
        let paused_count = items.iter().filter(|d| d.status == TaskStatus::Paused).count();
        let done_count = items.iter().filter(|d| d.status == TaskStatus::Done).count();
        let failed_count = items.iter().filter(|d| d.status == TaskStatus::Failed).count();

        Frame::new()
            .inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 0 })
            .show(ui, |ui| {
                let subtitle = if items.is_empty() {
                    "Videos, files and torrents you add show up here.".to_string()
                } else {
                    let mut parts = vec![format!("{active_count} active")];
                    if paused_count > 0 {
                        parts.push(format!("{paused_count} paused"));
                    }
                    if done_count > 0 {
                        parts.push(format!("{done_count} done"));
                    }
                    if failed_count > 0 {
                        parts.push(format!("{failed_count} failed"));
                    }
                    parts.join(" · ")
                };
                page_header(ui, &theme, "Downloads", &subtitle, |ui| {
                    if paused_count + failed_count > 0 && button(ui, &theme, "Resume all", BtnKind::Secondary).clicked() {
                        self.engine.resume_all();
                    }
                    if active_count > 0 && button(ui, &theme, "Pause all", BtnKind::Secondary).clicked() {
                        self.engine.pause_all();
                    }
                    if done_count > 0 && button(ui, &theme, "Clear finished", BtnKind::Ghost).clicked() {
                        self.engine.clear_finished();
                    }
                });
                ui.add_space(14.0);

                // Filters + search
                ui.horizontal(|ui| {
                    let not_done = items.len() - done_count;
                    if chip(ui, &theme, "All", self.dl_filter == DlFilter::All, Some(items.len())).clicked() {
                        self.dl_filter = DlFilter::All;
                    }
                    if chip(ui, &theme, "In progress", self.dl_filter == DlFilter::InProgress, Some(not_done)).clicked() {
                        self.dl_filter = DlFilter::InProgress;
                    }
                    if chip(ui, &theme, "Finished", self.dl_filter == DlFilter::Finished, Some(done_count)).clicked() {
                        self.dl_filter = DlFilter::Finished;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let w = 230.0;
                        text_input(ui, &theme, "dl_search", &mut self.dl_search, "Search downloads", f.body_small.clone(), w);
                    });
                });
                ui.add_space(10.0);
            });

        let query = self.dl_search.trim().to_ascii_lowercase();
        let filtered: Vec<DownloadItem> = items
            .iter()
            .filter(|d| match self.dl_filter {
                DlFilter::All => true,
                DlFilter::InProgress => d.status != TaskStatus::Done,
                DlFilter::Finished => d.status == TaskStatus::Done,
            })
            .filter(|d| {
                if query.is_empty() {
                    return true;
                }
                d.title.to_ascii_lowercase().contains(&query)
                    || d.filename.to_ascii_lowercase().contains(&query)
                    || d.source_host.to_ascii_lowercase().contains(&query)
            })
            .cloned()
            .collect();

        ScrollArea::vertical().id_salt("downloads_scroll").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin { left: 28, right: 28, top: 4, bottom: 28 })
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(1080.0));
                    if filtered.is_empty() {
                        let (icon, title, text, action) = if items.is_empty() {
                            (
                                Icon::Download,
                                "No downloads yet",
                                "Paste a link on Home, or find a video in the Browser, and it will show up here.",
                                Some(("Go to Home", BtnKind::OutlineAccent)),
                            )
                        } else if !query.is_empty() {
                            (Icon::Search, "No downloads match your search", "Try a different file name or site.", None)
                        } else {
                            (Icon::Check, "Nothing in this view", "Switch the filter above to see your other downloads.", None)
                        };
                        let mut go_home = false;
                        card_full(ui, &theme, |ui| {
                            go_home = empty_state(ui, &theme, icon, title, text, action);
                        });
                        if go_home {
                            self.page = Page::Home;
                        }
                    } else {
                        for d in &filtered {
                            self.download_card(ui, &theme, d);
                            ui.add_space(8.0);
                        }
                    }
                });
        });
    }

    /// One transfer card: name, bar and a single status line, with its actions on the right.
    pub fn download_card(&mut self, ui: &mut Ui, theme: &Theme, d: &DownloadItem) {
        let c = &theme.c;
        let f = &theme.f;
        let full_w = ui.available_width();
        let action_w = 150.0;
        let action_col = matches!(d.status, TaskStatus::Done | TaskStatus::Downloading) as u8 as f32 * 0.0 + action_w;

        Frame::new()
            .fill(c.surface)
            .stroke(Stroke::new(1.0, c.border))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width((full_w - 30.0).max(0.0));
                ui.horizontal(|ui| {
                    // Kind tile
                    let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                    ui.painter().rect_filled(tile, CornerRadius::same(11), c.raised);
                    let (glyph, color) = match d.status {
                        TaskStatus::Done => (Icon::Check, c.accent_text),
                        TaskStatus::Failed => (Icon::Alert, c.danger),
                        TaskStatus::Downloading => (kind_icon(d.kind), c.download),
                        TaskStatus::Resolving => (Icon::Search, c.muted),
                        TaskStatus::Queued => (Icon::Clock, c.muted),
                        TaskStatus::Paused => (Icon::Pause, c.paused),
                    };
                    icon(ui.painter(), glyph, egui::Rect::from_center_size(tile.center(), vec2(21.0, 21.0)), color, 1.9);

                    // Middle column
                    let mid_w = (ui.available_width() - action_col - 10.0).max(120.0);
                    ui.allocate_ui_with_layout(vec2(mid_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_max_width(mid_w);
                        ui.spacing_mut().item_spacing.y = 6.0;

                        let title = if d.title.trim().is_empty() { d.display_filename() } else { d.title.clone() };
                        ui.add(Label::new(RichText::new(&title).font(f.body_strong.clone()).color(c.text)).truncate());

                        let mut meta: Vec<String> = vec![d.kind.label().to_string()];
                        if matches!(d.kind, TaskKind::Video | TaskKind::Audio) {
                            if let Some(q) = d.quality.as_ref().filter(|q| !q.trim().is_empty()) {
                                meta.push(q.clone());
                            }
                        }
                        if !d.source_host.trim().is_empty() {
                            meta.push(d.source_host.clone());
                        }
                        ui.label(RichText::new(meta.join(" · ")).font(f.mono_small.clone()).color(c.muted));

                        match d.status {
                            TaskStatus::Downloading => {
                                let known = d.total > 0 || d.progress.is_some();
                                let frac = if d.total > 0 { (d.downloaded as f32 / d.total as f32).clamp(0.0, 1.0) } else { d.fraction() };
                                progress_bar(ui, theme, if known { Some(frac) } else { None }, c.download, 6.0);
                                let pct = format!("{}%", (frac * 100.0).floor() as i32);
                                let phrase = if d.kind == TaskKind::Torrent {
                                    match d.peers {
                                        0 => "Looking for peers".to_string(),
                                        n => format!("{} · {n} peers", d.status.label()),
                                    }
                                } else if let Some(stage) = d.stage.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                                    let label = d.status.label();
                                    // Don't print "Downloading · Downloading" when the stage just repeats the status.
                                    if stage.eq_ignore_ascii_case(label) {
                                        label.to_string()
                                    } else {
                                        format!("{label} · {stage}")
                                    }
                                } else {
                                    d.status.label().to_string()
                                };
                                ui.horizontal(|ui| {
                                    ui.add(
                                        Label::new(
                                            RichText::new(format!("{phrase} · {pct}")).font(f.mono_small.clone()).color(c.download),
                                        )
                                        .truncate(),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let mut right = String::new();
                                        if d.total > 0 {
                                            right = format!("{} / {}", format_size(d.downloaded), format_size(d.total));
                                        } else if d.downloaded > 0 {
                                            right = format_size(d.downloaded);
                                        }
                                        if d.speed_bps > 0 {
                                            if !right.is_empty() {
                                                right.push_str(" · ");
                                            }
                                            right.push_str(&format_speed(d.speed_bps));
                                        }
                                        if let Some(eta) = d.eta_secs {
                                            if d.speed_bps > 0 {
                                                right.push_str(&format!(" · {} left", format_eta(Some(eta))));
                                            }
                                        }
                                        if d.connections > 0 && d.kind != TaskKind::Torrent {
                                            let _ = d.connections;
                                        }
                                        if right.is_empty() {
                                            right.push('—');
                                        }
                                        ui.label(RichText::new(right).font(f.mono_small.clone()).color(c.muted));
                                    });
                                });
                            }
                            TaskStatus::Queued | TaskStatus::Resolving => {
                                progress_bar(ui, theme, None, c.muted, 6.0);
                                ui.horizontal(|ui| {
                                    let phrase = if d.status == TaskStatus::Resolving { "Reading the page" } else { "Queued · waiting for a free slot" };
                                    ui.add(Label::new(RichText::new(phrase).font(f.mono_small.clone()).color(c.muted)).truncate());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let right = if d.total > 0 { format_size(d.total) } else { "—".to_string() };
                                        ui.label(RichText::new(right).font(f.mono_small.clone()).color(c.muted));
                                    });
                                });
                            }
                            TaskStatus::Paused => {
                                let known = d.total > 0;
                                let frac = if known { (d.downloaded as f32 / d.total as f32).clamp(0.0, 1.0) } else { d.fraction() };
                                progress_bar(ui, theme, if known { Some(frac) } else { None }, c.paused, 6.0);
                                let pct = format!("{}%", (frac * 100.0).floor() as i32);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("Paused · {pct}")).font(f.mono_small.clone()).color(c.paused));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let right = if d.total > 0 {
                                            format!("{} / {}", format_size(d.downloaded), format_size(d.total))
                                        } else if d.downloaded > 0 {
                                            format_size(d.downloaded)
                                        } else {
                                            "—".to_string()
                                        };
                                        ui.label(RichText::new(right).font(f.mono_small.clone()).color(c.muted));
                                    });
                                });
                            }
                            TaskStatus::Done => {
                                progress_bar(ui, theme, Some(1.0), c.accent, 6.0);
                                ui.horizontal(|ui| {
                                    let mut left = format!("Done · {}", d.display_size());
                                    if d.subtitle_path.is_some() {
                                        left.push_str(" · Subtitle saved");
                                    }
                                    let stamp = d.completed_at.unwrap_or(d.created_at);
                                    ui.add(Label::new(RichText::new(left).font(f.mono_small.clone()).color(c.accent_text)).truncate());
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!("Finished {}", format_date_ago(stamp)))
                                                .font(f.mono_small.clone())
                                                .color(c.muted),
                                        );
                                    });
                                });
                            }
                            TaskStatus::Failed => {
                                progress_bar(ui, theme, Some(d.fraction()), c.danger, 6.0);
                                let err = d.error.clone().unwrap_or_else(|| "Something went wrong.".to_string());
                                ui.horizontal(|ui| {
                                    ui.add(
                                        Label::new(RichText::new(format!("Failed · {err}")).font(f.body_small.clone()).color(c.danger)).truncate(),
                                    );
                                    if d.downloaded > 0 {
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(format!("{} downloaded", format_size(d.downloaded)))
                                                    .font(f.mono_small.clone())
                                                    .color(c.muted),
                                            );
                                        });
                                    }
                                });
                            }
                        }
                    });

                    // Actions column (right to left: remove sits at the far edge).
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        match d.status {
                            TaskStatus::Done => {
                                if icon_button(ui, theme, Icon::X, "Remove from list (keeps the file)", false).clicked() {
                                    self.engine.remove(&d.id, false);
                                }
                                if matches!(d.kind, TaskKind::Video | TaskKind::Audio) {
                                    if icon_button(ui, theme, Icon::Captions, "Find subtitles", d.subtitle_path.is_some()).clicked() {
                                        self.open_subtitles_for(d);
                                    }
                                }
                                if icon_button(ui, theme, Icon::Folder, "Show in folder", false).clicked() {
                                    if let Some(p) = &d.output_path {
                                        open_path_in_explorer(std::path::Path::new(p));
                                    } else {
                                        open_download_dir(&self.engine);
                                    }
                                }
                                if button_small(ui, theme, Some(Icon::External), "Open", BtnKind::Secondary).clicked() {
                                    match &d.output_path {
                                        Some(p) => open_saved_file(&self.engine, p),
                                        None => open_download_dir(&self.engine),
                                    }
                                }
                            }
                            TaskStatus::Downloading | TaskStatus::Queued | TaskStatus::Resolving => {
                                if icon_button(ui, theme, Icon::X, "Stop and remove", false).clicked() {
                                    self.confirm_delete = Some(ConfirmDelete {
                                        id: d.id.clone(),
                                        title: d.title.clone(),
                                        filename: d.display_filename(),
                                    });
                                    self.confirm_delete_file = false;
                                }
                                if icon_button(ui, theme, Icon::Pause, "Pause", false).clicked() {
                                    self.engine.pause(&d.id);
                                }
                            }
                            TaskStatus::Paused | TaskStatus::Failed => {
                                if icon_button(ui, theme, Icon::X, "Remove from list", false).clicked() {
                                    self.confirm_delete = Some(ConfirmDelete {
                                        id: d.id.clone(),
                                        title: d.title.clone(),
                                        filename: d.display_filename(),
                                    });
                                    self.confirm_delete_file = false;
                                }
                                if icon_button(ui, theme, Icon::Play, if d.status == TaskStatus::Failed { "Try again" } else { "Resume" }, true).clicked() {
                                    self.engine.resume(&d.id);
                                }
                            }
                        }
                    });
                });
            });
    }

    pub fn open_subtitles_for(&mut self, d: &DownloadItem) {
        let filename = d.display_filename();
        let path = d.output_path.clone().map(PathBuf::from);
        self.page = Page::Subtitles;
        self.engine.subtitle_search(filename, path);
    }
}
