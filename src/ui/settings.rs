// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Settings: language, appearance, behaviour and where the data lives.

use super::i18n::{t, tf};
use super::theme;
use super::widgets::{self, bold_text};
use super::{App, REPO_URL, icons};
use eframe::egui::{self, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use funki::core::model::{Accent, Algorithm, CardText, Language, ThemeChoice};

fn section(rtl: bool, pal: super::theme::Palette, ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.label(bold_text(title, 18.0));
    Frame::new().fill(pal.surface).stroke(Stroke::new(1.5, theme::mix(pal.border, pal.edge, 0.6))).corner_radius(16).inner_margin(Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        App::flow(rtl, ui, add);
    });
    ui.add_space(6.0);
}

/// The learning methods: three cards to choose from, each with a short explanation, and the
/// options that belong to the chosen one.
fn method(app: &mut App, ui: &mut Ui, changed: &mut bool) {
    let pal = app.pal;
    let rtl = app.rtl;
    for algo in Algorithm::ALL {
        let (icon, title, body) = match algo {
            Algorithm::Funki => (icons::TARGET, "method.funki", "method.funki_body"),
            Algorithm::Sm2 => (icons::CLOCK, "method.sm2", "method.sm2_body"),
            Algorithm::Fsrs => (icons::BRAIN, "method.fsrs", "method.fsrs_body"),
        };
        let selected = app.lib.settings.algorithm == algo;
        let stroke = if selected { Stroke::new(2.0, pal.accent) } else { Stroke::new(1.5, pal.border) };
        let fill = if selected { pal.accent_soft } else { pal.surface };
        let frame = Frame::new().fill(fill).stroke(stroke).corner_radius(14).inner_margin(Margin::symmetric(14, 10));
        let response = frame
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                App::flow(rtl, ui, |ui| {
                    ui.label(widgets::icon_label(icon, t(title), 16.0, if selected { pal.accent_text } else { pal.text }));
                    ui.add(egui::Label::new(RichText::new(t(body)).color(pal.muted).size(13.5)).wrap().selectable(false));
                });
            })
            .response
            .interact(Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, t(title)));
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() && !selected {
            app.lib.settings.algorithm = algo;
            app.home.rows_revision = u64::MAX;
            *changed = true;
        }
        ui.add_space(4.0);
    }
    if app.lib.settings.algorithm.is_scheduled() {
        ui.horizontal_wrapped(|ui| {
            ui.label(t("method.new_per_day"));
            let mut n = i32::from(app.lib.settings.new_per_day);
            if ui.add(egui::Slider::new(&mut n, 0..=200).integer()).changed() {
                app.lib.settings.new_per_day = n as u16;
                app.home.rows_revision = u64::MAX;
                *changed = true;
            }
        });
        ui.add(egui::Label::new(RichText::new(t("method.new_hint")).color(pal.muted).size(12.5)).wrap());
    }
    if app.lib.settings.algorithm == Algorithm::Fsrs {
        ui.horizontal_wrapped(|ui| {
            ui.label(t("method.retention"));
            let mut r = i32::from(app.lib.settings.retention);
            if ui.add(egui::Slider::new(&mut r, 70..=97).suffix(" %").integer()).changed() {
                app.lib.settings.retention = r as u8;
                *changed = true;
            }
        });
        ui.add(egui::Label::new(RichText::new(t("method.retention_hint")).color(pal.muted).size(12.5)).wrap());
    }
    ui.add(egui::Label::new(RichText::new(t("method.note")).color(pal.muted).size(12.5)).wrap());
}

fn accent_key(a: Accent) -> &'static str {
    match a {
        Accent::Lavender => "accent.lavender",
        Accent::Sky => "accent.sky",
        Accent::Mint => "accent.mint",
        Accent::Peach => "accent.peach",
        Accent::Rose => "accent.rose",
        Accent::Periwinkle => "accent.periwinkle",
        Accent::Aqua => "accent.aqua",
        Accent::Sage => "accent.sage",
        Accent::Lemon => "accent.lemon",
        Accent::Coral => "accent.coral",
        Accent::Orchid => "accent.orchid",
    }
}

