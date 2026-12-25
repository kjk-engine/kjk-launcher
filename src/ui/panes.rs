//! The full-pane views of the Mods tab (section 6.3 of the plan): the
//! Library and the profile's History. Each one replaces the list with a
//! 52-pixel header that starts with `← Mod list`. Escape also returns to
//! the list.

use super::ask::{Elsewhere, Held};
use super::inspector::{back_button, pad_to};
use super::*;
use crate::activity;
use crate::adding::{self, game_name};
use crate::mod_list::Layout;
use crate::service::names::quoted;
use crate::service::view::{actor_name, count, HistoryLine, Library, LibraryEntry, View};
use crate::service::{Edit, Query};
use serde_json::{json, Value};

/// The command that adds the mod `path`, a library key or a folder, at the
/// place in the load order that kjk suggests.
fn add_command(path: Value) -> Value {
    json!({ "cmd": "add", "path": path, "at": "suggested" })
}

/// The revision that `reply`, the answer to an add, made. It is `None` when
/// the profile had the mod already.
fn added_in(reply: &Value) -> Option<u64> {
    let changed = reply.get("changed").and_then(Value::as_bool);
    (reply.get("rev").and_then(Value::as_u64)).filter(|_| changed != Some(false))
}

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
    shown: LibraryRows,
    /// The key of the mod whose button the player pressed last with the
    /// keyboard or a controller.
    pressed: Option<String>,
}

/// The library mods that the filter keeps. The launcher works them out again
/// only when the library, the filter or the search changes, because a
/// library can have thousands of mods.
#[derive(Default)]
struct LibraryRows {
    library: Arc<Library>,
    unused: bool,
    search: String,
    /// The places of the kept mods in `library`.
    rows: Vec<usize>,
    /// The size of the whole library.
    bytes: u64,
}

impl LibraryRows {
    fn new(library: Arc<Library>, unused: bool, search: &str) -> LibraryRows {
        let words = search.trim().to_lowercase();
        let kept = |entry: &LibraryEntry| {
            (!unused || entry.used_by.is_empty())
                && (words.is_empty()
                    || entry.name().to_lowercase().contains(&words)
                    || entry.id.contains(&words))
        };
        LibraryRows {
            rows: (library.iter().enumerate())
                .filter(|(_, entry)| kept(entry))
                .map(|(at, _)| at)
                .collect(),
            bytes: library.iter().map(|entry| entry.bytes).sum(),
            unused,
            search: search.to_string(),
            library,
        }
    }

    fn fits(&self, library: &Arc<Library>, unused: bool, search: &str) -> bool {
        Arc::ptr_eq(&self.library, library) && self.unused == unused && self.search == search
    }
}

/// What a Library row offers.
#[derive(Clone, Debug, PartialEq)]
enum RowAction {
    InProfile,
    Add,
    AddToOther(String),
    /// Nothing, because no profile takes a mod for that game.
    Nothing,
}

/// The action of a library mod for the profile that `layout` shows.
fn row_action(entry: &LibraryEntry, layout: &Layout) -> RowAction {
    match entry.game.as_deref() {
        _ if layout.library.contains(&entry.key()) => RowAction::InProfile,
        Some(game) if !adding::has_profiles(game) => RowAction::Nothing,
        Some(game) if game != layout.listing.game => RowAction::AddToOther(game.to_string()),
        _ => RowAction::Add,
    }
}

/// The names of the profiles that use a library mod.
fn profile_names(entry: &LibraryEntry, view: &View) -> String {
    if entry.used_by.is_empty() {
        return "Unused".into();
    }
    let names: Vec<&str> = (entry.used_by.iter())
        .map(|slug| view.profile_name(slug).unwrap_or(slug))
        .collect();
    names.join(", ")
}

impl Ready {
    pub(super) fn open_pane(&mut self, pane: Pane) {
        self.nav.opens_view();
        self.mods.pane = Some(pane);
        self.open_tab(Tab::Mods);
    }

    /// Returns from the open full-pane view to the list.
    pub(super) fn close_pane(&mut self) {
        self.nav.closes_view(None);
        self.mods.pane = None;
    }

    /// The open full-pane view.
    pub(super) fn full_pane(&mut self, ui: &mut egui::Ui, pane: Pane, layout: &Layout) {
        match pane {
            Pane::Library => self.library_pane(ui, layout),
            Pane::History => self.history_pane(ui, layout),
        }
    }

