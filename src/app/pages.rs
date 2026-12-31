//! Browser, Torrents and Feeds screens.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{
    vec2, Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Layout, Margin, Response, RichText, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, Ui,
};

use super::widgets::*;
use super::*;
use crate::engine::{SaveFromBrowser, Waker};
use crate::models::{Feed, TaskStatus};

impl MaglevApp {
    // -----------------------------------------------------------------------------------
    // Browser
    // -----------------------------------------------------------------------------------

    fn ensure_browser(&mut self, ctx: &egui::Context) {
        if self.browser_started {
            return;
        }
        self.browser_started = true;
        let Some(win) = self.win.clone() else {
            self.browser_err = Some("The window isn't ready for the built-in browser yet. Open the Browser tab again in a moment.".to_string());
            return;
        };
        let waker_ctx = ctx.clone();
        let waker: Waker = Arc::new(move || waker_ctx.request_repaint());
        match Browser::create(&win, self.engine.clone(), (0.0, 0.0, 640.0, 480.0), waker) {
            Ok(b) => {
                self.browser = Some(b);
                self.browser_err = None;
            }
            Err(e) => {
                self.browser = None;
                self.browser_err = Some(e);
            }
        }
    }

    fn save_current_page(&mut self) {
        let Some(b) = &self.browser else { return };
        let shared = b.shared.lock().clone();
        if shared.url.trim().is_empty() {
            self.engine.toast(ToastKind::Info, "Open a page with a video first, then press Save this video.");
            return;
        }
        let title = if shared.title.trim().is_empty() { "Video".to_string() } else { shared.title.clone() };
        self.engine.browser_save(SaveFromBrowser { url: shared.url.clone(), page_url: shared.url.clone(), title });
        self.page = Page::Downloads;
        self.dl_filter = DlFilter::All;
    }