fn open_folder(path: &std::path::Path) {
    let program = if cfg!(windows) { "explorer" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let _ = std::process::Command::new(program).arg(path).spawn();
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let pal = app.pal;
    let mut changed = false;
    ScrollArea::vertical().id_salt("settings-page").auto_shrink([false, false]).show(ui, |ui| {
        widgets::centered_column(ui, 760.0, |ui| {
            App::flow(app.rtl, ui, |ui| {
                ui.label(bold_text(t("nav.settings"), 30.0));

                section(app.rtl, app.pal, ui, t("settings.language"), |ui| {
                    let current = app.lib.settings.language;
                    let name = |l: Language| l.native_name().unwrap_or_else(|| t("settings.system"));
                    egui::ComboBox::from_id_salt("language").selected_text(name(current)).width(240.0).show_ui(ui, |ui| {
                        for l in Language::ALL {
                            if ui.selectable_label(current == l, name(l)).clicked() {
                                app.lib.settings.language = l;
                                changed = true;
                            }
                        }
                    });
                    ui.label(RichText::new(t("settings.language_hint")).color(pal.muted).size(13.0));
                });

                section(app.rtl, app.pal, ui, t("settings.appearance"), |ui| {
                    ui.label(RichText::new(t("settings.theme")).color(pal.muted).size(13.0));
                    ui.horizontal_wrapped(|ui| {
                        for (choice, glyph, key) in [
                            (ThemeChoice::System, icons::MAXIMIZE, "settings.system"),
                            (ThemeChoice::Light, icons::EYE, "settings.light"),
                            (ThemeChoice::Dark, icons::SPARKLES, "settings.dark"),
                        ] {
                            let on = app.lib.settings.theme == choice;
                            if widgets::choice(ui, &pal, widgets::icon_label(glyph, t(key), 15.0, pal.text), on).clicked() {
                                app.lib.settings.theme = choice;
                                changed = true;
                            }
                        }
                    });
                    ui.label(RichText::new(t("settings.colors")).color(pal.muted).size(13.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for accent in Accent::ALL {
                            let swatch = theme::palette(accent, pal.dark);
                            let (rect, response) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::click());
                            let selected = app.lib.settings.accent_for(pal.dark) == accent;
                            ui.painter().circle_filled(rect.center(), 16.0, swatch.accent_soft);
                            ui.painter().circle_filled(rect.center(), 10.0, swatch.accent);
                            if selected || response.hovered() {
                                ui.painter().circle_stroke(rect.center(), 19.0, Stroke::new(2.0, if selected { swatch.accent } else { pal.border }));
                            }
                            let response = response.on_hover_text(t(accent_key(accent)));
                            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::RadioButton, true, t(accent_key(accent))));
                            if response.clicked() {
                                app.lib.settings.set_accent_for(pal.dark, accent);
                                changed = true;
                            }
                        }
                    });
                    ui.label(RichText::new(t("settings.size")).color(pal.muted).size(13.0));
                    let mut zoom = app.lib.settings.zoom;
                    ui.horizontal(|ui| {
                        // Applied when released, so the layout doesn't jump under the slider.
                        let slider = ui.add(egui::Slider::new(&mut zoom, 0.8..=1.6).step_by(0.05).custom_formatter(|v, _| format!("{:.0}%", v * 100.0)).custom_parser(|s| s.trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0)));
                        if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                            app.lib.settings.zoom = zoom;
                            changed = true;
                        }
                        if ui.button(t("act.reset")).clicked() {
                            app.lib.settings.zoom = 1.0;
                            changed = true;
                        }
                    });
                    ui.label(RichText::new(t("settings.card_text")).color(pal.muted).size(13.0));
                    ui.horizontal_wrapped(|ui| {
                        for (choice, key) in [(CardText::Smaller, "card_text.smaller"), (CardText::Normal, "card_text.normal"), (CardText::Larger, "card_text.larger")] {
                            let on = app.lib.settings.card_text == choice;
                            if widgets::choice(ui, &pal, RichText::new(t(key)).color(pal.text).size(15.0), on).clicked() {
                                app.lib.settings.card_text = choice;
                                changed = true;
                            }
                        }
                    });
                    // A sample, so the effect is visible right here.
                    Frame::new().fill(pal.front).stroke(Stroke::new(1.5, pal.front_edge)).corner_radius(16).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(t("card_text.sample")).color(pal.text).size(super::face::scaled(26.0, app.lib.settings.card_text.scale())));
                        });
                    });
                });

                section(app.rtl, app.pal, ui, t("method.title"), |ui| {
                    method(app, ui, &mut changed);
                });

                section(app.rtl, app.pal, ui, t("settings.study"), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(t("settings.goal"));
                        let label = match app.lib.settings.study_goal {
                            None => t("settings.goal_ask").to_owned(),
                            Some(0) => t("goal.none").to_owned(),
                            Some(n) => tf("goal.cards", &[&n]),
                        };
                        egui::ComboBox::from_id_salt("goal").selected_text(label).show_ui(ui, |ui| {
                            let mut pick = |ui: &mut Ui, value: Option<u32>, text: String| {
                                if ui.selectable_label(app.lib.settings.study_goal == value, text).clicked() {
                                    app.lib.settings.study_goal = value;
                                    changed = true;
                                }
                            };
                            pick(ui, None, t("settings.goal_ask").to_owned());
                            for n in [10u32, 20, 30, 50, 100] {
                                pick(ui, Some(n), tf("goal.cards", &[&n]));
                            }
                            pick(ui, Some(0), t("goal.none").to_owned());
                        });
                    });
                    if app.lib.settings.algorithm == Algorithm::Funki {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(t("settings.repeat_gap"));
                            let mut gap = i32::from(app.lib.settings.repeat_gap.clamp(3, 10));
                            let r = ui.add(egui::Slider::new(&mut gap, 3..=10).suffix(format!(" {}", t("settings.repeat_unit"))).integer());
                            if r.changed() {
                                app.lib.settings.repeat_gap = gap as u8;
                                changed = true;
                            }
                        });
                        ui.add(egui::Label::new(RichText::new(t("settings.repeat_hint")).color(pal.muted).size(12.5)).wrap());
                    }
                    changed |= super::widgets::check(ui, &mut app.lib.settings.autoplay_audio, t("settings.autoplay")).changed();
                    changed |= super::widgets::check(ui, &mut app.lib.settings.shuffle, t("settings.shuffle")).changed();
                    changed |= super::widgets::check(ui, &mut app.lib.settings.hide_front_echo, t("settings.hide_echo")).changed();
                    changed |= super::widgets::check(ui, &mut app.lib.settings.reduce_motion, t("settings.reduce_motion")).changed();
                    ui.add(egui::Label::new(RichText::new(t("settings.keys")).color(pal.muted).size(13.0)).wrap());
                    ui.add(egui::Label::new(RichText::new(t("settings.keys_app")).color(pal.muted).size(13.0)).wrap());
                });

                section(app.rtl, app.pal, ui, t("settings.daily"), |ui| {
                    changed |= super::widgets::check(ui, &mut app.lib.settings.daily.show, t("daily.show")).changed();
                    ui.add(egui::Label::new(RichText::new(t("settings.daily_hint")).color(pal.muted).size(12.5)).wrap());
                    if widgets::ghost(ui, &pal, icons::PENCIL, t("daily.manage")).clicked() {
                        app.dialog = Some(super::dialogs::Dialog::Messages(Box::new(super::daily::Editor::new())));
                    }
                });

                section(app.rtl, app.pal, ui, t("settings.tests"), |ui| {
                    changed |= super::widgets::check(ui, &mut app.lib.settings.test_unlearned, t("settings.test_unlearned")).changed();
                    ui.add(egui::Label::new(RichText::new(t("settings.test_unlearned_hint")).color(pal.muted).size(12.5)).wrap());
                });

                section(app.rtl, app.pal, ui, t("settings.sound"), |ui| {
                    changed |= super::widgets::check(ui, &mut app.lib.settings.sound_effects, t("settings.sfx")).changed();
                    ui.add(egui::Label::new(RichText::new(t("settings.sfx_hint")).color(pal.muted).size(12.5)).wrap());
                    if app.lib.settings.sound_effects {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(t("settings.sfx_volume"));
                            let mut volume = i32::from(app.lib.settings.sound_volume.min(100));
                            if ui.add(egui::Slider::new(&mut volume, 0..=100).suffix(" %").integer()).changed() {
                                app.lib.settings.sound_volume = volume as u8;
                                changed = true;
                            }
                        });
                        if widgets::soft(ui, &pal, icons::VOLUME_2, t("settings.sfx_test")).clicked() {
                            app.effect(funki::core::sfx::Sfx::LevelUp);
                        }
                    }
                });

                section(app.rtl, app.pal, ui, t("settings.graphics"), |ui| {
                    graphics(app, ui);
                });

                section(app.rtl, app.pal, ui, t("settings.data"), |ui| {
                    ui.add(egui::Label::new(RichText::new(app.lib.root().display().to_string()).monospace().size(13.0)).wrap());
                    ui.label(RichText::new(t("settings.data_hint")).color(pal.muted).size(13.0));
                    if widgets::soft(ui, &pal, icons::FOLDER_OPEN, t("settings.open_folder")).clicked() {
                        open_folder(app.lib.root());
                    }
                    if widgets::soft(ui, &pal, icons::WAND_SPARKLES, t("settings.clean")).clicked() {
                        let plan = app.lib.clean_plan(None);
                        app.dialog = Some(super::dialogs::Dialog::Clean { deck: None, plan });
                    }
                });

                section(app.rtl, app.pal, ui, t("data.title"), |ui| {
                    ui.add(egui::Label::new(RichText::new(t("data.backup_hint")).color(pal.muted).size(13.0)).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if widgets::primary(ui, &pal, icons::HARD_DRIVE_DOWNLOAD, t("data.backup")).clicked() {
                            app.begin_backup(ui.ctx());
                        }
                        if widgets::soft(ui, &pal, icons::ARCHIVE_RESTORE, t("data.restore")).clicked() {
                            app.begin_restore(false, None, ui.ctx());
                        }
                        if widgets::soft(ui, &pal, icons::HISTORY, t("data.restore_auto")).clicked() {
                            let files = funki::core::backup::list_snapshots(app.lib.root());
                            app.dialog = Some(super::dialogs::Dialog::Snapshots(files));
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(bold_text(t("data.auto_folder"), 15.0));
                    let folder = app.lib.settings.backup_dir.clone();
                    if folder.is_empty() {
                        ui.label(RichText::new(t("data.auto_off")).color(pal.muted));
                    } else {
                        ui.add(egui::Label::new(RichText::new(&folder).monospace().size(13.0)).wrap());
                    }
                    ui.horizontal_wrapped(|ui| {
                        if widgets::soft(ui, &pal, icons::FOLDER_PLUS, t("data.auto_choose")).clicked() {
                            app.begin_folder(ui.ctx());
                        }
                        if !folder.is_empty() && widgets::ghost(ui, &pal, "", t("data.auto_stop")).clicked() {
                            app.stop_folder();
                        }
                    });
                    ui.add(egui::Label::new(RichText::new(t("data.auto_hint")).color(pal.muted).size(12.5)).wrap());
                    ui.add(egui::Label::new(RichText::new(t("data.auto_note")).color(pal.muted).size(12.5)).wrap());
                    ui.add_space(6.0);
                    if widgets::soft(ui, &pal, icons::ERASER, t("data.unused")).clicked() {
                        let files = app.lib.unused_media();
                        if files.is_empty() {
                            app.say(t("data.unused_none"), ui.ctx());
                        } else {
                            app.dialog = Some(super::dialogs::Dialog::UnusedMedia(files));
                        }
                    }
                    if widgets::danger(ui, &pal, icons::TRASH_2, t("data.erase")).clicked() {
                        app.dialog = Some(super::dialogs::Dialog::EraseAll { first_run: false });
                    }
                });

                section(app.rtl, app.pal, ui, t("settings.about"), |ui| {
                    ui.label(bold_text(format!("Funki {}", env!("CARGO_PKG_VERSION")), 16.0));
                    ui.label(RichText::new(t("settings.tagline")).color(pal.muted).size(13.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tf("side.credit", &[&"MDO"])).color(pal.muted).size(12.5));
                        ui.label(RichText::new(t("side.support")).color(pal.muted).size(12.5));
                        ui.hyperlink_to(RichText::new(t("side.github")).size(12.5), REPO_URL);
                    });
                    ui.label(RichText::new(tf("settings.copyright", &[&"MDO"])).color(pal.muted).size(12.5));
                    ui.add(egui::Label::new(RichText::new(t("settings.trademarks")).color(pal.muted).size(12.5)).wrap());
                    ui.label(RichText::new(tf("settings.licenses", &[&"Inter, Nunito, Vazirmatn, Lucide"])).color(pal.muted).size(12.5));
                });
                ui.add_space(24.0);
            });
        });
    });
    if changed {
        app.lib.mark_settings();
        app.save_now();
    }
}

