//! The full-pane views of the Mods tab (section 6.3 of the plan): the
//! Library and the profile's History. Each one replaces the list with a
//! 52-pixel header that starts with `← Mod list`. Escape also returns to
//! the list.

use super::inspector::pad;
use super::*;
use crate::adding::game_name;
use crate::service::view::{count, HistoryLine, LibraryEntry, Listing};
use crate::service::{Edit, Query};
use serde_json::json;

/// The height of a full-pane view's header.
const PANE_HEADER: f32 = 52.0;

/// A full-pane view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pane {
    Library,
    History,
}

/// The Library's filter and search.
#[derive(Default)]
pub(super) struct LibraryView {
    pub(super) unused: bool,
    pub(super) search: String,
}

/// What a Library row offers.
#[derive(Clone, Debug, PartialEq)]
enum RowAction {
    InProfile,
    Add,
    AddToOther(String),
}

/// The action of a library mod for the profile `listing`.
fn row_action(entry: &LibraryEntry, listing: &Listing) -> RowAction {
    let in_profile =
        (listing.mods.iter()).any(|row| row.library.as_deref() == Some(entry.key().as_str()));
    match entry.game.as_deref() {
        _ if in_profile => RowAction::InProfile,
        Some(game) if game != listing.game => RowAction::AddToOther(game.to_string()),
        _ => RowAction::Add,
    }
}

impl Ready {
    pub(super) fn open_pane(&mut self, pane: Pane) {
        self.mods.pane = Some(pane);
        self.tab = Tab::Mods;
    }

    /// The open full-pane view.
    pub(super) fn full_pane(&mut self, ui: &mut egui::Ui, pane: Pane, listing: &Listing) {
        match pane {
            Pane::Library => self.library_pane(ui, listing),
            Pane::History => self.history_pane(ui, listing),
        }
    }

