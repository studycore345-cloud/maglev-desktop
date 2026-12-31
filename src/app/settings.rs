//! Subtitles and Settings screens.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use egui::{vec2, Align, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui};

use super::widgets::*;
use super::*;
use crate::models::{AccentChoice, DownloadItem, FontStyle, SubtitleResult, TaskKind, TaskStatus, ThemeChoice};

fn setting_row(ui: &mut Ui, theme: &Theme, title: &str, subtitle: &str, control_w: f32, add_control: impl FnOnce(&mut Ui)) {
    let full = ui.available_width();
    ui.horizontal(|ui| {
        let left_w = (full - control_w - 14.0).max(140.0);
        ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_max_width(left_w);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(Label::new(RichText::new(title).font(theme.f.body.clone()).color(theme.c.text)).wrap());
            if !subtitle.is_empty() {
                ui.add(Label::new(RichText::new(subtitle).font(theme.f.body_small.clone()).color(theme.c.muted)).wrap());
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            add_control(ui);
        });
    });
}

fn styled_input(ui: &mut Ui, theme: &Theme, id: &str, value: &mut String, hint: &str, mono: bool, password: bool, width: f32) -> Response {
    let c = &theme.c;
    let font = if mono { theme.f.mono.clone() } else { theme.f.body_small.clone() };
    let mut edit = TextEdit::singleline(value)
        .id_salt(id)
        .hint_text(RichText::new(hint).font(font.clone()).color(c.faint))
        .font(font)
        .text_color(c.text)
        .frame(input_frame(theme))
        .desired_width(width);
    if password {
        edit = edit.password(true);
    }
    ui.add(edit)
}

impl MaglevApp {
    // -----------------------------------------------------------------------------------
    // Subtitles
    // -----------------------------------------------------------------------------------