/// Ways of drawing the window, as `(name used by the launcher, label)`. Brand names stay as they are.
#[cfg(windows)]
const MODES: &[(&str, &str)] = &[
    ("wgpu", "Standard (DirectX 12)"),
    ("wgpu-visual", "Smooth resizing (DirectX 12 + DirectComposition)"),
    ("glow", "OpenGL"),
    ("wgpu-software", "Software"),
    ("wgpu-vulkan", "Vulkan"),
];
#[cfg(not(windows))]
const MODES: &[(&str, &str)] = &[("wgpu", "Standard (GPU)"), ("glow", "OpenGL"), ("wgpu-software", "Software")];

/// Which way of drawing the window to use next time. The launcher reads `renderer.txt` at start-up
/// and falls back by itself if the choice does not work, so a bad pick cannot lock anyone out.
fn graphics(app: &mut App, ui: &mut egui::Ui) {
    let pal = app.pal;
    let running = std::env::var("FUNKI_WORKER").unwrap_or_else(|_| "wgpu".to_owned());
    let path = app.lib.root().join("renderer").with_extension("txt");
    let id = egui::Id::unique("graphics-choice");
    let mut chosen: String = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| std::fs::read_to_string(&path).map(|s| s.trim().to_owned()).unwrap_or_else(|_| running.clone()));
    if !MODES.iter().any(|m| m.0 == chosen) {
        chosen = running.clone();
    }
    let label = |name: &str| -> String { MODES.iter().find(|m| m.0 == name).map_or_else(|| name.to_owned(), |m| m.1.to_owned()) };
    ui.add(egui::Label::new(RichText::new(t("settings.graphics_hint")).color(pal.muted).size(13.0)).wrap());
    let before = chosen.clone();
    egui::ComboBox::from_id_salt("graphics-mode").selected_text(label(&chosen)).width(ui.available_width().min(380.0)).show_ui(ui, |ui| {
        for (name, text) in MODES {
            ui.selectable_value(&mut chosen, (*name).to_owned(), *text);
        }
    });
    if chosen != before {
        // A failed write only means the choice is not remembered; the app keeps working.
        let _ = std::fs::write(&path, &chosen);
        ui.data_mut(|d| d.insert_temp(id, chosen.clone()));
    }
    ui.label(RichText::new(tf("settings.graphics_now", &[&label(&running)])).color(pal.muted).size(12.5));
    if chosen != running {
        ui.add(egui::Label::new(widgets::note(icons::INFO, t("settings.graphics_restart"), 13.0, pal.accent_text)).wrap());
    }
}