    fn library_pane(&mut self, ui: &mut egui::Ui, listing: &Listing) {
        let library = self.service.view().library.clone();
        let bytes: u64 = library.iter().map(|e| e.bytes).sum();
        let meta = format!("{} · {}", count(library.len(), "mod"), size(bytes));
        let mut back = false;
        pane_header(ui, "Library", &meta, &mut back, |ui| {
            let search = egui::TextEdit::singleline(&mut self.mods.library.search)
                .font(theme::font(Text::Label))
                .hint_text(widgets::text(
                    "Search library",
                    Text::Label,
                    theme::INK_FAINT,
                ))
                .desired_width(180.0);
            ui.add(search);
            let chosen = widgets::segmented(
                ui,
                Some(self.mods.library.unused),
                &[(false, "All"), (true, "Unused")],
            );
            if let Some(unused) = chosen {
                self.mods.library.unused = unused;
            }
        });
        if back {
            self.mods.pane = None;
            return;
        }
        let words = self.mods.library.search.to_lowercase();
        let rows: Vec<&LibraryEntry> = (library.iter())
            .filter(|e| !self.mods.library.unused || e.used_by.is_empty())
            .filter(|e| {
                words.is_empty()
                    || e.name().to_lowercase().contains(&words)
                    || e.id.contains(&words)
            })
            .collect();
        let view = self.service.view();
        let profile_names = |entry: &LibraryEntry| -> String {
            if entry.used_by.is_empty() {
                return "Unused".into();
            }
            (entry.used_by.iter())
                .map(|slug| view.profile_name(slug).unwrap_or(slug).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut picked: Option<(LibraryEntry, RowAction)> = None;
        let mut delete: Option<LibraryEntry> = None;
        egui::ScrollArea::vertical()
            .id_salt("library")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                pad(ui, |ui| {
                    if rows.is_empty() {
                        let words = if library.is_empty() {
                            "The library is empty. Mods that you add are kept here."
                        } else {
                            "No mod in the library matches."
                        };
                        widgets::muted(ui, words);
                        return;
                    }
                    let widths = [0.0, 80.0, 70.0, 150.0];
                    table_row(ui, true, |ui| {
                        for (words, width) in ["Mod", "Game", "Size", "Profiles"].iter().zip(widths)
                        {
                            cell(ui, words, Text::Label, theme::INK_FAINT, width);
                        }
                    });
                    for entry in rows {
                        let action = row_action(entry, listing);
                        table_row(ui, false, |ui| {
                            cell(ui, entry.name(), Text::Body, theme::INK, widths[0]);
                            let game = entry.game.as_deref().map_or("Both", game_name);
                            cell(ui, game, Text::Label, theme::INK_FAINT, widths[1]);
                            cell(
                                ui,
                                &size(entry.bytes),
                                Text::Label,
                                theme::INK_FAINT,
                                widths[2],
                            );
                            cell(
                                ui,
                                &profile_names(entry),
                                Text::Label,
                                theme::INK_FAINT,
                                widths[3],
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = theme::SPACE_2;
                                    if entry.used_by.is_empty()
                                        && widgets::text_button(ui, "Delete from disk").clicked()
                                    {
                                        delete = Some(entry.clone());
                                    }
                                    match &action {
                                        RowAction::InProfile => {
                                            ui.label(widgets::text(
                                                "In profile",
                                                Text::Label,
                                                theme::INK_FAINT,
                                            ));
                                        }
                                        RowAction::Add => {
                                            if widgets::compact_button(ui, "Add mod").clicked() {
                                                picked = Some((entry.clone(), action.clone()));
                                            }
                                        }
                                        RowAction::AddToOther(game) => {
                                            let words = format!("Add to {}", game_name(game));
                                            if widgets::compact_button(ui, &words).clicked() {
                                                picked = Some((entry.clone(), action.clone()));
                                            }
                                        }
                                    }
                                },
                            );
                        });
                    }
                });
            });
        if let Some((entry, action)) = picked {
            let command = json!({ "cmd": "add", "path": entry.key(), "at": "suggested" });
            match action {
                RowAction::Add => self.edit_mods(Edit::Commands(vec![command]), Box::new(|_| {})),
                RowAction::AddToOther(game) => {
                    let target = json!({ "game": game });
                    self.service
                        .apply_query(Query::Add, target, vec![command], false);
                    self.mods.added_elsewhere = Some(game);
                }
                RowAction::InProfile => {}
            }
        }
        if let Some(entry) = delete {
            self.mods.delete = Some(entry);
        }
    }

    /// The answer of an add to the other game's profile from the Library.
    pub(super) fn library_answers(&mut self) {
        if self.mods.sheet.is_some() {
            return;
        }
        let Some(game) = self.mods.added_elsewhere.clone() else {
            return;
        };
        let Some(answer) = self.service.take_answer(Query::Add) else {
            return;
        };
        self.mods.added_elsewhere = None;
        let name = (self
            .service
            .view()
            .game(&game)
            .and_then(|line| line.name.clone()))
        .unwrap_or_else(|| game_name(&game).to_string());
        self.notice = Some(match answer {
            Ok(_) => Notice::Info(format!(
                "Added the mod to {name}, the {} profile.",
                game_name(&game)
            )),
            Err(refusal) => Notice::Error(refusal.message),
        });
    }

    /// The question before a library mod is deleted from disk.
    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(entry) = &self.mods.delete else {
            return;
        };
        let (mut yes, mut cancel) = (false, false);
        let title = format!("Delete {} from disk?", entry.name());
        let escape = dialogs::dialog(ctx, &title, |ui, first| {
            let words = [
                format!(
                    "kjk deletes the files of {} {} from the library. That frees {}.",
                    entry.name(),
                    entry.version,
                    size(entry.bytes)
                ),
                "No profile uses this mod now. An older revision of a profile that used it cannot load it after the delete.".into(),
                "Undo cannot bring deleted files back.".into(),
            ];
            for line in words {
                ui.add(egui::Label::new(widgets::text(line, Text::Body, theme::INK)).wrap());
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                yes = dialogs::main_button(ui, "Delete from disk", first).clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.mods.delete = None;
        } else if yes {
            if let Some(entry) = self.mods.delete.take() {
                let command = json!({ "cmd": "library_delete", "key": entry.key() });
                self.service.edit(Edit::Commands(vec![command]), |_| {});
            }
        }
    }

    fn history_pane(&mut self, ui: &mut egui::Ui, listing: &Listing) {
        let mut back = false;
        pane_header(ui, "History", &listing.name, &mut back, |_| {});
        if back {
            self.mods.pane = None;
            return;
        }
        let lines: Vec<HistoryLine> = (self.service.view().history.iter())
            .filter(|line| line.touches(&listing.profile))
            .cloned()
            .collect();
        let newest = self.service.view().rev;
        let mut restore = None;
        egui::ScrollArea::vertical()
            .id_salt("history")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                pad(ui, |ui| {
                    if lines.is_empty() {
                        widgets::muted(ui, "Nobody changed this profile yet.");
                        return;
                    }
                    for line in &lines {
                        table_row(ui, false, |ui| {
                            cell(ui, &line.rev.to_string(), Text::Mono, theme::INK_FAINT, 36.0);
                            let when = chrono::DateTime::from_timestamp(line.time as i64, 0)
                                .map(|at| at.with_timezone(&chrono::Local).format("%-d %b %H:%M").to_string())
                                .unwrap_or_default();
                            cell(ui, &when, Text::Label, theme::INK_FAINT, 96.0);
                            let color = if line.ai { theme::AI } else { theme::INK_MUTED };
                            cell(ui, crate::activity::actor_words(line), Text::Label, color, 110.0);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if line.rev < newest
                                    && widgets::compact_button(ui, "Restore")
                                        .on_hover_text(format!(
                                            "Puts the profiles back as they were after revision {}. Undo takes the restore back.",
                                            line.rev
                                        ))
                                        .clicked()
                                {
                                    restore = Some(line.rev);
                                }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.add(egui::Label::new(widgets::text(line.summary(), Text::Body, theme::INK)).truncate());
                                });
                            });
                        });
                    }
                });
            });
        if let Some(rev) = restore {
            let command = json!({ "cmd": "restore", "rev": rev });
            self.edit_mods(Edit::Commands(vec![command]), Box::new(|_| {}));
        }
    }
}