    fn library_pane(&mut self, ui: &mut egui::Ui, layout: &Layout) {
        let library = self.service.view().library.clone();
        let mods = &mut self.mods.library;
        if !(mods.shown).fits(&library, mods.unused, &mods.search) {
            mods.shown = LibraryRows::new(library.clone(), mods.unused, &mods.search);
        }
        let meta = format!(
            "{} · {}",
            count(library.len(), "mod"),
            size(mods.shown.bytes)
        );
        let mut back = false;
        pane_header(ui, "Library", &meta, &mut back, |ui| {
            let chosen = widgets::segmented(
                ui,
                Some(self.mods.library.unused),
                &[(false, "All"), (true, "Unused")],
            );
            if let Some(unused) = chosen {
                self.mods.library.unused = unused;
            }
            let focus = std::mem::take(&mut self.mods.focus_search);
            let words = &mut self.mods.library.search;
            let (id, width) = (library_search_id(), theme::SEARCH_WIDTH);
            widgets::search_field(ui, id, width, "Search library", words, focus);
        });
        if back {
            self.close_pane();
            return;
        }
        // A second press before the service answered would add the mod twice.
        let idle = !self.service.editing() && !self.adding();
        let view = self.service.view();
        let rows = &self.mods.library.shown.rows;
        let mut pressed = self.mods.library.pressed.clone();
        let mut picked: Option<(String, RowAction)> = None;
        let mut delete: Option<LibraryEntry> = None;
        let (scroll, pads) = (self.pending_scroll_delta, self.show_pad_ui());
        pad_to(ui, 0.0, |ui| {
            if rows.is_empty() {
                let shown = &self.mods.library.shown;
                widgets::muted(ui, no_rows(library.len(), shown.unused, &shown.search));
                return;
            }
            let widths = [0.0, 80.0, 70.0, 150.0];
            table_row(ui, true, |ui| {
                for (words, width) in ["Mod", "Game", "Size", "Profiles"].iter().zip(widths) {
                    cell(ui, words, Text::Label, theme::INK_FAINT, width);
                }
            });
            let list = table_rows(ui, "library", rows.len(), scroll, |ui, at| {
                let entry = &library[rows[at]];
                cell(ui, entry.name(), Text::Body, theme::INK, widths[0]);
                let facts = [
                    entry
                        .game
                        .as_deref()
                        .map(game_name)
                        .unwrap_or_default()
                        .to_string(),
                    size(entry.bytes),
                    profile_names(entry, view),
                ];
                for (words, width) in facts.iter().zip(&widths[1..]) {
                    cell(ui, words, Text::Label, theme::INK_FAINT, *width);
                }
                widgets::at_end(ui, egui::Align::Center, |ui| {
                    ui.spacing_mut().item_spacing.x = theme::SPACE_2;
                    let action = row_action(entry, layout);
                    let words = match &action {
                        RowAction::InProfile => {
                            let words = widgets::text("In profile", Text::Label, theme::INK_FAINT);
                            ui.label(words);
                            None
                        }
                        RowAction::Nothing => None,
                        RowAction::Add => Some("Add mod".to_string()),
                        RowAction::AddToOther(game) => Some(format!("Add to {}", game_name(game))),
                    };
                    if let Some(words) = words {
                        // The pressed button keeps the focus while kjk adds
                        // the mod.
                        let works = idle || pressed.as_deref() == Some(&*entry.key());
                        let button =
                            ui.add_enabled_ui(works, |ui| widgets::compact_button(ui, &words));
                        if button.inner.clicked() && idle {
                            pressed = button.inner.has_focus().then(|| entry.key());
                            picked = Some((entry.key(), action));
                        }
                    }
                    if entry.used_by.is_empty()
                        && widgets::text_button(ui, "Delete from disk").clicked()
                    {
                        delete = Some(entry.clone());
                    }
                });
            });
            // The row of an added mod has no button any more.
            if pads {
                self.nav.keep_in_view(ui.ctx(), list);
            }
        });
        self.mods.library.pressed = pressed;
        if let Some((key, action)) = picked {
            match action {
                RowAction::Add => {
                    let edit = Edit::Commands(vec![add_command(json!(key))]);
                    self.edit_mods(edit, Box::new(|_| {}));
                }
                RowAction::AddToOther(game) => {
                    self.add_to_active(Elsewhere { game, undo: None }, json!(key));
                }
                RowAction::InProfile | RowAction::Nothing => {}
            }
        }
        if let Some(entry) = delete {
            self.mods.delete = Some(entry);
        }
    }

    /// Adds the mod `path`, a library key or a folder, to the active profile
    /// of a game.
    pub(super) fn add_to_active(&mut self, to: Elsewhere, path: Value) {
        let profile = self.service.view().active(&to.game).map(str::to_string);
        let profiles: Vec<String> = profile.iter().cloned().collect();
        let held = Held::AddElsewhere {
            to,
            profile,
            command: add_command(path),
        };
        self.change(&profiles, held);
    }

