//! Settings: appearance (theme + soft colour scheme + size), language, studying, audio, fonts,
//! keyboard shortcuts, data folder, about.

use super::widgets::{block, button, button_ex, page_title, section, Kind};
use super::{Dialog, FunkiApp};
use crate::i18n::{self, tr, trf, trl, Lang};
use crate::settings::{PaletteId, ThemeMode};
use crate::theme::{self, Palette};
use eframe::egui::{self, vec2, RichText, Sense, Ui};

impl FunkiApp {
    pub(super) fn settings_ui(&mut self, ui: &mut Ui) {
        let p = theme::pal(ui.ctx());
        page_title(ui, &p, &tr("Settings"), &trl("Everything is saved automatically."));
        ui.add_space(12.0);

        egui::ScrollArea::vertical().id_salt("settings_scroll").auto_shrink([false, false]).show(ui, |ui| {
            section(ui, &p, &tr("Appearance"), |ui| {
                ui.label(RichText::new(tr("Theme")).color(p.text_dim));
                ui.horizontal_wrapped(|ui| {
                    for (mode, label) in [(ThemeMode::System, "System"), (ThemeMode::Light, "Light"), (ThemeMode::Dark, "Dark")] {
                        let kind = if self.settings.theme == mode { Kind::Primary } else { Kind::Secondary };
                        if button(ui, &p, kind, &tr(label)).clicked() {
                            self.settings.theme = mode;
                            theme::install(ui.ctx(), mode, self.settings.palette);
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(tr("Color scheme")).color(p.text_dim));
                ui.horizontal_wrapped(|ui| {
                    for id in PaletteId::ALL {
                        let swatch = Palette::new(p.dark, id).accent;
                        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        ui.painter().circle_filled(rect.center(), 7.0, swatch);
                        let kind = if self.settings.palette == id { Kind::Primary } else { Kind::Secondary };
                        if button(ui, &p, kind, &tr(id.label())).clicked() {
                            self.settings.palette = id;
                            theme::install(ui.ctx(), self.settings.theme, id);
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label(RichText::new(tr("Interface size")).color(p.text_dim));
                ui.horizontal_wrapped(|ui| {
                    for (scale, label) in [(0.9, "90%"), (1.0, "100%"), (1.15, "115%"), (1.3, "130%"), (1.5, "150%")] {
                        let selected = (self.settings.ui_scale - scale).abs() < 0.01;
                        let kind = if selected { Kind::Primary } else { Kind::Secondary };
                        if button(ui, &p, kind, label).clicked() {
                            self.settings.ui_scale = scale;
                        }
                    }
                });
            });

            section(ui, &p, &tr("Language"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    let auto = self.settings.language.is_none();
                    if button(ui, &p, if auto { Kind::Primary } else { Kind::Secondary }, &tr("Automatic")).clicked() {
                        self.settings.language = None;
                        i18n::set_lang(i18n::detect_system());
                    }
                    for lang in Lang::ALL {
                        let selected = self.settings.language == Some(lang);
                        let name = i18n::visual(lang.native_name().to_string());
                        if button(ui, &p, if selected { Kind::Primary } else { Kind::Secondary }, &name).clicked() {
                            self.settings.language = Some(lang);
                            i18n::set_lang(lang);
                        }
                    }
                });
                ui.add_space(4.0);
                block(ui, &trl("Persian text is joined and ordered correctly everywhere it is shown. While typing it you see plain letters; use the preview under the editor or the reading view in notes."), 12.5, p.text_dim, false);
            });

            section(ui, &p, &tr("Studying"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::DragValue::new(&mut self.settings.new_per_day).range(0..=1000).speed(1));
                    ui.label(RichText::new(tr("new cards per day, per deck")).color(p.text_dim));
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr("Repeat returns after")).color(p.text_dim));
                    ui.add(egui::DragValue::new(&mut self.settings.repeat_gap).range(1..=100).speed(0.2));
                    ui.label(RichText::new(tr("other cards")).color(p.text_dim));
                });
                ui.add_space(4.0);
                ui.checkbox(&mut self.settings.shuffle, tr("Shuffle cards in each session"));
                ui.checkbox(&mut self.settings.import_keep_progress, tr("Keep review progress when importing Anki packages"));
                ui.checkbox(&mut self.settings.autoplay_audio, tr("Play sounds automatically"));
                if !self.audio.is_available() {
                    block(ui, &trl("No audio output device was found, so sounds cannot be played."), 12.5, p.warn, false);
                }
            });

            section(ui, &p, &tr("Keyboard shortcuts"), |ui| {
                for (keys, what) in [
                    ("Space / Enter", "Study: flip the card"),
                    ("P", "Study: pass"),
                    ("R", "Study: repeat (card returns after the next cards)"),
                    ("Z", "Study: undo the last answer"),
                    ("F", "Study: fullscreen"),
                    ("Esc", "Study: leave the session"),
                    ("Ctrl+N", "New deck, new card inside a deck, or new note in Notes"),
                    ("Ctrl+O", "Import decks"),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.add_sized([110.0, 20.0], egui::Label::new(RichText::new(keys).monospace().color(p.text)));
                        ui.label(RichText::new(tr(what)).color(p.text_dim));
                    });
                }
            });

            section(ui, &p, &tr("Fonts"), |ui| match &self.fonts_loaded {
                None => {
                    ui.label(RichText::new(tr("Looking for fonts installed on this computer…")).color(p.text_dim));
                }
                Some(list) if list.is_empty() => {
                    block(ui, &trl("No extra system fonts were found. Persian, Chinese, Japanese, Korean, Thai or Indic text may show as boxes."), 13.5, p.warn, false);
                    ui.label(RichText::new("Ubuntu: sudo apt install fonts-noto-cjk fonts-noto-core fonts-dejavu-core").color(p.text_dim).monospace());
                }
                Some(list) => {
                    block(ui, &trf("Fallback fonts in use: {list}", &[("list", list.join(", "))]), 13.5, p.text_dim, false);
                }
            });

            section(ui, &p, &tr("Your data"), |ui| {
                let path = self.store.root().display().to_string();
                ui.label(RichText::new(&path).monospace().size(13.0).color(p.text_dim));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, &p, Kind::Secondary, &tr("Copy folder path")).clicked() {
                        ui.ctx().copy_text(path.clone());
                    }
                    if button_ex(ui, &p, Kind::Danger, &tr("Reset settings…"), true, 0.0).clicked() {
                        self.dialog = Some(Dialog::ResetSettings);
                    }
                });
                ui.add_space(4.0);
                block(ui, &trl("Decks, notes, statistics and media live in this folder as plain files, so they are easy to back up."), 12.5, p.text_dim, false);
            });

            section(ui, &p, &tr("About"), |ui| {
                ui.label(RichText::new(format!("Funki {}", env!("CARGO_PKG_VERSION"))).strong().color(p.text));
                block(ui, &trl("A Rust-native flashcard app with a separate notes area."), 14.0, p.text_dim, false);
            });
        });
        self.settings.sanitize();
    }
}