/// A full-pane view's header: `← Mod list`, the title, a meta line, and
/// the view's own controls at the right end.
fn pane_header(
    ui: &mut egui::Ui,
    title: &str,
    meta: &str,
    back: &mut bool,
    right: impl FnOnce(&mut egui::Ui),
) {
    mods_list::strip(ui, PANE_HEADER, |ui, _| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_3;
        *back = widgets::ghost_button(ui, "← Mod list", None).clicked();
        ui.label(widgets::text(title, Text::Heading, theme::INK));
        ui.label(widgets::text(meta, Text::Label, theme::INK_FAINT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
}

/// A table row, `ROW` high, with a hairline below it.
fn table_row(ui: &mut egui::Ui, head: bool, add: impl FnOnce(&mut egui::Ui)) {
    let height = if head { theme::COMPACT } else { theme::ROW };
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_3;
            add(ui);
        },
    );
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - theme::HAIRLINE / 2.0,
        egui::Stroke::new(theme::HAIRLINE, theme::LINE),
    );
}

/// A table cell `width` wide, or as wide as the room that the other cells
/// leave when `width` is 0.
fn cell(ui: &mut egui::Ui, words: &str, style: Text, color: egui::Color32, width: f32) {
    let width = if width > 0.0 {
        width
    } else {
        (ui.available_width() - 520.0).max(160.0)
    };
    ui.allocate_ui(egui::vec2(width, ui.available_height()), |ui| {
        ui.set_width(width);
        ui.add(egui::Label::new(widgets::text(words, style, color)).truncate());
    });
}