    /// The answer of an add from Library or from Create to a profile that
    /// Mods does not show.
    pub(super) fn library_answers(&mut self) {
        if (self.mods.sheet.as_ref()).is_some_and(add_sheet::Sheet::adding) {
            return;
        }
        if self.mods.added_elsewhere.is_none() {
            return;
        }
        let Some(answer) = self.service.take_answer(Query::Add) else {
            return;
        };
        let Some(Elsewhere { game, undo }) = self.mods.added_elsewhere.take() else {
            return;
        };
        let line = self.service.view().game(&game);
        let profile = quoted((line.and_then(|l| l.name.as_deref())).unwrap_or(game_name(&game)));
        self.notice = Some(match (answer, undo) {
            (Err(refusal), _) => Notice::Error(refusal.sentence()),
            (Ok(_), None) => Notice::Info(format!(
                "Added the mod to {profile}, the active profile of {}.",
                game_name(&game)
            )),
            (Ok(reply), Some(name)) => match added_in(&reply) {
                Some(made) => Notice::Undo {
                    words: format!("Added {} to {profile}.", quoted(&name)),
                    made,
                },
                None => Notice::Info(format!("{profile} has {} already.", quoted(&name))),
            },
        });
    }

    /// The question before a library mod is deleted from disk.
    pub(super) fn delete_dialog(&mut self, ctx: &egui::Context) {
        let Some(entry) = &self.mods.delete else {
            return;
        };
        let (mut yes, mut cancel) = (false, false);
        let name = quoted(entry.name());
        let title = format!("Delete {name} from disk?");
        let which = match entry.version() {
            Some(version) => format!("{name}, version {},", quoted(version)),
            None => name,
        };
        let escape = dialogs::dialog(ctx, &title, |ui, first| {
            let words = [
                format!(
                    "kjk deletes the files of {which} from the library. That frees {}.",
                    size(entry.bytes)
                ),
                "No profile uses this mod now. Older revisions of profiles that used it will not be able to load it after you delete it.".into(),
                "Undo cannot bring deleted files back.".into(),
            ];
            for line in words {
                widgets::wrapped(ui, line, Text::Body, theme::INK);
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

    fn history_pane(&mut self, ui: &mut egui::Ui, layout: &Layout) {
        let listing = &layout.listing;
        let mut back = false;
        pane_header(ui, "Profile history", &listing.name, &mut back, |_| {});
        if back {
            self.close_pane();
            return;
        }
        let can_undo = self.service.can_undo();
        let view = self.service.view();
        let lines: Vec<&HistoryLine> = (view.history.iter())
            .filter(|line| line.touches(&listing.profile))
            .collect();
        let mut restore = None;
        let scroll = self.pending_scroll_delta;
        pad_to(ui, 0.0, |ui| {
            if lines.is_empty() {
                widgets::muted(ui, "No changes to this profile yet.");
                return;
            }
            table_rows(ui, "history", lines.len(), scroll, |ui, at| {
                let line = lines[at];
                cell(
                    ui,
                    &line.rev.to_string(),
                    Text::Mono,
                    theme::INK_FAINT,
                    36.0,
                );
                let when = chrono::DateTime::from_timestamp(line.time as i64, 0)
                    .map(|at| at.with_timezone(&chrono::Local))
                    .map(|at| at.format("%-d %b %H:%M").to_string())
                    .unwrap_or_default();
                cell(ui, &when, Text::Label, theme::INK_FAINT, 96.0);
                let color = if line.ai { theme::AI } else { theme::INK_MUTED };
                cell(ui, actor_name(&line.actor), Text::Label, color, 110.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if line.rev < view.rev {
                        let button = ui
                            .add_enabled_ui(can_undo, |ui| widgets::compact_button(ui, "Restore"))
                            .inner
                            .tip(format!(
                                "Restores the profiles of both games to revision {}. You can undo the restore.",
                                line.rev
                            ));
                        if button.clicked() {
                            restore = Some(line.rev);
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let words = widgets::text(line.summary(), Text::Body, theme::INK);
                        ui.add(egui::Label::new(words).truncate());
                    });
                });
            });
        });
        if let Some(rev) = restore {
            let plan = activity::restore_plan(&view.history, rev, &listing.profile);
            let title = format!("Restore revision {rev}?");
            self.restore(plan, &title, "Restore".into(), Vec::new());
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
        *back = back_button(ui);
        ui.label(widgets::text(title, Text::Heading, theme::INK));
        ui.label(widgets::text(meta, Text::Label, theme::INK_FAINT));
        widgets::at_end(ui, egui::Align::Center, right);
    });
}

/// The id of the Library's search field.
pub(super) fn library_search_id() -> egui::Id {
    egui::Id::unique("library search")
}

/// Why the Library shows no row: the library has `total` mods, and the page
/// shows the `unused` ones or all, with the words `search`.
fn no_rows(total: usize, unused: bool, search: &str) -> &'static str {
    match (total, search.trim().is_empty()) {
        (0, _) => "The library is empty. Mods that you add are kept here.",
        (_, true) if unused => "Every mod in the library is in a profile.",
        (_, true) => "No mod in the library matches this filter.",
        (_, false) if unused => "No unused mod in the library matches the search.",
        (_, false) => "No mod in the library matches the search.",
    }
}

/// The rows of a table in the room that is left. It draws only the rows in
/// view. `scroll` is how far the right stick scrolls it in this frame.
/// `add` draws the row at a place. The table reaches the right edge of
/// the window, so that its scroll bar does not cover the ends of the rows.
/// Returns where the rows are.
fn table_rows(
    ui: &mut egui::Ui,
    id: &str,
    total: usize,
    scroll: f32,
    mut add: impl FnMut(&mut egui::Ui, usize),
) -> egui::Rect {
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show_rows(ui, theme::ROW, total, |ui, range| {
            nav::apply_scroll(ui, scroll);
            for at in range {
                table_row(ui, false, |ui| add(ui, at));
            }
        })
        .inner_rect
}

/// A table row, `ROW` high, with a hairline below it. It ends `SPACE_4`
/// before the right edge.
fn table_row(ui: &mut egui::Ui, head: bool, add: impl FnOnce(&mut egui::Ui)) {
    let height = if head { theme::COMPACT } else { theme::ROW };
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width() - theme::SPACE_4, height),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_list::Filter;
    use crate::service::view::{Listing, ModRow};
    use std::collections::BTreeSet;

    fn entry(id: &str, game: Option<&str>, used: bool) -> LibraryEntry {
        LibraryEntry {
            id: id.into(),
            version: "1.0".into(),
            game: game.map(str::to_string),
            bytes: 10,
            used_by: (used.then(|| "restored".to_string())).into_iter().collect(),
            untrusted_metadata: json!({ "name": format!("{id} Mod") }),
            ..LibraryEntry::default()
        }
    }

    #[test]
    fn the_library_shows_what_the_filter_and_the_search_keep() {
        let library = Arc::new(Library::new(vec![
            entry("robes", None, true),
            entry("music", None, false),
            entry("textures", None, false),
        ]));
        let cases: [(bool, &str, &[usize]); 5] = [
            (false, "", &[0, 1, 2]),
            (true, "", &[1, 2]),
            (false, " ROBES mod ", &[0]),
            (true, "robes", &[]),
            (true, "music", &[1]),
        ];
        for (unused, search, rows) in cases {
            let shown = LibraryRows::new(library.clone(), unused, search);
            assert_eq!(shown.rows, rows, "{unused} {search:?}");
            assert_eq!(shown.bytes, 30);
        }
    }

    #[test]
    fn a_library_without_rows_says_why() {
        let cases = [
            (
                0,
                false,
                "",
                "The library is empty. Mods that you add are kept here.",
            ),
            (
                0,
                true,
                "robes",
                "The library is empty. Mods that you add are kept here.",
            ),
            (5, true, " ", "Every mod in the library is in a profile."),
            (
                5,
                true,
                "robes",
                "No unused mod in the library matches the search.",
            ),
            (
                5,
                false,
                "robes",
                "No mod in the library matches the search.",
            ),
        ];
        for (total, unused, search, words) in cases {
            assert_eq!(no_rows(total, unused, search), words);
        }
    }

    #[test]
    fn the_library_rows_stay_until_the_library_or_the_filter_changes() {
        let library = Arc::new(Library::new(vec![entry("robes", None, true)]));
        let shown = LibraryRows::new(library.clone(), false, "rob");
        assert!(shown.fits(&library, false, "rob"));
        assert!(!shown.fits(&library, true, "rob"));
        assert!(!shown.fits(&library, false, "robe"));
        let new = Arc::new(Library::new(library.to_vec()));
        assert!(!shown.fits(&new, false, "rob"));
    }

    #[test]
    fn a_library_mod_goes_to_the_profile_of_its_own_game() {
        let row = ModRow {
            name: "robes".into(),
            library: Some("robes@1.0".into()),
            ..ModRow::default()
        };
        let listing = Listing {
            game: "k1".into(),
            mods: vec![row],
            ..Listing::default()
        };
        let none = BTreeSet::new();
        let layout = Layout::new(
            Arc::new(listing),
            &Filter::default(),
            &none,
            Default::default(),
        );
        let cases = [
            (entry("robes", Some("k1"), true), RowAction::InProfile),
            (entry("music", Some("k1"), false), RowAction::Add),
            (entry("music", None, false), RowAction::Add),
            (
                entry("tslrcm", Some("tsl"), false),
                RowAction::AddToOther("tsl".into()),
            ),
        ];
        for (entry, expected) in cases {
            assert_eq!(row_action(&entry, &layout), expected, "{}", entry.id);
        }
    }
}
