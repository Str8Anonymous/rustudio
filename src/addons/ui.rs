//! `File > Manage Addons…` modal UI (Desktop & Web).

use egui::{CornerRadius, Margin, RichText, Sense, Stroke, Vec2};
use rustudio_addons::{AddonSource, DiagnosticLevel};
use rustudio_engine::theme;

use super::{rgba_to_color32, source_detail};

#[derive(Default)]
pub struct ManageAddonsDialog {
    pub open: bool,
    pub search: String,
    pub status: Option<String>,
}

impl ManageAddonsDialog {
    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        let mut pick_theme: Option<String> = None;
        let mut do_reload = false;
        #[cfg(not(target_arch = "wasm32"))]
        let mut do_open_folder = false;

        let snap = super::snapshot();

        egui::Window::new("Manage Addons")
            .id(egui::Id::new("manage_addons_modal"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(620.0, 500.0))
            .min_size(Vec2::new(420.0, 340.0))
            .show(ctx, |ui| {
                // Top action bar: search + Reload + Open Addons Folder (Desktop).
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("Search addons & themes…")
                            .desired_width(220.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        #[cfg(not(target_arch = "wasm32"))]
                        if ui.button("Open Addons Folder").clicked() {
                            do_open_folder = true;
                        }
                        if ui.button("Reload").clicked() {
                            do_reload = true;
                        }
                    });
                });

                if let Some(msg) = &self.status {
                    ui.add_space(4.0);
                    ui.label(RichText::new(msg).small().color(theme::text_dim()));
                }

                ui.add_space(6.0);
                ui.separator();