    pub fn subtitles_page(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();
        let items = self.engine.state.lock().downloads.clone();
        let api_key_missing = self.engine.state.lock().settings.opensubtitles_api_key.trim().is_empty();
        let videos: Vec<DownloadItem> = items
            .iter()
            .filter(|d| d.status == TaskStatus::Done && matches!(d.kind, TaskKind::Video | TaskKind::Audio | TaskKind::File))
            .filter(|d| {
                let name = d.display_filename().to_ascii_lowercase();
                matches!(d.kind, TaskKind::Video | TaskKind::Audio)
                    || [".mp4", ".mkv", ".webm", ".avi", ".mov", ".m4v", ".ts", ".flv", ".wmv", ".mp3", ".m4a", ".opus", ".flac", ".ogg", ".wav"]
                        .iter()
                        .any(|ext| name.ends_with(ext))
            })
            .cloned()
            .collect();

        let (filename, loading, media_line, outcomes, error, saved, saved_release, download_id, video_path) = {
            let s = self.engine.subtitles.lock();
            let media_line = s.media.as_ref().map(|m| {
                let mut t = m.title.clone();
                if let Some(y) = m.year {
                    t.push_str(&format!(" ({y})"));
                }
                if m.is_episode {
                    match (m.season, m.episode) {
                        (Some(se), Some(ep)) => t.push_str(&format!(" · S{se:02}E{ep:02}")),
                        (None, Some(ep)) => t.push_str(&format!(" · Episode {ep:02}")),
                        _ => {}
                    }
                }
                t
            });
            (s.filename.clone(), s.loading, media_line, s.outcomes.clone(), s.error.clone(), s.saved.clone(), s.saved_release.clone(), s.download_id.clone(), s.video_path.clone())
        };
        let _ = video_path;

        ScrollArea::vertical().id_salt("subs_scroll").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 28 })
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(1080.0));
                    page_header(
                        ui,
                        &theme,
                        "Subtitles",
                        "Find a matching subtitle for a saved video. Maglev saves it next to the video with the same name so players pick it up.",
                        |ui| {
                            if let Some(p) = &saved {
                                if button_icon(ui, &theme, Icon::Folder, "Show subtitle", BtnKind::Secondary).clicked() {
                                    open_path_in_explorer(p);
                                }
                            }
                        },
                    );
                    ui.add_space(14.0);

                    // Step 1: pick a saved video
                    let mut job: Option<(String, PathBuf)> = None;
                    ui.horizontal(|ui| {
                        section_label(ui, &theme, "Pick a saved video");
                        ui.label(RichText::new("· the file name is how subtitles get matched").font(f.mono_small.clone()).color(c.faint));
                    });
                    ui.add_space(2.0);
                    card_full(ui, &theme, |ui| {
                        if videos.is_empty() {
                            ui.horizontal(|ui| {
                                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                icon(ui.painter(), Icon::Captions, ir, c.faint, 2.0);
                                ui.add(
                                    Label::new(
                                        RichText::new("No saved videos yet. Finish a video download and it will show up here for subtitle matching.")
                                            .font(f.body_small.clone())
                                            .color(c.muted),
                                    )
                                    .wrap(),
                                );
                            });
                        } else {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for v in videos.iter().take(12) {
                                let active = !filename.is_empty() && (v.display_filename() == filename || v.title == filename);
                                Frame::new()
                                    .fill(if active { tint(c.accent, 0.08) } else { c.raised })
                                    .stroke(Stroke::new(1.0, if active { tint(c.accent, 0.7) } else { c.raised }))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                        ui.horizontal(|ui| {
                                            let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                            icon(ui.painter(), if v.kind == TaskKind::Audio { Icon::Music } else { Icon::Film }, ir, if active { c.accent_text } else { c.muted }, 1.9);
                                            let right_w = 190.0;
                                            let mid_w = (ui.available_width() - right_w).max(120.0);
                                            ui.allocate_ui_with_layout(vec2(mid_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                                ui.set_max_width(mid_w);
                                                ui.add(Label::new(RichText::new(&v.title).font(f.body.clone()).color(c.text)).truncate());
                                                let mut sub = v.display_filename();
                                                if let Some(q) = &v.quality {
                                                    sub.push_str(&format!(" · {q}"));
                                                }
                                                if v.subtitle_path.is_some() {
                                                    sub.push_str(" · subtitle saved");
                                                }
                                                ui.add(Label::new(RichText::new(sub).font(f.mono_small.clone()).color(c.muted)).truncate());
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if let Some(path) = &v.output_path {
                                                    if button_small(ui, &theme, Some(Icon::Search), "Find subtitles", BtnKind::OutlineAccent).clicked() {
                                                        job = Some((v.display_filename(), PathBuf::from(path)));
                                                    }
                                                } else {
                                                    ui.label(RichText::new("File path unknown").font(f.mono_small.clone()).color(c.faint));
                                                }
                                            });
                                        });
                                    });
                            }
                            if videos.len() > 12 {
                                ui.label(
                                    RichText::new(format!("Showing the 12 most recent of {} saved videos.", videos.len()))
                                        .font(f.mono_small.clone())
                                        .color(c.faint),
                                );
                            }
                        }
                    });
                    if let Some((fname, path)) = job {
                        self.engine.subtitle_search(fname, Some(path));
                        ui.ctx().request_repaint();
                    }

                    ui.add_space(16.0);

                    // Saved banner
                    if let (Some(path), Some(_)) = (&saved, Some(())) {
                        if !saved_release.is_empty() || path.exists() {
                            let body = format!("{} · {}", if saved_release.is_empty() { "Saved next to your video".to_string() } else { saved_release.clone() }, path.display());
                            if banner(ui, &theme, Tone::Success, "Subtitle saved", &body, Some("Show in folder")) {
                                open_path_in_explorer(path);
                            }
                            ui.add_space(10.0);
                        }
                    }

                    // Step 2: results
                    if filename.is_empty() {
                        card_full(ui, &theme, |ui| {
                            empty_state(
                                ui,
                                &theme,
                                Icon::Captions,
                                "No subtitle search yet",
                                "Pick a saved video above. Maglev reads its name, asks Gestdown, Subtitle Cat and OpenSubtitles, and lists the closest matches first.",
                                None,
                            );
                        });
                        return;
                    }

                    ui.horizontal(|ui| {
                        section_label(ui, &theme, "Matches");
                        if download_id.is_some() {
                            ui.add_space(6.0);
                            loading_row(ui, &theme, "Saving the subtitle…", c.accent_text);
                        }
                    });
                    ui.add_space(2.0);

                    // What we are matching
                    Frame::new()
                        .fill(c.surface)
                        .stroke(Stroke::new(1.0, c.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                            ui.horizontal(|ui| {
                                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                icon(ui.painter(), Icon::Captions, ir, c.muted, 2.0);
                                ui.add(Label::new(RichText::new(&filename).font(f.mono.clone()).color(c.text)).truncate());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some(m) = &media_line {
                                        ui.add(Label::new(RichText::new(m).font(f.body_small.clone()).color(c.muted)).truncate());
                                    }
                                });
                            });
                        });
                    ui.add_space(10.0);

                    if loading {
                        ui.add_space(4.0);
                        loading_row(ui, &theme, "Reading the file name and asking the subtitle sources…", c.accent_text);
                        ui.add_space(8.0);
                    }
                    if let Some(err) = &error {
                        banner(ui, &theme, Tone::Danger, "The subtitle search failed", err, None);
                    }

                    if !loading && outcomes.is_empty() {
                        card_full(ui, &theme, |ui| {
                            empty_state(
                                ui,
                                &theme,
                                Icon::Search,
                                "No subtitles found",
                                "None of the sources returned a match for this file name. A name with the release year or release group matches better.",
                                None,
                            );
                        });
                    } else if !outcomes.is_empty() {
                        if api_key_missing && !outcomes.iter().any(|o| o.provider == "opensubtitles") {
                            ui.horizontal(|ui| {
                                let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                icon(ui.painter(), Icon::Info, ir, c.faint, 2.0);
                                ui.add(
                                    Label::new(
                                        RichText::new("OpenSubtitles is skipped until you add a free API key in Settings.")
                                            .font(f.body_small.clone())
                                            .color(c.faint),
                                    )
                                    .truncate(),
                                );
                            });
                            ui.add_space(8.0);
                        }
                        let mut save_job: Option<SubtitleResult> = None;
                        let mut total = 0usize;
                        for outcome in &outcomes {
                            total += outcome.results.len();
                            ui.horizontal(|ui| {
                                section_label(ui, &theme, &outcome.provider_name);
                                if let Some(err) = &outcome.error {
                                    tag(ui, &theme, "unavailable", c.warning);
                                    ui.add(Label::new(RichText::new(err).font(f.mono_small.clone()).color(c.faint)).truncate());
                                } else {
                                    ui.label(RichText::new(format!("· {}", outcome.results.len())).font(f.mono_small.clone()).color(c.faint));
                                }
                            });
                            ui.add_space(2.0);
                            let mut results = outcome.results.clone();
                            results.sort_by(|a, b| b.score.cmp(&a.score));
                            for r in results.iter().take(12) {
                                let key = format!("{}:{}", r.provider, r.id);
                                let busy = download_id.as_deref() == Some(key.as_str());
                                let just_saved = saved.is_some() && !saved_release.is_empty() && r.release_name == saved_release;
                                Frame::new()
                                    .fill(c.surface)
                                    .stroke(Stroke::new(1.0, c.border))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::symmetric(12, 9))
                                    .show(ui, |ui| {
                                        ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                        ui.horizontal(|ui| {
                                            let (lang, _) = ui.allocate_exact_size(vec2(64.0, 20.0), Sense::hover());
                                            ui.painter().rect_filled(lang, CornerRadius::same(6), tint(c.accent, 0.12));
                                            let lg = ui.painter().layout_no_wrap(
                                                crate::subtitles::language_label(&r.language).to_string(),
                                                f.mono_small.clone(),
                                                c.accent_text,
                                            );
                                            let lpos = egui::pos2(lang.center().x - lg.size().x / 2.0, lang.center().y - lg.size().y / 2.0);
                                            ui.painter().galley(lpos, lg, c.accent_text);
                                            let right_w = 118.0;
                                            let mid_w = (ui.available_width() - right_w).max(120.0);
                                            ui.allocate_ui_with_layout(vec2(mid_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                                ui.set_max_width(mid_w);
                                                ui.spacing_mut().item_spacing.y = 2.0;
                                                ui.add(Label::new(RichText::new(&r.release_name).font(f.body.clone()).color(c.text)).truncate())
                                                    .on_hover_text(&r.release_name);
                                                let mut bits = vec![r.format.to_uppercase()];
                                                if let Some(d) = r.downloads {
                                                    bits.push(format!("{d} downloads"));
                                                }
                                                bits.push(format!("match {}", r.score.max(0)));
                                                ui.add(Label::new(RichText::new(bits.join(" · ")).font(f.mono_small.clone()).color(c.muted)).truncate());
                                            });
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if just_saved {
                                                    ui.horizontal(|ui| {
                                                        let (ir, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                                                        icon(ui.painter(), Icon::Check, ir, c.success, 2.0);
                                                        ui.label(RichText::new("Saved").font(f.mono_small.clone()).color(c.success));
                                                    });
                                                } else if busy {
                                                    loading_dots(ui, &theme, c.accent_text);
                                                } else {
                                                    ui.add_enabled_ui(download_id.is_none(), |ui| {
                                                        if button_small(ui, &theme, Some(Icon::Download), "Save", BtnKind::Secondary).clicked() {
                                                            save_job = Some(r.clone());
                                                        }
                                                    });
                                                }
                                            });
                                        });
                                    });
                                ui.add_space(6.0);
                            }
                            if outcome.results.len() > 12 {
                                ui.label(
                                    RichText::new(format!("Showing the 12 closest of {} from {}.", outcome.results.len(), outcome.provider_name))
                                        .font(f.mono_small.clone())
                                        .color(c.faint),
                                );
                                ui.add_space(4.0);
                            }
                            ui.add_space(6.0);
                        }
                        if total == 0 && !loading {
                            card_full(ui, &theme, |ui| {
                                empty_state(
                                    ui,
                                    &theme,
                                    Icon::Search,
                                    "No subtitles found",
                                    "The sources answered, but nothing matched this file name. Try again when the file name includes the year or release group.",
                                    None,
                                );
                            });
                        }
                        if let Some(cand) = save_job {
                            self.engine.subtitle_download(cand);
                        }
                    }
                });
        });
    }

    // -----------------------------------------------------------------------------------
    // Settings
    // -----------------------------------------------------------------------------------

    pub fn settings_page(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();
        let settings = self.engine.state.lock().settings.clone();
        let dark = theme.dark;

        ScrollArea::vertical().id_salt("settings_scroll").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 28 })
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(920.0));
                    page_header(ui, &theme, "Settings", "Appearance, downloads, browser protection, feeds and subtitle sources.", |_ui| {});
                    ui.add_space(16.0);

                    // ---------------------------------------------------------------- Appearance
                    section_label(ui, &theme, "Appearance");
                    ui.add_space(4.0);
                    card_full(ui, &theme, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        let tidx = match settings.theme {
                            ThemeChoice::Dark => 0,
                            ThemeChoice::Light => 1,
                            ThemeChoice::System => 2,
                        };
                        setting_row(ui, &theme, "Theme", "Dark is the default OLED look. System follows Windows.", 290.0, |ui| {
                            if let Some(i) = segmented(ui, &theme, &["Dark", "Light", "System"], tidx) {
                                self.edit_settings(|s| s.theme = [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System][i]);
                                ui.ctx().request_repaint();
                            }
                        });
                        hline(ui, &theme);
                        let aidx = AccentChoice::ALL.iter().position(|a| *a == settings.accent).unwrap_or(0);
                        let mut accent_pick: Option<AccentChoice> = None;
                        setting_row(ui, &theme, "Accent", "Primary actions, active items and finished downloads.", 290.0, |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(RichText::new(settings.accent.label()).font(f.body_small.clone()).color(c.muted));
                            ui.add_space(6.0);
                            for (i, a) in AccentChoice::ALL.iter().enumerate() {
                                let col = crate::theme::Palette::for_mode(dark, *a).accent;
                                let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                                let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(a.label());
                                let p = ui.painter();
                                if i == aidx {
                                    p.circle_stroke(rect.center(), 14.0, Stroke::new(2.0, c.text));
                                } else if resp.hovered() {
                                    p.circle_stroke(rect.center(), 14.0, Stroke::new(1.5, c.border_strong));
                                }
                                p.circle_filled(rect.center(), 9.5, col);
                                if resp.clicked() {
                                    accent_pick = Some(*a);
                                }
                            }
                        });
                        if let Some(a) = accent_pick {
                            self.edit_settings(|s| s.accent = a);
                            ui.ctx().request_repaint();
                        }
                        hline(ui, &theme);
                        let fidx = FontStyle::ALL.iter().position(|s| *s == settings.font_style).unwrap_or(0);
                        let mut font_pick: Option<FontStyle> = None;
                        setting_row(
                            ui,
                            &theme,
                            "Type style",
                            "Clean pairs Inter headings with Inter telemetry. Retro uses Silkscreen and Space Mono. Mono uses Space Mono throughout.",
                            290.0,
                            |ui| {
                                if let Some(i) = segmented(ui, &theme, &["Clean", "Retro", "Mono"], fidx) {
                                    font_pick = Some(FontStyle::ALL[i]);
                                }
                            },
                        );
                        if let Some(fs) = font_pick {
                            self.edit_settings(|s| s.font_style = fs);
                            ui.ctx().request_repaint();
                        }
                        Frame::new()
                            .fill(c.raised)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(14, 11))
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 14.0;
                                    ui.label(RichText::new("Aa").font(Fonts::sized(&f.display, 30.0)).color(c.text));
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.label(RichText::new("Heading sample: download anything").font(Fonts::sized(&f.heading, 19.0)).color(c.text));
                                        ui.label(RichText::new("Telemetry sample  0123456789 · 42.5 MB/s · 1080p · 87%").font(f.mono.clone()).color(c.muted));
                                    });
                                });
                            });
                    });

                    // ---------------------------------------------------------------- Downloads
                    ui.add_space(16.0);
                    section_label(ui, &theme, "Downloads");
                    ui.add_space(4.0);
                    card_full(ui, &theme, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        let dir = self.engine.download_dir();
                        let full = ui.available_width();
                        let mut pick_dir = false;
                        let mut open_dir = false;
                        ui.horizontal(|ui| {
                            let left_w = (full - 190.0).max(140.0);
                            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                ui.set_max_width(left_w);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new("Save folder").font(f.body.clone()).color(c.text));
                                ui.add(Label::new(RichText::new(&dir).font(f.mono_small.clone()).color(c.muted)).truncate());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button_small(ui, &theme, None, "Open", BtnKind::Ghost).clicked() {
                                    open_dir = true;
                                }
                                if button_small(ui, &theme, Some(Icon::Folder), "Change", BtnKind::Secondary).clicked() {
                                    pick_dir = true;
                                }
                            });
                        });
                        if open_dir {
                            open_download_dir(&self.engine);
                        }
                        if pick_dir {
                            if let Some(p) = rfd::FileDialog::new().set_directory(&dir).pick_folder() {
                                let s = p.to_string_lossy().into_owned();
                                self.edit_settings(|st| st.download_dir = s);
                            }
                        }
                        ui.add(Label::new(RichText::new("Used for every new download. You can pick a different folder for a video in the quality dialog.").font(f.body_small.clone()).color(c.muted)).wrap());
                        hline(ui, &theme);

                        let mut par = settings.max_concurrent;
                        setting_row(ui, &theme, "Downloads at once", "How many files and torrents run together. The rest wait in the queue.", 240.0, |ui| {
                            ui.add(egui::Slider::new(&mut par, 1..=8));
                        });
                        if par != settings.max_concurrent {
                            self.edit_settings(|s| s.max_concurrent = par);
                        }
                        let mut conns = settings.connections_per_download;
                        setting_row(ui, &theme, "Connections per download", "Parallel pieces for web files. More is not always faster on slow servers.", 240.0, |ui| {
                            ui.add(egui::Slider::new(&mut conns, 1..=16));
                        });
                        if conns != settings.connections_per_download {
                            self.edit_settings(|s| s.connections_per_download = conns);
                        }
                        hline(ui, &theme);
                        let mut watch = settings.clipboard_watch;
                        setting_row(ui, &theme, "Paste copied links", "When you copy a link while Maglev is open, it fills the box on Home so you only press Download.", 60.0, |ui| {
                            if toggle(ui, &theme, &mut watch).changed() {
                                self.edit_settings(|s| s.clipboard_watch = watch);
                            }
                        });
                    });

                    // ---------------------------------------------------------------- Browser
                    ui.add_space(16.0);
                    section_label(ui, &theme, "Browser & ad blocking");
                    ui.add_space(4.0);
                    card_full(ui, &theme, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        let mut ab_on = settings.adblock_enabled;
                        setting_row(ui, &theme, "Block ads and trackers", "Blocks ad, tracker and malware requests inside the built-in browser and hides common ad slots.", 60.0, |ui| {
                            if toggle(ui, &theme, &mut ab_on).changed() {
                                self.edit_settings(|s| s.adblock_enabled = ab_on);
                            }
                        });
                        hline(ui, &theme);

                        let ab = self.engine.adblock.clone();
                        let building = ab.building.load(Ordering::Relaxed);
                        let ready = ab.ready.load(Ordering::Relaxed);
                        let lists = ab.lists_loaded.load(Ordering::Relaxed);
                        let rules = ab.rules_estimated.load(Ordering::Relaxed);
                        let ms = ab.last_build_ms.load(Ordering::Relaxed);
                        let blocked = ab.stats.blocked.load(Ordering::Relaxed);
                        let checked = ab.stats.checked.load(Ordering::Relaxed);
                        let last_error = ab.last_error.lock().clone();

                        if building && !ready {
                            loading_row(ui, &theme, "Building the filter engine from the bundled lists…", c.accent_text);
                        } else if ready {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(RichText::new(blocked.to_string()).font(Fonts::sized(&f.mono_bold, 18.0)).color(c.text));
                                    ui.label(RichText::new("requests blocked").font(f.mono_small.clone()).color(c.muted));
                                });
                                ui.add_space(14.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(RichText::new(checked.to_string()).font(Fonts::sized(&f.mono_bold, 18.0)).color(c.text));
                                    ui.label(RichText::new("requests checked").font(f.mono_small.clone()).color(c.muted));
                                });
                                ui.add_space(14.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(RichText::new(lists.to_string()).font(Fonts::sized(&f.mono_bold, 18.0)).color(c.text));
                                    ui.label(RichText::new("filter lists").font(f.mono_small.clone()).color(c.muted));
                                });
                                ui.add_space(14.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(RichText::new(format!("~{}", rules)).font(Fonts::sized(&f.mono_bold, 18.0)).color(c.text));
                                    ui.label(RichText::new(format!("rules · built in {ms} ms")).font(f.mono_small.clone()).color(c.muted));
                                });
                            });
                        } else if let Some(err) = &last_error {
                            banner(ui, &theme, Tone::Danger, "The filter engine couldn't be built", err, None);
                        } else {
                            ui.label(RichText::new("The filter engine is not built yet.").font(f.body_small.clone()).color(c.muted));
                        }

                        let mut refresh = false;
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(!building, |ui| {
                                if button_small(ui, &theme, Some(Icon::Refresh), "Update filter lists", BtnKind::Secondary).clicked() {
                                    refresh = true;
                                }
                            });
                            if building {
                                loading_row(ui, &theme, "Working…", c.accent_text);
                            }
                            ui.label(
                                RichText::new("Bundled uBlock Origin lists. Updating downloads the latest copies; the old engine stays up if that fails.")
                                    .font(f.body_small.clone())
                                    .color(c.faint),
                            );
                        });
                        if refresh {
                            let ab2 = self.engine.adblock.clone();
                            let http = self.engine.http.clone();
                            self.engine.rt.spawn(async move {
                                ab2.refresh(http).await;
                            });
                            self.engine.toast(ToastKind::Info, "Updating the ad-blocking lists in the background.");
                        }
                        hline(ui, &theme);

                        // Allowlist
                        ui.label(RichText::new("Sites without ad blocking").font(f.body.clone()).color(c.text));
                        ui.add(Label::new(RichText::new("One site per line, for example example.com or *.example.com. Blocking is paused on these sites only.").font(f.body_small.clone()).color(c.muted)).wrap());
                        let resp = text_area(ui, &theme, "ab_allow", &mut self.allow_text, "example.com", 4, ui.available_width());
                        if resp.changed() {
                            let sig = parse_allowlist(&self.allow_text);
                            if sig != self.allow_sig {
                                self.allow_sig = sig.clone();
                                self.edit_settings(|s| s.adblock_allowlist = sig);
                            }
                        }
                    });

                    // ---------------------------------------------------------------- Feeds
                    ui.add_space(16.0);
                    section_label(ui, &theme, "Feeds");
                    ui.add_space(4.0);
                    card_full(ui, &theme, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        let mut auto = settings.rss_auto_download;
                        setting_row(ui, &theme, "Auto-download new episodes", "When on, feeds with their own auto-download switch save new episodes that match their words.", 60.0, |ui| {
                            if toggle(ui, &theme, &mut auto).changed() {
                                self.edit_settings(|s| s.rss_auto_download = auto);
                            }
                        });
                        hline(ui, &theme);
                        let opts: [u32; 5] = [15, 30, 60, 180, 360];
                        let labels = ["15 min", "30 min", "1 hour", "3 hours", "6 hours"];
                        let idx = opts.iter().position(|v| *v == settings.rss_interval_mins).unwrap_or(2);
                        setting_row(ui, &theme, "Check feeds every", "How often feeds are checked while Maglev is open. Maglev checks new feeds right away.", 400.0, |ui| {
                            if let Some(i) = segmented(ui, &theme, &labels, idx) {
                                self.edit_settings(|s| s.rss_interval_mins = opts[i]);
                            }
                        });
                    });

                    // ---------------------------------------------------------------- Subtitles
                    ui.add_space(16.0);
                    section_label(ui, &theme, "Subtitles");
                    ui.add_space(4.0);
                    card_full(ui, &theme, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        let mut langs = settings.subtitle_languages.clone();
                        setting_row(ui, &theme, "Languages", "Two-letter codes, best first: en, es, fr, de, it, pt, ja…", 250.0, |ui| {
                            if styled_input(ui, &theme, "sub_langs", &mut langs, "en", true, false, 210.0).changed() {
                                self.edit_settings(|s| s.subtitle_languages = langs.clone());
                            }
                        });
                        ui.add(Label::new(RichText::new("Gestdown and Subtitle Cat need no account. OpenSubtitles is optional and needs a free API key; signing in raises its download limit.").font(f.body_small.clone()).color(c.muted)).wrap());
                        hline(ui, &theme);

                        let mut key = settings.opensubtitles_api_key.clone();
                        setting_row(ui, &theme, "OpenSubtitles API key", "Free from opensubtitles.com → Consumers → API key.", 320.0, |ui| {
                            if styled_input(ui, &theme, "os_key", &mut key, "optional", true, false, 280.0).changed() {
                                self.edit_settings(|s| s.opensubtitles_api_key = key.trim().to_string());
                            }
                        });
                        let mut user = settings.opensubtitles_username.clone();
                        setting_row(ui, &theme, "OpenSubtitles username", "Optional. Only used to download subtitles from OpenSubtitles.", 320.0, |ui| {
                            if styled_input(ui, &theme, "os_user", &mut user, "optional", false, false, 280.0).changed() {
                                self.edit_settings(|s| s.opensubtitles_username = user.trim().to_string());
                            }
                        });
                        let mut pass = settings.opensubtitles_password.clone();
                        setting_row(ui, &theme, "OpenSubtitles password", "Stored on this PC in Maglev's settings file, never sent anywhere else.", 320.0, |ui| {
                            if styled_input(ui, &theme, "os_pass", &mut pass, "optional", false, true, 280.0).changed() {
                                self.edit_settings(|s| s.opensubtitles_password = pass.clone());
                            }
                        });
                    });

                    // ---------------------------------------------------------------- Tools
                    ui.add_space(16.0);
                    section_label(ui, &theme, "Helpers & runtime");
                    ui.add_space(4.0);
                    card_full(ui, &theme, |ui| {
                        ui.spacing_mut().item_spacing.y = 12.0;
                        tool_row(
                            ui,
                            &theme,
                            "yt-dlp",
                            "Reads supported video sites and downloads the quality you choose.",
                            self.tools.yt_dlp.as_deref(),
                        );
                        hline(ui, &theme);
                        tool_row(ui, &theme, "FFmpeg", "Merges separate video and audio streams, and converts audio-only saves.", self.tools.ffmpeg.as_deref());
                        hline(ui, &theme);
                        tool_row(ui, &theme, "FFprobe", "Reads stream details from the files you save.", self.tools.ffprobe.as_deref());
                        hline(ui, &theme);
                        let (browser_ok, browser_note) = if self.browser.is_some() {
                            (true, "Microsoft Edge WebView2 is running the built-in browser.".to_string())
                        } else if let Some(err) = &self.browser_err {
                            (false, err.clone())
                        } else {
                            (true, "The built-in browser starts the first time you open the Browser tab. It uses the Microsoft Edge WebView2 Runtime.".to_string())
                        };
                        ui.horizontal(|ui| {
                            let left_w = (ui.available_width() - 90.0).max(140.0);
                            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                ui.set_max_width(left_w);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new("Browser (WebView2)").font(f.body.clone()).color(c.text));
                                ui.add(Label::new(RichText::new(&browser_note).font(f.body_small.clone()).color(c.muted)).wrap());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if browser_ok {
                                    tag(ui, &theme, "ready", c.success);
                                } else {
                                    tag(ui, &theme, "missing", c.warning);
                                }
                            });
                        });
                        ui.add_space(2.0);
                        ui.add(
                            Label::new(
                                RichText::new("Maglev Desktop's interface and download engine are written in Rust. Site video extraction and media merging use the bundled yt-dlp and FFmpeg command-line helpers, which are separate open-source programs with their own licenses.")
                                    .font(f.body_small.clone())
                                    .color(c.faint),
                            )
                            .wrap(),
                        );
                    });

                    // ---------------------------------------------------------------- About
                    ui.add_space(16.0);
                    section_label(ui, &theme, "About");
                    ui.add_space(4.0);
                    card_full(ui, &theme, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Maglev Desktop").font(Fonts::sized(&f.heading, 20.0)).color(c.text));
                            ui.label(RichText::new(format!("version {}", APP_VERSION)).font(f.mono_small.clone()).color(c.faint));
                        });
                        ui.add(
                            Label::new(
                                RichText::new("A Windows desktop app inspired by Maglev for Android by Kaos599. Free and open source under the GNU GPL v3, with no ads, no accounts and no telemetry. Your downloads, feeds and settings stay on this PC.")
                                    .font(f.body.clone())
                                    .color(c.muted),
                            )
                            .wrap(),
                        );
                        ui.horizontal(|ui| {
                            if button_small(ui, &theme, Some(Icon::External), "Maglev for Android", BtnKind::Secondary).clicked() {
                                let _ = open::that("https://github.com/Kaos599/Maglev");
                            }
                            if button_small(ui, &theme, Some(Icon::Folder), "App data folder", BtnKind::Ghost).clicked() {
                                let dir = store::data_dir();
                                let _ = std::fs::create_dir_all(&dir);
                                let _ = open::that(dir);
                            }
                        });
                    });
                });
        });
    }
}

