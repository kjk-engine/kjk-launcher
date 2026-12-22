//! Adding mods (section 6.4 of the plan): the `Add ▾` menu, the overlay
//! while files drag over the window, and the add sheet. The sheet shows
//! what kjk found in each file before anything changes. It steps through
//! several files one at a time and adds every accepted file as one
//! revision at the end.

use super::inspector::{body, radio, section_label};
use super::*;
use crate::adding::{self, Failure, Remedy};
use crate::service::view::{Inspection, Listing};
use crate::service::Query;
use serde_json::{json, Value};

/// How wide the add sheet is.
const SHEET_WIDTH: f32 = 560.0;

/// The file kinds that the file picker offers.
const KINDS: [&str; 4] = ["zip", "7z", "rar", "kjkmod"];

/// One file of the sheet and what kjk found in it.
pub(super) struct Item {
    file: PathBuf,
    state: Found,
    /// The install option the player picked.
    option: Option<String>,
    /// What the dry run said about new warnings, once it answered.
    warnings: Option<String>,
    /// Whether the player accepted it for the add at the end.
    accepted: bool,
}

enum Found {
    Reading,
    Ready(Box<Inspection>),
    Failed(Failure),
}

/// The open add sheet.
pub(super) struct Sheet {
    items: Vec<Item>,
    /// The file the sheet shows.
    at: usize,
    /// Where the mods go: `{"profile": slug}`, or `{"game": key}` for the
    /// active profile of the other game.
    target: Value,
    /// The game key and the profile's name, for the words.
    game: String,
    profile_name: String,
    /// Whether the add of the accepted files is out.
    adding: bool,
    /// Why kjk refused the add.
    problem: Option<String>,
}

impl Sheet {
    fn current(&self) -> Option<&Item> {
        self.items.get(self.at)
    }

    fn accepted(&self) -> usize {
        self.items.iter().filter(|item| item.accepted).count()
    }
}

/// What the player did in the sheet.
enum Act {
    Cancel,
    Accept,
    Skip,
    Option(String),
    Remedy(Remedy),
}