    pub fn browser_page(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();
        self.ensure_browser(&ctx);

        let shared = self.browser.as_ref().map(|b| b.shared.lock().clone()).unwrap_or_default();
        if shared.url != self.browser_synced_url {
            self.browser_synced_url = shared.url.clone();
            self.browser_addr = shared.url.clone();
            self.browser_show_media = true;
        }

        let mut nav_cmd: Option<&'static str> = None;
        let mut goto: Option<String> = None;
        let mut save_clicked = false;
        let mut reveal_media = false;

        // Toolbar
        Frame::new()
            .fill(c.bg)
            .inner_margin(Margin { left: 14, right: 14, top: 10, bottom: 10 })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let ready = self.browser.is_some();
                    ui.add_enabled_ui(ready, |ui| {
                        if icon_button(ui, &theme, Icon::Back, "Back", false).clicked() {
                            nav_cmd = Some("back");
                        }
                        if icon_button(ui, &theme, Icon::Forward, "Forward", false).clicked() {
                            nav_cmd = Some("forward");
                        }
                        if icon_button(ui, &theme, if shared.loading { Icon::X } else { Icon::Reload }, if shared.loading { "Stop loading" } else { "Reload" }, false).clicked() {
                            nav_cmd = Some(if shared.loading { "stop" } else { "reload" });
                        }
                        if icon_button(ui, &theme, Icon::Home, "Start page", shared.url.is_empty()).clicked() {
                            nav_cmd = Some("home");
                        }
                    });
                    ui.add_space(4.0);

                    let right_w = 264.0;
                    let addr_w = (ui.available_width() - right_w).max(120.0);
                    let font = FontId::new(13.0, f.mono.family.clone());
                    let frame = Frame::new()
                        .fill(c.raised)
                        .stroke(Stroke::new(1.0, c.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 8));
                    let enabled = self.browser.is_some();
                    let resp = ui.add_enabled(
                        enabled,
                        TextEdit::singleline(&mut self.browser_addr)
                            .id_salt("browser_addr")
                            .hint_text(RichText::new("Search, or type an address").font(font.clone()).color(c.faint))
                            .font(font)
                            .text_color(c.text)
                            .frame(frame)
                            .desired_width(addr_w),
                    );
                    if resp.clicked() || resp.gained_focus() {
                        // The WebView is a native child window: clicking our own address bar does
                        // not take keyboard focus away from it by itself, so ask explicitly.
                        if let Some(b) = self.browser.as_ref() {
                            b.focus_parent();
                        }
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let t = self.browser_addr.trim().to_string();
                        if !t.is_empty() {
                            goto = Some(t);
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if shared.has_media && !self.browser_show_media {
                            if button_small(ui, &theme, Some(Icon::Video), "Media", BtnKind::OutlineAccent).clicked() {
                                reveal_media = true;
                            }
                        }
                        let can_save = ready && !shared.url.is_empty();
                        ui.add_enabled_ui(can_save, |ui| {
                            let kind = if shared.has_media { BtnKind::Primary } else { BtnKind::Secondary };
                            if button_icon(ui, &theme, Icon::Download, "Save this video", kind).clicked() {
                                save_clicked = true;
                            }
                        });
                        let blocked = self.engine.adblock.stats.blocked.load(Ordering::Relaxed);
                        let ab_on = self.engine.adblock.enabled.load(Ordering::Relaxed);
                        Frame::new()
                            .fill(c.surface)
                            .stroke(Stroke::new(1.0, c.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(9, 7))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (ir, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                                    icon(ui.painter(), Icon::Shield, ir, if ab_on { c.accent_text } else { c.faint }, 2.0);
                                    let txt = if ab_on { format!("{blocked} blocked") } else { "Off".to_string() };
                                    ui.label(RichText::new(txt).font(f.mono_small.clone()).color(if ab_on { c.muted } else { c.faint }));
                                });
                            })
                            .response
                            .on_hover_text("Requests blocked by the ad and tracker blocker on this run");
                    });
                });
            });

        if reveal_media {
            self.browser_show_media = true;
        }
        if let Some(cmd) = nav_cmd {
            if let Some(b) = self.browser.as_mut() {
                match cmd {
                    "back" => b.back(),
                    "forward" => b.forward(),
                    "reload" => b.reload(),
                    "stop" => b.stop(),
                    "home" => {
                        b.go_home();
                        self.browser_addr.clear();
                    }
                    _ => {}
                }
            }
        }
        if let Some(target) = goto {
            if let Some(b) = self.browser.as_mut() {
                b.navigate(&target);
                // Typing is done: let the keyboard drive the page again.
                b.focus_page();
            }
            // Keep the typed address until the page reports its final URL.
        }
        if save_clicked {
            self.save_current_page();
            return;
        }

        // Media the page has exposed (videos, audio, download links).
        let sniffed: Vec<crate::engine::SniffedMedia> = {
            let b = self.engine.browser.lock();
            let page = shared.url.clone();
            let mut v: Vec<crate::engine::SniffedMedia> = b
                .sniffed
                .iter()
                .filter(|m| m.page_url == page || m.page_url.is_empty())
                .cloned()
                .collect();
            v.sort_by(|a, b| b.at.cmp(&a.at));
            v.truncate(4);
            v
        };
        let mut queue_media: Option<(String, String)> = None;
        if self.browser_show_media && !sniffed.is_empty() {
            let w = ui.available_width();
            Frame::new()
                .fill(c.surface)
                .stroke(Stroke::new(1.0, c.border))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width((w - 38.0).max(100.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (ir, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                        icon(ui.painter(), Icon::Video, ir, c.download, 2.0);
                        ui.label(RichText::new("Found on this page").font(f.mono_small.clone()).color(c.download));
                        for m in &sniffed {
                            let name = short_media_name(&m.url, &m.kind);
                            let label = match m.size_hint {
                                Some(sz) => format!("{name} · {}", format_size(sz)),
                                None => name,
                            };
                            if button_small(ui, &theme, Some(if m.kind.eq_ignore_ascii_case("audio") { Icon::Music } else { Icon::Download }), &label, BtnKind::OutlineAccent).clicked() {
                                queue_media = Some((m.url.clone(), m.page_title.clone()));
                            }
                        }
                        if button_small(ui, &theme, None, "Hide", BtnKind::Ghost).clicked() {
                            self.browser_show_media = false;
                        }
                    });
                })
                .response
                .on_hover_text("Media streams the page loaded. Saving one queues the direct stream address.");
        }
        if let Some((url, title)) = queue_media {
            let t = if title.trim().is_empty() { None } else { Some(title.as_str()) };
            let id = self.engine.enqueue_file(&url, t, None, Some("Browser".to_string()));
            let name = self.engine.item(&id).map(|d| d.title).unwrap_or_default();
            self.engine.toast(ToastKind::Info, format!("Added {name} to downloads"));
            self.page = Page::Downloads;
            return;
        }

        // The rest of the window belongs to the native WebView.
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, CornerRadius::ZERO, c.bg);

        if let Some(err) = self.browser_err.clone() {
            let mut retry = false;
            let mut typed: Option<String> = None;
            let w = rect.width();
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.set_width(w);
                Frame::new().inner_margin(Margin::symmetric(40, 36)).show(ui, |ui| {
                    card_full(ui, &theme, |ui| {
                        let mut body = err.clone();
                        body.push_str("  You can still paste links, download torrents and use everything else in Maglev.");
                        retry = empty_state(ui, &theme, Icon::Globe, "The built-in browser couldn't start", &body, Some(("Try again", BtnKind::OutlineAccent)));
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("Or type an address and open it in your default browser:").font(f.body_small.clone()).color(c.muted));
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                text_input(ui, &theme, "fallback_addr", &mut self.browser_fallback_addr, "https://…", f.body_small.clone(), 320.0);
                                if button_small(ui, &theme, Some(Icon::External), "Open externally", BtnKind::Secondary).clicked()
                                    && !self.browser_fallback_addr.trim().is_empty()
                                {
                                    typed = Some(self.browser_fallback_addr.trim().to_string());
                                }
                            });
                        });
                    });
                });
            });
            if retry {
                self.browser_started = false;
                self.browser_err = None;
                ctx.request_repaint();
            }
            if let Some(t) = typed {
                let _ = open::that(t);
            }
            return;
        }

        let modal_open = self.quality.is_some() || self.confirm_delete.is_some();
        if let Some(b) = self.browser.as_mut() {
            let ppp = ctx.pixels_per_point();
            let native = self.win.as_ref().map(|w| w.scale_factor() as f32).unwrap_or(1.0).max(0.1);
            let k = (ppp / native) as f64;
            b.set_bounds(rect.left() as f64 * k, rect.top() as f64 * k, rect.width() as f64 * k, rect.height() as f64 * k);
            b.set_visible(!modal_open);
        } else {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    loading_row(ui, &theme, "Starting the browser…", c.accent_text);
                });
            });
        }
    }

    // -----------------------------------------------------------------------------------
    // Torrents
    // -----------------------------------------------------------------------------------

    fn update_feed(&self, id: &str, f: impl FnOnce(&mut Feed)) {
        {
            let mut st = self.engine.state.lock();
            if let Some(fd) = st.feeds.iter_mut().find(|x| x.id == id) {
                f(fd);
            }
        }
        self.engine.mark_dirty();
    }

    pub fn torrents_page(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();

        ScrollArea::vertical().id_salt("torrents_scroll").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 28 })
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(1080.0));
                    page_header(
                        ui,
                        &theme,
                        "Torrents",
                        "Search public sources for magnets, or add your own magnet and .torrent files.",
                        |_ui| {},
                    );
                    ui.add_space(14.0);

                    let mut do_search = false;
                    let mut queued_magnet: Option<String> = None;
                    let mut pick_file = false;

                    // Search box
                    card_full(ui, &theme, |ui| {
                        let btn_w = 124.0;
                        let input_w = (ui.available_width() - btn_w - 10.0).max(160.0);
                        let font = FontId::new(15.0, egui::FontFamily::Proportional);
                        let frame = Frame::new()
                            .fill(c.raised)
                            .stroke(Stroke::new(1.0, c.border))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(14, 10));
                        let resp = ui.add(
                            TextEdit::singleline(&mut self.torrent_query)
                                .id_salt("torrent_query")
                                .hint_text(RichText::new("What are you looking for?").font(font.clone()).color(c.faint))
                                .font(font)
                                .text_color(c.text)
                                .frame(frame)
                                .desired_width(input_w),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            do_search = true;
                        }
                        if button_lg(ui, &theme, Some(Icon::Search), "Search", BtnKind::Primary).clicked() {
                            do_search = true;
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Searches The Pirate Bay, Nyaa, YTS, Torrents-CSV, BitSearch and EZTV at the same time.")
                                .font(f.body_small.clone())
                                .color(c.muted),
                        );
                    });

                    ui.add_space(10.0);

                    // Add magnet / .torrent
                    card_full(ui, &theme, |ui| {
                        section_label(ui, &theme, "Or add your own");
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            let btns_w = 330.0;
                            let input_w = (ui.available_width() - btns_w).max(160.0);
                            let resp = text_input(
                                ui,
                                &theme,
                                "torrent_add",
                                &mut self.torrent_add,
                                "magnet:?xt=urn:btih:…",
                                f.mono.clone(),
                                input_w,
                            );
                            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (button_icon(ui, &theme, Icon::Plus, "Add magnet", BtnKind::Secondary).clicked() || enter) && !self.torrent_add.trim().is_empty() {
                                queued_magnet = Some(self.torrent_add.trim().to_string());
                            }
                            if button_icon(ui, &theme, Icon::Folder, "Open .torrent file", BtnKind::Secondary).clicked() {
                                pick_file = true;
                            }
                        });
                    });

                    let history = self.engine.search.lock().history.clone();
                    if !history.is_empty() {
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            ui.label(RichText::new("Recent").font(f.mono_small.clone()).color(c.faint));
                            for h in history.iter().take(8) {
                                if tag_button(ui, &theme, h).clicked() {
                                    self.torrent_query = h.clone();
                                    do_search = true;
                                }
                            }
                        });
                    }

                    if do_search {
                        let q = self.torrent_query.trim().to_string();
                        if q.is_empty() {
                            self.engine.toast(ToastKind::Info, "Type something to search for first.");
                        } else {
                            self.engine.start_torrent_search(&q);
                        }
                    }
                    if let Some(m) = queued_magnet {
                        if m.starts_with("magnet:") || m.starts_with("http://") || m.starts_with("https://") {
                            self.engine.add_link(m, Some("Torrents".to_string()));
                            self.torrent_add.clear();
                        } else {
                            self.engine.toast(ToastKind::Error, "That doesn't look like a magnet link. Magnet links start with magnet:?xt=urn:btih:");
                        }
                    }
                    if pick_file {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Torrent files", &["torrent"]).pick_file() {
                            self.engine.add_link(p.to_string_lossy().into_owned(), Some("Torrents".to_string()));
                        }
                    }

                    ui.add_space(16.0);

                    // Results
                    let (query, loading, outcomes, error, started) = {
                        let s = self.engine.search.lock();
                        (s.query.clone(), s.loading, s.outcomes.clone(), s.error.clone(), s.started)
                    };
                    if loading {
                        ui.add_space(6.0);
                        let secs = started.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                        loading_row(ui, &theme, &format!("Searching six sources… {secs}s"), c.accent_text);
                        ui.add_space(6.0);
                    }
                    if let Some(err) = error.clone() {
                        banner(ui, &theme, Tone::Danger, "The search didn't run", &err, None);
                        ui.add_space(8.0);
                    }

                    let total: usize = outcomes.iter().map(|o| o.results.len()).sum();
                    if outcomes.is_empty() && !loading && query.is_empty() {
                        card_full(ui, &theme, |ui| {
                            empty_state(
                                ui,
                                &theme,
                                Icon::Magnet,
                                "Search across six sources at once",
                                "Type a film, show, album or file name above. Each result shows its size, seeders and where it came from.",
                                None,
                            );
                        });
                    } else if outcomes.is_empty() && !loading && !query.is_empty() && error.is_none() {
                        card_full(ui, &theme, |ui| {
                            empty_state(ui, &theme, Icon::Search, "No results", &format!("Nothing came back for “{query}”. Check the spelling or try a shorter name."), None);
                        });
                    } else if !outcomes.is_empty() {
                        // Source filter chips
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            if chip(ui, &theme, "All sources", self.torrent_source == 0, Some(total)).clicked() {
                                self.torrent_source = 0;
                            }
                            for (i, o) in outcomes.iter().enumerate() {
                                if chip(ui, &theme, &o.source, self.torrent_source == i + 1, Some(o.results.len())).clicked() {
                                    self.torrent_source = i + 1;
                                }
                            }
                        });

                        let failed: Vec<String> = outcomes
                            .iter()
                            .filter(|o| o.error.is_some())
                            .map(|o| o.source.clone())
                            .collect();
                        if !failed.is_empty() {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                icon(ui.painter(), Icon::Alert, ir, c.warning, 2.0);
                                ui.add(
                                    Label::new(
                                        RichText::new(format!("Didn't answer this time: {}. The others still searched.", failed.join(", ")))
                                            .font(f.body_small.clone())
                                            .color(c.warning),
                                    )
                                    .truncate(),
                                );
                            });
                        }
                        ui.add_space(10.0);

                        let mut rows: Vec<crate::models::TorrentResult> = Vec::new();
                        for (i, o) in outcomes.iter().enumerate() {
                            if self.torrent_source == 0 || self.torrent_source == i + 1 {
                                rows.extend(o.results.iter().cloned());
                            }
                        }
                        rows.sort_by(|a, b| b.seeders.cmp(&a.seeders).then_with(|| b.size_bytes.cmp(&a.size_bytes)));
                        let shown = rows.len().min(80);
                        ui.horizontal(|ui| {
                            section_label(ui, &theme, &format!("Results for “{query}”"));
                            if !rows.is_empty() {
                                ui.label(RichText::new("· most seeders first").font(f.mono_small.clone()).color(c.faint));
                            }
                        });
                        ui.add_space(2.0);
                        if rows.is_empty() {
                            card_full(ui, &theme, |ui| {
                                empty_state(ui, &theme, Icon::Search, "Nothing in this source", "Try another source chip, or search again with fewer words.", None);
                            });
                        }
                        let mut copy_magnet: Option<String> = None;
                        let mut add_magnet: Option<String> = None;
                        for r in rows.iter().take(shown) {
                            Frame::new()
                                .fill(c.surface)
                                .stroke(Stroke::new(1.0, c.border))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                    ui.horizontal(|ui| {
                                        let (tile, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                                        ui.painter().rect_filled(tile, CornerRadius::same(9), c.raised);
                                        icon(ui.painter(), torrent_icon(&r.category), egui::Rect::from_center_size(tile.center(), vec2(19.0, 19.0)), c.muted, 1.9);
                                        let mid_w = (ui.available_width() - 210.0).max(140.0);
                                        ui.allocate_ui_with_layout(vec2(mid_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                            ui.set_max_width(mid_w);
                                            ui.spacing_mut().item_spacing.y = 3.0;
                                            ui.add(Label::new(RichText::new(&r.name).font(f.body.clone()).color(c.text)).truncate())
                                                .on_hover_text(&r.name);
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                tag(ui, &theme, &r.source, c.muted);
                                                let mut bits = vec![if r.size_bytes > 0 { format_size(r.size_bytes) } else { "Size —".to_string() }];
                                                bits.push(format!("S:{}", r.seeders));
                                                bits.push(format!("L:{}", r.leechers));
                                                if !r.category.trim().is_empty() && r.category != "—" {
                                                    bits.push(r.category.clone());
                                                }
                                                if let Some(ts) = r.published_at {
                                                    bits.push(format_date_ago(ts));
                                                }
                                                ui.add(Label::new(RichText::new(bits.join(" · ")).font(f.mono_small.clone()).color(c.muted)).truncate());
                                            });
                                        });
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            if icon_button(ui, &theme, Icon::Copy, "Copy magnet", false).clicked() {
                                                copy_magnet = Some(r.magnet.clone());
                                            }
                                            if button_small(ui, &theme, Some(Icon::Download), "Get", BtnKind::OutlineAccent).clicked() {
                                                add_magnet = Some(r.magnet.clone());
                                            }
                                        });
                                    });
                                });
                            ui.add_space(6.0);
                        }
                        if rows.len() > shown {
                            ui.label(
                                RichText::new(format!("Showing the top {shown} of {}. Narrow the search to see the rest.", rows.len()))
                                    .font(f.body_small.clone())
                                    .color(c.muted),
                            );
                        }
                        if let Some(m) = copy_magnet {
                            clipboard::set_text(&m);
                            self.engine.toast(ToastKind::Info, "Magnet link copied.");
                        }
                        if let Some(m) = add_magnet {
                            self.engine.add_link(m, Some("Torrents".to_string()));
                        }
                    }
                });
        });
    }

    // -----------------------------------------------------------------------------------
    // Feeds
    // -----------------------------------------------------------------------------------

    pub fn feeds_page(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        let c = theme.c.clone();
        let f = theme.f.clone();

        let feeds = self.engine.state.lock().feeds.clone();
        let settings = self.engine.state.lock().settings.clone();
        let downloads = self.engine.state.lock().downloads.clone();
        let dl_status: HashMap<String, TaskStatus> = downloads.iter().map(|d| (d.id.clone(), d.status)).collect();
        let feed_ids: Vec<String> = feeds.iter().map(|fd| fd.id.clone()).collect();
        let any_checking = self.engine.feed_checking_any.load(Ordering::Relaxed);

        ScrollArea::vertical().id_salt("feeds_scroll").auto_shrink([false, false]).show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 28 })
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width().min(1080.0));
                    let mut check_all = false;
                    page_header(
                        ui,
                        &theme,
                        "Feeds",
                        "Follow RSS or Atom feeds. Maglev checks them while it is open and can save new episodes for you.",
                        |ui| {
                            ui.add_enabled_ui(!feeds.is_empty() && !any_checking, |ui| {
                                if button_icon(ui, &theme, Icon::Refresh, "Check all", BtnKind::Secondary).clicked() {
                                    check_all = true;
                                }
                            });
                        },
                    );
                    ui.add_space(14.0);

                    // Add a feed
                    let mut add_feed = false;
                    card_full(ui, &theme, |ui| {
                        ui.horizontal(|ui| {
                            let btn_w = 130.0;
                            let input_w = (ui.available_width() - btn_w - 10.0).max(160.0);
                            let font = FontId::new(14.0, f.body.family.clone());
                            let resp = text_input(
                                ui,
                                &theme,
                                "feed_url",
                                &mut self.feed_input,
                                "https://example.com/feed.xml",
                                font,
                                input_w,
                            );
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                add_feed = true;
                            }
                            if button_icon(ui, &theme, Icon::Plus, "Add feed", BtnKind::Primary).clicked() {
                                add_feed = true;
                            }
                        });
                        ui.add_space(8.0);
                        hline(ui, &theme);
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let mut auto = settings.rss_auto_download;
                            if toggle(ui, &theme, &mut auto).changed() {
                                self.edit_settings(|s| s.rss_auto_download = auto);
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(RichText::new("Auto-download new episodes").font(f.body.clone()).color(c.text));
                                ui.label(
                                    RichText::new(format!(
                                        "Feed checks run every {} minutes. A feed only auto-downloads when this and its own switch are on.",
                                        settings.rss_interval_mins
                                    ))
                                    .font(f.body_small.clone())
                                    .color(c.muted),
                                );
                            });
                        });
                    });
                    if add_feed {
                        let url = self.feed_input.trim().to_string();
                        if url.is_empty() {
                            self.engine.toast(ToastKind::Info, "Paste a feed address first.");
                        } else if !(url.starts_with("http://") || url.starts_with("https://")) {
                            self.engine.toast(ToastKind::Error, "Feed addresses start with http:// or https://.");
                        } else {
                            self.engine.add_feed(url);
                            self.feed_input.clear();
                        }
                    }
                    if check_all && !any_checking {
                        for id in &feed_ids {
                            self.engine.check_feed(id, false);
                        }
                    }

                    ui.add_space(16.0);
                    if feeds.is_empty() {
                        card_full(ui, &theme, |ui| {
                            empty_state(
                                ui,
                                &theme,
                                Icon::Rss,
                                "No feeds yet",
                                "Add an RSS or Atom feed above. Podcasts, news sites, blogs and many video channels publish one.",
                                None,
                            );
                        });
                    }

                    let mut remove_feed: Option<String> = None;
                    let mut episode_job: Option<(String, String)> = None;
                    for feed in &feeds {
                        Frame::new()
                            .fill(c.surface)
                            .stroke(Stroke::new(1.0, c.border))
                            .corner_radius(CornerRadius::same(14))
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                ui.set_min_width((ui.available_width() - 2.0).max(10.0));
                                // Title row
                                ui.horizontal(|ui| {
                                    let (tile, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                                    ui.painter().rect_filled(tile, CornerRadius::same(10), c.raised);
                                    icon(
                                        ui.painter(),
                                        Icon::Rss,
                                        egui::Rect::from_center_size(tile.center(), vec2(20.0, 20.0)),
                                        if feed.paused { c.faint } else { c.accent_text },
                                        1.9,
                                    );
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.set_max_width((ui.available_width() - 220.0).max(160.0));
                                        let title = if feed.title.trim().is_empty() { "Untitled feed" } else { feed.title.as_str() };
                                        let mut line = ui.horizontal(|ui| {
                                            ui.add(Label::new(RichText::new(title).font(Fonts::sized(&f.body_strong, 15.0)).color(c.text)).truncate());
                                        });
                                        let _ = &mut line;
                                        ui.add(Label::new(RichText::new(&feed.url).font(f.mono_small.clone()).color(c.muted)).truncate());
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        if icon_button(ui, &theme, Icon::X, "Remove feed", false).clicked() {
                                            remove_feed = Some(feed.id.clone());
                                        }
                                        if button_small(ui, &theme, Some(Icon::Refresh), "Check now", BtnKind::Secondary).clicked() {
                                            self.engine.check_feed(&feed.id, true);
                                        }
                                        if feed.paused {
                                            tag(ui, &theme, "Paused", c.warning);
                                        }
                                    });
                                });
                                ui.add_space(10.0);

                                // Controls
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                                    let mut auto = feed.auto_download;
                                    if toggle(ui, &theme, &mut auto).changed() {
                                        self.update_feed(&feed.id, |fd| fd.auto_download = auto);
                                    }
                                    ui.label(
                                        RichText::new(if settings.rss_auto_download { "Auto-download" } else { "Auto-download (off in the switch above)" })
                                            .font(f.body_small.clone())
                                            .color(if settings.rss_auto_download { c.text } else { c.faint }),
                                    );
                                    ui.add_space(8.0);
                                    let mut paused = feed.paused;
                                    if toggle(ui, &theme, &mut paused).changed() {
                                        self.update_feed(&feed.id, |fd| fd.paused = paused);
                                    }
                                    ui.label(RichText::new("Paused").font(f.body_small.clone()).color(c.text));
                                });
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Only titles containing").font(f.body_small.clone()).color(c.muted));
                                    let buf = self.feed_words.entry(feed.id.clone()).or_insert_with(|| feed.include_words.clone());
                                    let fid = feed.id.clone();
                                    let resp = text_input(
                                        ui,
                                        &theme,
                                        &format!("feed_words_{fid}"),
                                        buf,
                                        "e.g. 1080p, a show name… (empty = everything)",
                                        f.body_small.clone(),
                                        340.0,
                                    );
                                    if resp.changed() {
                                        let v = buf.clone();
                                        self.update_feed(&fid, |fd| fd.include_words = v);
                                    }
                                });
                                ui.add_space(8.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                    let checked = match feed.last_checked {
                                        Some(t) => format!("Checked {}", format_date_ago(t)),
                                        None => "Not checked yet".to_string(),
                                    };
                                    ui.label(RichText::new(checked).font(f.mono_small.clone()).color(c.muted));
                                    ui.label(RichText::new("·").font(f.mono_small.clone()).color(c.faint));
                                    let done_eps = feed.episodes.iter().filter(|e| e.downloaded).count();
                                    ui.label(
                                        RichText::new(format!("{} episodes · {done_eps} saved", feed.episodes.len()))
                                            .font(f.mono_small.clone())
                                            .color(c.muted),
                                    );
                                });
                                if let Some(err) = feed.last_error.as_ref().filter(|e| !e.trim().is_empty()) {
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                        icon(ui.painter(), Icon::Alert, ir, c.danger, 2.0);
                                        ui.add(Label::new(RichText::new(err).font(f.body_small.clone()).color(c.danger)).wrap());
                                    });
                                }

                                if !feed.episodes.is_empty() {
                                    ui.add_space(8.0);
                                    egui::CollapsingHeader::new(
                                        RichText::new(format!("Episodes ({})", feed.episodes.len()))
                                            .font(f.body_small.clone())
                                            .color(c.muted),
                                    )
                                    .id_salt(("feed_eps", feed.id.as_str()))
                                    .default_open(false)
                                    .show(ui, |ui| {
                                        for ep in feed.episodes.iter().take(60) {
                                            ui.horizontal(|ui| {
                                                ui.add(
                                                    Label::new(RichText::new(&ep.title).font(f.body_small.clone()).color(c.text)).truncate(),
                                                )
                                                .on_hover_text(&ep.title);
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    let linked_status = ep.download_id.as_ref().and_then(|id| dl_status.get(id)).copied();
                                                    if ep.downloaded {
                                                        let (i, col, label) = match linked_status {
                                                            Some(TaskStatus::Done) | None => (Icon::Check, c.accent_text, "Saved"),
                                                            Some(TaskStatus::Downloading) | Some(TaskStatus::Queued) | Some(TaskStatus::Resolving) => {
                                                                (Icon::Download, c.download, "Downloading")
                                                            }
                                                            Some(TaskStatus::Failed) => (Icon::Alert, c.danger, "Failed"),
                                                            Some(TaskStatus::Paused) => (Icon::Pause, c.paused, "Paused"),
                                                        };
                                                        let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                                                        icon(ui.painter(), i, ir, col, 2.0);
                                                        ui.label(RichText::new(label).font(f.mono_small.clone()).color(col));
                                                    } else if button_small(ui, &theme, Some(Icon::Download), "Download", BtnKind::OutlineAccent).clicked() {
                                                        episode_job = Some((feed.id.clone(), ep.id.clone()));
                                                    }
                                                    if let Some(ts) = ep.published_at {
                                                        ui.label(RichText::new(format_date_ago(ts)).font(f.mono_small.clone()).color(c.faint));
                                                    }
                                                });
                                            });
                                        }
                                        if feed.episodes.len() > 60 {
                                            ui.label(
                                                RichText::new(format!("Showing the newest 60 of {}.", feed.episodes.len()))
                                                    .font(f.mono_small.clone())
                                                    .color(c.faint),
                                            );
                                        }
                                    });
                                }
                            });
                        ui.add_space(10.0);
                    }
                    if let Some(id) = remove_feed {
                        {
                            let mut st = self.engine.state.lock();
                            st.feeds.retain(|fd| fd.id != id);
                        }
                        self.feed_words.remove(&id);
                        self.engine.mark_dirty();
                        self.engine.toast(ToastKind::Info, "Feed removed.");
                    }
                    if let Some((fid, eid)) = episode_job {
                        self.engine.download_episode(&fid, &eid);
                    }
                });
        });
    }
}