                let q = self.search.trim().to_ascii_lowercase();

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // --- UI Themes section (instant live preview) ---
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("UI Themes").strong().size(13.5));
                            ui.label(
                                RichText::new("Click any theme to preview immediately")
                                    .small()
                                    .color(theme::text_dim()),
                            );
                        });
                        ui.add_space(4.0);

                        ui.horizontal_wrapped(|ui| {
                            for entry in &snap.ui_themes {
                                if !q.is_empty()
                                    && !entry.theme.name.to_ascii_lowercase().contains(&q)
                                    && !entry.theme.id.to_ascii_lowercase().contains(&q)
                                    && !entry.addon_name.to_ascii_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                let active = entry.theme.id == snap.active_ui_theme_id;
                                let bg = if active {
                                    theme::select_bg()
                                } else {
                                    theme::panel_dark()
                                };
                                let stroke = if active {
                                    Stroke::new(1.5, theme::select())
                                } else {
                                    Stroke::new(1.0, theme::divider())
                                };
                                let frame = egui::Frame::new()
                                    .fill(bg)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(10, 8));
                                let resp = frame
                                    .show(ui, |ui| {
                                        ui.set_min_width(172.0);
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                // Three-dot palette swatch
                                                let swatch_size = Vec2::new(10.0, 10.0);
                                                for swatch_rgba in [
                                                    entry.theme.panel,
                                                    entry.theme.accent,
                                                    entry.theme.text,
                                                ] {
                                                    let (r, _) = ui.allocate_exact_size(
                                                        swatch_size,
                                                        Sense::hover(),
                                                    );
                                                    ui.painter().rect_filled(
                                                        r,
                                                        2.0,
                                                        rgba_to_color32(swatch_rgba),
                                                    );
                                                    ui.painter().rect_stroke(
                                                        r,
                                                        2.0,
                                                        Stroke::new(0.5, theme::divider()),
                                                        egui::StrokeKind::Inside,
                                                    );
                                                }
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new(&entry.theme.name).strong(),
                                                );
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} · {}",
                                                        entry.theme.appearance.label(),
                                                        entry.source.label()
                                                    ))
                                                    .small()
                                                    .color(theme::text_dim()),
                                                );
                                                if active {
                                                    ui.label(
                                                        RichText::new("Active")
                                                            .small()
                                                            .strong()
                                                            .color(theme::select()),
                                                    );
                                                }
                                            });
                                        });
                                    })
                                    .response
                                    .interact(Sense::click());
                                if resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                if resp.clicked() && !active {
                                    pick_theme = Some(entry.theme.id.clone());
                                }
                            }
                        });

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(6.0);

                        // --- Installed & Built-in Addons section ---
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Installed Addons ({})", snap.addons.len()))
                                    .strong()
                                    .size(13.5),
                            );
                            if snap.no_addons {
                                ui.label(
                                    RichText::new("Safe mode: user addons disabled")
                                        .small()
                                        .color(theme::warn()),
                                );
                            }
                        });
                        ui.add_space(4.0);

                        let mut shown_any = false;
                        for addon in &snap.addons {
                            let m = &addon.manifest;
                            if !q.is_empty()
                                && !m.name.to_ascii_lowercase().contains(&q)
                                && !m.id.to_ascii_lowercase().contains(&q)
                                && !m.description.to_ascii_lowercase().contains(&q)
                                && !m.author.to_ascii_lowercase().contains(&q)
                            {
                                continue;
                            }
                            shown_any = true;
                            egui::Frame::new()
                                .fill(theme::panel_dark())
                                .stroke(Stroke::new(1.0, theme::divider()))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&m.name).strong().size(13.0));
                                        ui.label(
                                            RichText::new(format!("v{}", m.version))
                                                .small()
                                                .color(theme::text_dim()),
                                        );
                                        let badge_color = match addon.source {
                                            AddonSource::BuiltIn => theme::text_dim(),
                                            AddonSource::UserDir(_) => theme::select(),
                                            AddonSource::CliDir(_) => theme::warn(),
                                        };
                                        ui.label(
                                            RichText::new(format!("[{}]", addon.source.label()))
                                                .small()
                                                .color(badge_color),
                                        );
                                        if let Some(first_theme) = addon.ui_theme_ids.first() {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let is_active =
                                                        *first_theme == snap.active_ui_theme_id;
                                                    if ui
                                                        .add_enabled(
                                                            !is_active,
                                                            egui::Button::new(if is_active {
                                                                "Active Theme"
                                                            } else {
                                                                "Use Theme"
                                                            })
                                                            .small(),
                                                        )
                                                        .clicked()
                                                    {
                                                        pick_theme = Some(first_theme.clone());
                                                    }
                                                },
                                            );
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&m.id)
                                                .small()
                                                .monospace()
                                                .color(theme::text_dim()),
                                        );
                                        if !m.author.is_empty() {
                                            ui.label(
                                                RichText::new(format!("by {}", m.author))
                                                    .small()
                                                    .color(theme::text_dim()),
                                            );
                                        }
                                    });
                                    if !m.description.is_empty() {
                                        ui.add_space(2.0);
                                        ui.label(RichText::new(&m.description).size(12.0));
                                    }
                                    if !matches!(addon.source, AddonSource::BuiltIn) {
                                        ui.label(
                                            RichText::new(source_detail(&addon.source))
                                                .small()
                                                .monospace()
                                                .color(theme::text_dim()),
                                        );
                                    }
                                });
                            ui.add_space(4.0);
                        }
                        if !shown_any {
                            ui.label(
                                RichText::new("No matching addons.")
                                    .italics()
                                    .color(theme::text_dim()),
                            );
                        }

                        // --- Diagnostics section ---
                        if !snap.diagnostics.is_empty() {
                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!(
                                    "Load Diagnostics ({})",
                                    snap.diagnostics.len()
                                ))
                                .strong()
                                .color(theme::warn()),
                            );
                            ui.add_space(4.0);
                            for diag in &snap.diagnostics {
                                let (tag, col) = match diag.level {
                                    DiagnosticLevel::Warning => ("WARN", theme::warn()),
                                    DiagnosticLevel::Error => ("ERROR", theme::error()),
                                };
                                egui::Frame::new()
                                    .fill(theme::panel_dark())
                                    .stroke(Stroke::new(1.0, theme::divider()))
                                    .corner_radius(CornerRadius::same(3))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(RichText::new(tag).small().strong().color(col));
                                            ui.label(
                                                RichText::new(&diag.source)
                                                    .small()
                                                    .monospace()
                                                    .color(theme::text_dim()),
                                            );
                                        });
                                        ui.label(RichText::new(&diag.message).small());
                                    });
                                ui.add_space(3.0);
                            }
                        }

                        // --- Footer info ---
                        ui.add_space(10.0);
                        #[cfg(not(target_arch = "wasm32"))]
                        {
                            ui.label(
                                RichText::new(format!(
                                    "Addons folder: {}",
                                    snap.addons_dir.display()
                                ))
                                .small()
                                .monospace()
                                .color(theme::text_dim()),
                            );
                        }
                        #[cfg(target_arch = "wasm32")]
                        {
                            ui.label(
                                RichText::new(
                                    "Built-in theme addons are active on Web; custom package import arrives in Milestone 1.",
                                )
                                .small()
                                .color(theme::text_dim()),
                            );
                        }
                    });
            });

        self.open = open;

        if let Some(theme_id) = pick_theme {
            if super::select_ui_theme(&theme_id) {
                self.status = Some(format!("Switched UI theme to {theme_id}."));
                ctx.request_repaint();
            }
        }
        if do_reload {
            let n = super::reload();
            self.status = Some(format!("Reloaded {n} addon(s)."));
            ctx.request_repaint();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if do_open_folder {
            match super::open_addons_folder() {
                Ok(dir) => self.status = Some(format!("Opened {}", dir.display())),
                Err(e) => self.status = Some(e),
            }
        }
    }
}