impl Ready {
    /// The `Add ▾` button of the Mods header and its menu.
    pub(super) fn add_menu(&mut self, ui: &mut egui::Ui) {
        let button = widgets::compact_primary_menu(ui, "Add");
        let mut picked = None;
        egui::Popup::from_toggle_button_response(&button)
            .frame(widgets::raised_frame())
            .width(240.0)
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if mods_list::menu_item(ui, "Choose file", "Or drop here", false, true).clicked() {
                    picked = Some(0);
                }
                if mods_list::menu_item(ui, "Choose folder", "", false, true).clicked() {
                    picked = Some(1);
                }
                if mods_list::menu_item(ui, "Open library", "", false, true).clicked() {
                    picked = Some(2);
                }
                mods_list::menu_item(ui, "Browse collections", "", false, false)
                    .on_hover_text("Collections come with a later version of the mod manager.");
            });
        match picked {
            Some(0) => self.choose_files(),
            Some(1) => self.choose_folder(),
            Some(2) => self.open_pane(panes::Pane::Library),
            _ => {}
        }
    }

    /// Opens the system's file picker, and the sheet with the files picked.
    pub(super) fn choose_files(&mut self) {
        let files = rfd::FileDialog::new()
            .set_title("Choose mod files")
            .add_filter("Mod archives", &KINDS)
            .pick_files()
            .unwrap_or_default();
        self.open_sheet(files);
    }

    /// Opens the system's folder picker, and the sheet with the folder.
    pub(super) fn choose_folder(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_title("Choose a mod folder")
            .pick_folder()
        {
            self.open_sheet(vec![folder]);
        }
    }

    /// Opens the add sheet for `files`, into the profile that Mods shows.
    pub(super) fn open_sheet(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let game = self.mods_game().key().to_string();
        let view = self.service.view();
        let (target, profile_name) = match &view.listing {
            Some(listing) => (json!({ "profile": listing.profile }), listing.name.clone()),
            None => (
                json!({ "game": game }),
                (view.game(&game).and_then(|line| line.name.clone())).unwrap_or_default(),
            ),
        };
        let items = files
            .into_iter()
            .map(|file| Item {
                file,
                state: Found::Reading,
                option: None,
                warnings: None,
                accepted: false,
            })
            .collect();
        self.mods.sheet = Some(Sheet {
            items,
            at: 0,
            target,
            game,
            profile_name,
            adding: false,
            problem: None,
        });
        self.tab = Tab::Mods;
        self.inspect_current();
    }

    /// Asks kjk what the sheet's current file holds.
    fn inspect_current(&mut self) {
        let Some(item) = self.mods.sheet.as_ref().and_then(Sheet::current) else {
            return;
        };
        let request = json!({ "op": "inspect", "path": item.file });
        self.service.cancel(Query::DryRun);
        self.service.query(Query::Inspect, request);
    }

    /// Asks kjk what adding the current file would change.
    fn dry_run_current(&mut self) {
        let Some(sheet) = &self.mods.sheet else {
            return;
        };
        let Some(item) = sheet.current() else {
            return;
        };
        let command = adding::add_command(&item.file, item.option.as_deref());
        self.service
            .apply_query(Query::DryRun, sheet.target.clone(), vec![command], true);
    }

    /// Takes the service's answers for the open sheet.
    fn sheet_answers(&mut self) {
        if let Some(answer) = self.service.take_answer(Query::Inspect) {
            let Some(sheet) = self.mods.sheet.as_mut() else {
                return;
            };
            let game = sheet.game.clone();
            let at = sheet.at;
            let Some(item) = sheet.items.get_mut(at) else {
                return;
            };
            item.state = match answer {
                Ok(value) => {
                    let found: Inspection = serde_json::from_value(value).unwrap_or_default();
                    match adding::wrong_game(&found, &game) {
                        Some(other) => Found::Failed(Failure::WrongGame(other)),
                        None => {
                            item.option = found.options().first().map(|o| o.name.clone());
                            Found::Ready(Box::new(found))
                        }
                    }
                }
                Err(refusal) => Found::Failed(adding::classify(&refusal)),
            };
            if matches!(item.state, Found::Ready(_)) {
                self.dry_run_current();
            }
        }
        if let Some(answer) = self.service.take_answer(Query::DryRun) {
            if let Some(item) = (self.mods.sheet.as_mut()).and_then(|s| s.items.get_mut(s.at)) {
                item.warnings = Some(match answer {
                    Ok(reply) => adding::new_warnings(&adding::issues_added(&reply)),
                    Err(refusal) => refusal.message,
                });
            }
        }
        let adding = self.mods.sheet.as_ref().is_some_and(|sheet| sheet.adding);
        let Some(answer) = adding
            .then(|| self.service.take_answer(Query::Add))
            .flatten()
        else {
            return;
        };
        let Some(sheet) = self.mods.sheet.as_mut() else {
            return;
        };
        match answer {
            Ok(_) => {
                let other = sheet.target.get("game").is_some();
                let words = format!(
                    "Added {} to {}.",
                    crate::service::view::count(sheet.accepted(), "mod"),
                    sheet.profile_name
                );
                self.mods.sheet = None;
                // The list shows an add to the profile it lists. An add to
                // the other game's profile says where it went.
                if other {
                    self.notice = Some(Notice::Info(words));
                }
            }
            Err(refusal) => {
                sheet.adding = false;
                sheet.problem = Some(refusal.message);
            }
        }
    }

    /// The add sheet, over a scrim, while it is open.
    pub(super) fn sheet_window(&mut self, ctx: &egui::Context) {
        self.sheet_answers();
        let Some(sheet) = &self.mods.sheet else {
            return;
        };
        let listing = self.service.view().listing.clone();
        let shown_profile = listing.as_ref().map(|l| l.profile.clone());
        let to_shown =
            sheet.target.get("profile").and_then(Value::as_str) == shown_profile.as_deref();
        let inspecting = self.service.progress_of(Query::Inspect).cloned();
        let adding_progress = self.service.progress_of(Query::Add).cloned();
        let checking = self.service.asking(Query::DryRun);
        let mut acts = Vec::new();
        let title = sheet_title(sheet, listing.as_ref().filter(|_| to_shown));
        let escape = dialogs::dialog_sized(ctx, &title, SHEET_WIDTH, |ui, first| {
            let Some(item) = sheet.current() else {
                return;
            };
            if sheet.items.len() > 1 {
                ui.label(widgets::text(
                    format!("Adding {} of {}", sheet.at + 1, sheet.items.len()),
                    Text::Label,
                    theme::INK_MUTED,
                ));
            }
            match &item.state {
                Found::Reading => {
                    let words = match &inspecting {
                        Some(p) if p.total > 0 => format!(
                            "kjk is unpacking {} · {}%",
                            file_name(&item.file),
                            p.done * 100 / p.total
                        ),
                        _ => format!("kjk is reading {}…", file_name(&item.file)),
                    };
                    widgets::muted(ui, words);
                    let fraction = inspecting
                        .as_ref()
                        .filter(|p| p.total > 0)
                        .map_or(0.0, |p| p.done as f32 / p.total as f32);
                    widgets::progress(ui, fraction);
                }
                Found::Failed(failure) => failure_card(ui, failure, &mut acts),
                Found::Ready(found) => {
                    let update = listing
                        .as_ref()
                        .filter(|_| to_shown)
                        .and_then(|l| adding::updates(found, l));
                    ui.label(widgets::text(
                        adding::subtitle(found, &item.file),
                        Text::Label,
                        theme::INK_FAINT,
                    ));
                    let options = found.options();
                    if options.len() >= 2 {
                        sheet_section(ui, "Install option");
                        for (i, option) in options.iter().enumerate() {
                            let on = item.option.as_deref() == Some(option.name.as_str());
                            if radio(ui, &option.name, option.description.as_deref(), on, i == 0)
                                .clicked()
                                && !on
                            {
                                acts.push(Act::Option(option.name.clone()));
                            }
                        }
                    }
                    match update {
                        Some(row) => {
                            sheet_section(ui, "Update");
                            body(
                                ui,
                                format!(
                                    "{} keeps its place in the list, its options, its pin and its group. The old version stays in the library, so Undo can go back to it.",
                                    row.title()
                                ),
                            );
                        }
                        None => {
                            sheet_section(ui, &format!("Load position in {}", sheet.profile_name));
                            let words = match (&item.warnings, checking) {
                                (Some(words), _) => words.clone(),
                                (None, true) => "kjk is checking what the mod changes…".into(),
                                (None, false) => String::new(),
                            };
                            radio(ui, "End of list", Some(&words), true, false);
                        }
                    }
                }
            }
            if let Some(problem) = &sheet.problem {
                ui.add_space(theme::SPACE_2);
                ui.add(egui::Label::new(widgets::text(problem, Text::Body, theme::ERROR)).wrap());
            }
            if let (true, Some(p)) = (sheet.adding, &adding_progress) {
                if p.total > 0 {
                    widgets::progress(ui, p.done as f32 / p.total as f32);
                }
            }
            ui.add_space(theme::SPACE_6);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = theme::SPACE_2;
                let last = sheet.at + 1 >= sheet.items.len();
                let ready = matches!(item.state, Found::Ready(_)) && !sheet.adding;
                let update = matches!(&item.state, Found::Ready(found)
                    if listing.as_ref().filter(|_| to_shown).and_then(|l| adding::updates(found, l)).is_some());
                let total = sheet.accepted() + 1;
                let main = match (last, update, total) {
                    (false, _, _) => "Add and go on".to_string(),
                    (true, true, 1) => "Update mod".to_string(),
                    (true, _, 1) => "Add mod".to_string(),
                    (true, _, n) => format!("Add {n} mods"),
                };
                let pressed = ui
                    .add_enabled_ui(ready, |ui| dialogs::main_button(ui, &main, first && ready))
                    .inner
                    .clicked();
                if pressed {
                    acts.push(Act::Accept);
                }
                if sheet.items.len() > 1 && !sheet.adding && widgets::secondary_button(ui, "Skip").clicked() {
                    acts.push(Act::Skip);
                }
                let cancel = ui
                    .add_enabled_ui(!sheet.adding, |ui| widgets::ghost_button(ui, "Cancel", None))
                    .inner;
                if cancel.clicked() {
                    acts.push(Act::Cancel);
                }
            });
        });
        if escape && !sheet.adding {
            acts.push(Act::Cancel);
        }
        for act in acts {
            self.sheet_act(act);
        }
    }

    fn sheet_act(&mut self, act: Act) {
        let Some(sheet) = self.mods.sheet.as_mut() else {
            return;
        };
        match act {
            Act::Cancel => {
                for query in [Query::Inspect, Query::DryRun] {
                    self.service.cancel(query);
                }
                self.mods.sheet = None;
            }
            Act::Option(name) => {
                if let Some(item) = sheet.items.get_mut(sheet.at) {
                    item.option = Some(name);
                    item.warnings = None;
                }
                self.dry_run_current();
            }
            Act::Accept | Act::Skip => {
                if let Some(item) = sheet.items.get_mut(sheet.at) {
                    item.accepted = matches!(act, Act::Accept);
                }
                if sheet.at + 1 < sheet.items.len() {
                    sheet.at += 1;
                    self.inspect_current();
                } else {
                    self.add_accepted();
                }
            }
            Act::Remedy(Remedy::ChooseFolder) => {
                let folder = rfd::FileDialog::new()
                    .set_title("Choose the unpacked mod folder")
                    .pick_folder();
                if let (Some(folder), Some(sheet)) = (folder, self.mods.sheet.as_mut()) {
                    if let Some(item) = sheet.items.get_mut(sheet.at) {
                        item.file = folder;
                        item.state = Found::Reading;
                    }
                    self.inspect_current();
                }
            }
            Act::Remedy(Remedy::OtherGame) => {
                let other = adding::other_game(&sheet.game).to_string();
                let view = self.service.view();
                sheet.profile_name =
                    (view.game(&other).and_then(|line| line.name.clone())).unwrap_or_default();
                sheet.target = json!({ "game": other });
                sheet.game = other.clone();
                if let Some(item) = sheet.items.get_mut(sheet.at) {
                    item.state = Found::Reading;
                }
                self.config.mods_game = Some(other);
                self.save();
                self.inspect_current();
            }
        }
    }

    /// Adds every accepted file as one revision, or closes the sheet when
    /// the player skipped them all.
    fn add_accepted(&mut self) {
        let Some(sheet) = self.mods.sheet.as_mut() else {
            return;
        };
        let commands: Vec<Value> = (sheet.items.iter())
            .filter(|item| item.accepted)
            .map(|item| adding::add_command(&item.file, item.option.as_deref()))
            .collect();
        if commands.is_empty() {
            self.mods.sheet = None;
            return;
        }
        sheet.adding = true;
        sheet.problem = None;
        let target = sheet.target.clone();
        self.service
            .apply_query(Query::Add, target, commands, false);
    }

    /// The overlay while files drag over the window, and the sheet when
    /// they drop. A drop on another tab opens Mods first.
    pub(super) fn drop_files(&mut self, ctx: &egui::Context) {
        let (hovered, dropped) = ctx.input(|i| {
            (
                i.raw.hovered_files.len(),
                (i.raw.dropped_files.iter())
                    .map(|file| file.path().to_path_buf())
                    .collect::<Vec<_>>(),
            )
        });
        if !dropped.is_empty() && self.service.is_ready() && self.mods.sheet.is_none() {
            self.open_sheet(dropped);
            return;
        }
        if hovered == 0 || !self.service.is_ready() {
            return;
        }
        let game = self.mods_game();
        let name = (self.service.view().game(game.key()))
            .and_then(|line| line.name.clone())
            .unwrap_or_else(|| game.name().to_string());
        let files = crate::service::view::count(hovered, "file");
        let (title, line) = if hovered == 1 {
            (
                format!("Drop 1 file to add to {name}"),
                "kjk checks the file before changing your profile.".to_string(),
            )
        } else {
            (
                format!("Drop {files} to add to {name}"),
                if hovered == 2 {
                    "kjk checks both files before changing your profile.".to_string()
                } else {
                    format!("kjk checks all {hovered} files before changing your profile.")
                },
            )
        };
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("drop overlay"),
        ));
        painter.rect_filled(screen, egui::CornerRadius::ZERO, theme::SCRIM);
        let box_rect = egui::Rect::from_center_size(screen.center(), egui::vec2(440.0, 120.0));
        painter.rect_filled(
            box_rect,
            egui::CornerRadius::same(theme::RADIUS_LG),
            theme::SURFACE_RAISED,
        );
        painter.extend(egui::Shape::dashed_line(
            &[
                box_rect.left_top(),
                box_rect.right_top(),
                box_rect.right_bottom(),
                box_rect.left_bottom(),
                box_rect.left_top(),
            ],
            egui::Stroke::new(theme::HAIRLINE, theme::CONTROL_BORDER),
            4.0,
            3.0,
        ));
        painter.text(
            box_rect.center() - egui::vec2(0.0, 12.0),
            egui::Align2::CENTER_CENTER,
            title,
            theme::font(Text::Heading),
            theme::INK,
        );
        painter.text(
            box_rect.center() + egui::vec2(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            line,
            theme::font(Text::Label),
            theme::INK_MUTED,
        );
    }
}