fn parse_allowlist(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.lines() {
        let mut line = raw.trim().to_ascii_lowercase();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("https://").or_else(|| line.strip_prefix("http://")) {
            line = rest.split('/').next().unwrap_or(rest).to_string();
        }
        let line = line.trim_end_matches('/').to_string();
        if !line.is_empty() && !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

fn tool_row(ui: &mut Ui, theme: &Theme, name: &str, description: &str, path: Option<&Path>) {
    let c = &theme.c;
    let f = &theme.f;
    ui.horizontal(|ui| {
        let left_w = (ui.available_width() - 90.0).max(140.0);
        ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_max_width(left_w);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).font(f.body_strong.clone()).color(c.text));
            ui.add(Label::new(RichText::new(description).font(f.body_small.clone()).color(c.muted)).wrap());
            match path {
                Some(p) => {
                    ui.add(Label::new(RichText::new(p.display().to_string()).font(f.mono_small.clone()).color(c.faint)).truncate())
                        .on_hover_text(p.display().to_string());
                }
                None => {
                    ui.add(
                        Label::new(
                            RichText::new(format!("Not found. Put {name} in resources\\bin next to Maglev Desktop, or on PATH."))
                                .font(f.body_small.clone())
                                .color(c.warning),
                        )
                        .wrap(),
                    );
                }
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if path.is_some() {
                tag(ui, theme, "ready", c.success);
            } else {
                tag(ui, theme, "missing", c.warning);
            }
        });
    });
}