fn torrent_icon(category: &str) -> Icon {
    let c = category.to_ascii_lowercase();
    if c.contains("video") || c.contains("movie") || c.contains("tv") || c.contains("film") || c.contains("show") || c.contains("anime") {
        Icon::Film
    } else if c.contains("audio") || c.contains("music") || c.contains("mp3") || c.contains("flac") || c.contains("book") {
        Icon::Music
    } else {
        Icon::File
    }
}

fn short_media_name(url: &str, kind: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.rsplit('/').filter(|s| !s.is_empty()).next().unwrap_or("");
    let name = if last.is_empty() || last.len() > 42 { format!("{} stream", kind) } else { last.to_string() };
    if name.len() > 42 {
        let mut s: String = name.chars().take(39).collect();
        s.push('…');
        s
    } else {
        name
    }
}

/// A clickable tag used for recent searches, rendered like a small secondary chip.
fn tag_button(ui: &mut Ui, theme: &Theme, label: &str) -> Response {
    let c = &theme.c;
    let font = theme.f.body_small.clone();
    let mut shown: String = label.chars().take(24).collect();
    if label.chars().count() > 24 {
        shown.push('…');
    }
    let g = ui.painter().layout_no_wrap(shown, font, Color32::PLACEHOLDER);
    let w = g.size().x + 22.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = resp.hovered();
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(14), if hovered { c.raised } else { c.surface });
    p.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, if hovered { c.border_strong } else { c.border }),
        StrokeKind::Inside,
    );
    let fg = if hovered { c.text } else { c.muted };
    p.galley(egui::pos2(rect.center().x - g.size().x / 2.0, rect.center().y - g.size().y / 2.0), g, fg);
    resp
}