/// The sheet's title: what kjk found in the current file, or its name
/// while kjk reads it.
fn sheet_title(sheet: &Sheet, listing: Option<&Listing>) -> String {
    match sheet.current().map(|item| (&item.state, &item.file)) {
        Some((Found::Ready(found), _)) => {
            adding::title(found, listing.and_then(|l| adding::updates(found, l)))
        }
        Some((_, file)) => format!("Add {}", file_name(file)),
        None => "Add mod".into(),
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A part of the sheet: a hairline above, then its label.
fn sheet_section(ui: &mut egui::Ui, label: &str) {
    ui.add_space(theme::SPACE_3);
    widgets::hairline(ui);
    section_label(ui, label);
}

/// The two-line card of a file that kjk cannot add, with its button.
fn failure_card(ui: &mut egui::Ui, failure: &Failure, acts: &mut Vec<Act>) {
    let (what, then) = failure.lines();
    ui.add_space(theme::SPACE_2);
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(egui::Stroke::new(theme::HAIRLINE, theme::LINE))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(egui::Margin::symmetric(theme::SPACE_3 as i8, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = theme::SPACE_1;
            ui.horizontal(|ui| {
                widgets::dot(ui, theme::ERROR);
                ui.add(egui::Label::new(widgets::text(what, Text::Body, theme::INK_BRIGHT)).wrap());
            });
            ui.add(egui::Label::new(widgets::text(then, Text::Label, theme::INK_MUTED)).wrap());
            if let Some((remedy, words)) = failure.remedy() {
                ui.add_space(theme::SPACE_1);
                if widgets::compact_button(ui, &words).clicked() {
                    acts.push(Act::Remedy(remedy));
                }
            }
        });
}
