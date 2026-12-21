//! The right panel of the Mods tab (section 6.3 of the plan): the
//! inspector of the selected mod with its four tabs, or the Activity panel.
//! At 880 pixels of window width and wider it sits beside the list. Below
//! that it takes the list's place and has a `← Mod list` button.

use super::mods_list::underline_tab;
use super::*;
use crate::adding::game_name;
use crate::service::view::{HistoryLine, Issue, LibraryEntry, Listing, ModRow};
use serde_json::json;

/// How wide the right panel is.
pub(super) const SIDE_WIDTH: f32 = 320.0;

/// What the right panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Inspector,
    Activity,
}

/// The inspector's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum InspectorTab {
    #[default]
    Overview,
    Options,
    Conflicts,
    Details,
}

impl InspectorTab {
    fn words(self) -> &'static str {
        match self {
            InspectorTab::Overview => "Overview",
            InspectorTab::Options => "Options",
            InspectorTab::Conflicts => "Conflicts",
            InspectorTab::Details => "Details",
        }
    }
}

/// How many file names a conflict card lists before "And N more.".
const FILES_SHOWN_IN_CARD: usize = 8;

/// What the player did in the inspector, handled after it is drawn.
enum Act {
    Close,
    Tab(InspectorTab),
    Switch(bool),
    Remove,
    Option(String),
    Prefer(String),
    Fix(Vec<String>),
    Select(String),
    OpenFolder(std::path::PathBuf),
}

/// The kind of a mod as the inspector's header names it.
pub(super) fn kind_words(row: &ModRow) -> &'static str {
    if row.mine() {
        return "My mod";
    }
    match row.kind.as_str() {
        "tsl_patch" => "Patcher",
        "kjkmod" => "kjk mod",
        "workshop" => "Workshop",
        _ => "Plain files",
    }
}

/// The issues of `listing` that name the mod `name`.
pub(super) fn issues_of<'a>(
    listing: &'a Listing,
    name: &'a str,
) -> impl Iterator<Item = &'a Issue> {
    (listing.issues.iter()).filter(move |issue| issue.mods.iter().any(|m| m == name))
}

/// The history lines that touched the mod `name`. A service that names the
/// mods of each change answers exactly. Otherwise the summary must name
/// the mod.
pub(super) fn history_of<'a>(
    history: &'a [HistoryLine],
    name: &'a str,
) -> impl Iterator<Item = &'a HistoryLine> {
    history.iter().filter(move |line| match &line.mods {
        Some(mods) => mods.iter().any(|m| m == name),
        None => line
            .summary()
            .split([' ', '.', ','])
            .any(|word| word == name),
    })
}

impl Ready {
    /// Opens or closes the inspector, and remembers the choice.
    pub(super) fn set_inspector(&mut self, open: bool) {
        self.mods.side = open.then_some(Side::Inspector);
        if self.config.mods_inspector != Some(open) {
            self.config.mods_inspector = Some(open);
            self.save();
        }
    }

    /// The right panel beside the list, or in the list's place when the
    /// window is `narrow`. Returns true when it took the list's place.
    pub(super) fn mods_side(&mut self, ui: &mut egui::Ui, listing: &Listing, narrow: bool) -> bool {
        let Some(side) = self.mods.side else {
            return false;
        };
        // In an empty profile the inspector stays closed.
        if side == Side::Inspector && listing.mods().next().is_none() {
            return false;
        }
        let frame = egui::Frame::new().fill(theme::GROUND);
        if narrow {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                self.side_body(ui, side, listing, true);
            });
            return true;
        }
        egui::Panel::right("inspector")
            .frame(frame)
            .exact_size(SIDE_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                ui.painter().vline(
                    rect.left() + theme::HAIRLINE / 2.0,
                    rect.y_range(),
                    egui::Stroke::new(theme::HAIRLINE, theme::LINE),
                );
                self.side_body(ui, side, listing, false);
            });
        false
    }

    fn side_body(&mut self, ui: &mut egui::Ui, side: Side, listing: &Listing, back: bool) {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        match side {
            Side::Inspector => self.inspector(ui, listing, back),
            Side::Activity => self.activity_panel(ui, listing, back),
        }
    }

    /// The inspector of the selected mod.
    fn inspector(&mut self, ui: &mut egui::Ui, listing: &Listing, back: bool) {
        let order = crate::mod_list::order(listing);
        let selected = self.mods.selection.in_order(&order);
        let focus = (self.mods.selection.focus())
            .map(str::to_string)
            .or_else(|| selected.first().cloned());
        let row = focus
            .as_deref()
            .and_then(|name| listing.find(name))
            .cloned();
        let Some(row) = row else {
            if side_header(ui, "Details", "", back) {
                self.close_side();
            }
            pad(ui, |ui| {
                widgets::muted(ui, "Select a mod to view details.");
            });
            return;
        };
        let entry =
            (row.library.as_deref()).and_then(|key| self.service.view().entry(key).cloned());
        let mut meta: Vec<String> = Vec::new();
        meta.extend(entry.as_ref().map(|e| e.version.clone()));
        meta.push(kind_words(&row).into());
        if !row.enabled {
            meta.push("Off".into());
        }
        if row.pinned {
            meta.push("Pinned".into());
        }
        let mut acts = Vec::new();
        if side_header(ui, row.title(), &meta.join(" · "), back) {
            acts.push(Act::Close);
        }
        let options = entry
            .as_ref()
            .map(LibraryEntry::options)
            .unwrap_or_default();
        let warnings = issues_of(listing, &row.name)
            .filter(|i| !i.is_problem())
            .count();
        let mut tabs = vec![InspectorTab::Overview];
        if options.len() >= 2 {
            tabs.push(InspectorTab::Options);
        }
        tabs.extend([InspectorTab::Conflicts, InspectorTab::Details]);
        let open = if tabs.contains(&self.mods.tab) {
            self.mods.tab
        } else {
            InspectorTab::Overview
        };
        let strip = ui
            .allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::hover())
            .0;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(strip.shrink2(egui::vec2(theme::SPACE_4, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = theme::SPACE_4;
                for tab in &tabs {
                    let count = (*tab == InspectorTab::Conflicts && warnings > 0)
                        .then_some((warnings, theme::WARN));
                    if underline_tab(ui, strip, tab.words(), count, *tab == open).clicked() {
                        acts.push(Act::Tab(*tab));
                    }
                }
            },
        );
        ui.painter().hline(
            strip.x_range(),
            strip.bottom() - theme::HAIRLINE / 2.0,
            egui::Stroke::new(theme::HAIRLINE, theme::LINE),
        );
        egui::ScrollArea::vertical()
            .id_salt(("inspector", open.words()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                pad(ui, |ui| match open {
                    InspectorTab::Overview => {
                        self.overview(ui, listing, &row, entry.as_ref(), &mut acts)
                    }
                    InspectorTab::Options => options_tab(ui, &row, &options, &mut acts),
                    InspectorTab::Conflicts => conflicts_tab(ui, listing, &row, &mut acts),
                    InspectorTab::Details => self.details(ui, &row, entry.as_ref()),
                });
            });
        for act in acts {
            self.inspector_act(listing, &row, act);
        }
    }

    fn overview(
        &self,
        ui: &mut egui::Ui,
        listing: &Listing,
        row: &ModRow,
        entry: Option<&LibraryEntry>,
        acts: &mut Vec<Act>,
    ) {
        if let Some(entry) = entry {
            body(
                ui,
                format!(
                    "Has {} in {}.",
                    crate::service::view::count(entry.files as usize, "file"),
                    crate::size::size(entry.bytes)
                ),
            );
        }
        let game = game_name(&listing.game);
        let mut needs = format!("{game} is installed.");
        for issue in issues_of(listing, &row.name).filter(|i| i.is_problem()) {
            needs.push(' ');
            needs.push_str(&sentence_of(issue.title()));
        }
        fact(ui, "Needs", &needs);
        let source = match entry {
            Some(entry) => {
                let added = chrono::DateTime::from_timestamp(entry.added as i64, 0)
                    .map(|at| at.format("%-d %B %Y").to_string());
                match (entry.source(), added) {
                    (Some(source), Some(added)) => format!("{source}. Added on {added}."),
                    (Some(source), None) => format!("{source}."),
                    (None, Some(added)) => format!("Added on {added}."),
                    (None, None) => "kjk does not know where this mod came from.".into(),
                }
            }
            None if row.mine() => "One of your mods in My mods.".into(),
            None => "kjk does not know where this mod came from.".into(),
        };
        fact(ui, "Source", &source);
        ui.add_space(theme::SPACE_3);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_2;
            let words = if row.enabled { "Turn off" } else { "Turn on" };
            if widgets::compact_button(ui, words).clicked() {
                acts.push(Act::Switch(!row.enabled));
            }
            if widgets::compact_button(ui, "Remove").clicked() {
                acts.push(Act::Remove);
            }
            if let Some(folder) = self.mod_folder(row) {
                if widgets::compact_button(ui, "Open folder").clicked() {
                    acts.push(Act::OpenFolder(folder));
                }
            }
        });
    }

    /// The folder of a mod that the player can open: a mod in My mods, or
    /// a library mod.
    pub(super) fn mod_folder(&self, row: &ModRow) -> Option<std::path::PathBuf> {
        let path = row
            .untrusted_metadata
            .get("path")
            .and_then(serde_json::Value::as_str)?;
        let path = std::path::PathBuf::from(path);
        let full = if path.is_absolute() {
            path
        } else {
            self.service.hello()?.root.join("profiles").join(path)
        };
        full.is_dir().then_some(full)
    }

    fn details(&self, ui: &mut egui::Ui, row: &ModRow, entry: Option<&LibraryEntry>) {
        let files = match entry {
            Some(entry) => format!(
                "{} in all. kjk keeps them in the library as {}.",
                crate::service::view::count(entry.files as usize, "file"),
                entry.key()
            ),
            None => "kjk reads this mod from its own folder.".into(),
        };
        fact(ui, "Files", &files);
        let history = &self.service.view().history;
        let lines: Vec<&HistoryLine> = history_of(history, &row.name).take(12).collect();
        section_label(ui, "History");
        if lines.is_empty() {
            widgets::muted(ui, "No change in the recent history names this mod.");
        }
        for line in lines {
            super::activity_panel::log_line(ui, line, false);
        }
    }

    fn inspector_act(&mut self, listing: &Listing, row: &ModRow, act: Act) {
        let name = row.name.clone();
        match act {
            Act::Close => self.close_side(),
            Act::Tab(tab) => self.mods.tab = tab,
            Act::Switch(on) => self.switch_names(listing, vec![name], on),
            Act::Remove => self.remove_names(vec![name]),
            Act::Option(value) => {
                let command =
                    json!({ "cmd": "option", "name": name, "key": "namespace", "value": value });
                let shown = value.clone();
                self.edit_mods(
                    crate::service::Edit::Commands(vec![command]),
                    Box::new(move |listing: &mut Listing| {
                        if let Some(row) = listing.mods.iter_mut().find(|r| r.name == name) {
                            row.untrusted_metadata["option"] = json!(shown);
                        }
                    }),
                );
            }
            Act::Prefer(file) => {
                let command = json!({ "cmd": "prefer", "name": name, "file": file });
                self.edit_mods(
                    crate::service::Edit::Commands(vec![command]),
                    Box::new(|_| {}),
                );
            }
            Act::Fix(lines) => {
                self.edit_mods(crate::service::Edit::Lines(lines), Box::new(|_| {}));
            }
            Act::Select(other) => {
                self.mods.selection.click(&other);
                self.mods.scroll_to = Some(other);
            }
            Act::OpenFolder(folder) => crate::launch::open_folder(&folder),
        }
    }

    /// Closes the right panel. The inspector remembers that it is closed.
    pub(super) fn close_side(&mut self) {
        match self.mods.side {
            Some(Side::Inspector) => self.set_inspector(false),
            _ => {
                let inspector = self.config.mods_inspector.unwrap_or(true);
                self.mods.side = inspector.then_some(Side::Inspector);
            }
        }
    }
}

fn options_tab(
    ui: &mut egui::Ui,
    row: &ModRow,
    options: &[crate::service::view::ModOption],
    acts: &mut Vec<Act>,
) {
    let chosen = (row.untrusted_metadata.get("option"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    section_label(ui, "Install option");
    for (i, option) in options.iter().enumerate() {
        let on = chosen.as_deref().map_or(i == 0, |c| c == option.name);
        if radio(ui, &option.name, option.description.as_deref(), on, i == 0).clicked() && !on {
            acts.push(Act::Option(option.name.clone()));
        }
    }
    ui.add_space(theme::SPACE_2);
    widgets::muted(
        ui,
        "kjk applies the new option the next time the game starts.",
    );
}

fn conflicts_tab(ui: &mut egui::Ui, listing: &Listing, row: &ModRow, acts: &mut Vec<Act>) {
    let order = crate::mod_list::order(listing);
    let place = |name: &str| order.iter().position(|n| n == name);
    let issues: Vec<&Issue> = issues_of(listing, &row.name).collect();
    if issues.is_empty() {
        widgets::muted(
            ui,
            "This mod has no conflicts with the other mods of the profile.",
        );
        return;
    }
    let title = |name: &str| {
        listing
            .find(name)
            .map_or(name.to_string(), |r| r.title().to_string())
    };
    for issue in issues {
        let files = issue.files();
        let file_count = issue.file_count();
        let single_file = (file_count == 1).then(|| files.first().copied()).flatten();
        let head = match (single_file, file_count) {
            (Some(file), _) => file.to_string(),
            (None, n) if n > 1 => crate::service::view::count(n, "file"),
            _ => issue.title().to_string(),
        };
        let winner = (issue.mods.iter())
            .filter(|m| place(m).is_some())
            .max_by_key(|m| place(m))
            .cloned();
        let other = issue.mods.iter().find(|m| **m != row.name).cloned();
        let loses = winner.as_deref().is_some_and(|w| w != row.name);
        let can_prefer = loses && issue.replaces();
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(theme::SPACE_3 as i8, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = theme::SPACE_1;
                ui.horizontal(|ui| {
                    let style = if single_file.is_some() {
                        Text::Mono
                    } else {
                        Text::Body
                    };
                    ui.add(egui::Label::new(widgets::text(head, style, theme::INK)).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(widgets::text(&issue.code, Text::Mono, theme::INK_FAINT));
                    });
                });
                if file_count > 0 {
                    ui.add(
                        egui::Label::new(widgets::text(issue.title(), Text::Label, theme::INK))
                            .wrap(),
                    );
                }
                if let Some(body) = issue.body() {
                    ui.add(
                        egui::Label::new(widgets::text(body, Text::Label, theme::INK_MUTED)).wrap(),
                    );
                } else if let (Some(winner), true) = (&winner, issue.replaces()) {
                    ui.add(
                        egui::Label::new(widgets::text(
                            format!("kjk uses {}'s file.", title(winner)),
                            Text::Label,
                            theme::INK_MUTED,
                        ))
                        .wrap(),
                    );
                }
                if file_count > 1 && !files.is_empty() {
                    ui.add_space(theme::SPACE_1);
                    for file in files.iter().take(FILES_SHOWN_IN_CARD) {
                        ui.horizontal(|ui| {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if can_prefer {
                                        let hover =
                                            format!("Use {}'s copy of {file}.", row.title());
                                        if widgets::text_button(ui, "Use mine")
                                            .on_hover_text(hover)
                                            .clicked()
                                        {
                                            acts.push(Act::Prefer((*file).to_string()));
                                        }
                                    }
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(widgets::text(
                                                    *file,
                                                    Text::Mono,
                                                    theme::INK_MUTED,
                                                ))
                                                .truncate(),
                                            );
                                        },
                                    );
                                },
                            );
                        });
                    }
                    if file_count > FILES_SHOWN_IN_CARD {
                        ui.label(widgets::text(
                            format!("And {} more.", file_count - FILES_SHOWN_IN_CARD),
                            Text::Label,
                            theme::INK_FAINT,
                        ));
                    }
                }
                if let Some(path) = issue.path() {
                    ui.add(
                        egui::Label::new(widgets::text(path, Text::Mono, theme::INK_FAINT)).wrap(),
                    );
                }
                if let Some(error) = issue.error() {
                    ui.add(
                        egui::Label::new(widgets::text(error, Text::Mono, theme::INK_FAINT)).wrap(),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = theme::SPACE_2;
                    if let (Some(file), true) = (single_file, can_prefer) {
                        let words = format!("Use {}'s file", row.title());
                        if widgets::compact_button(ui, &words).clicked() {
                            acts.push(Act::Prefer(file.to_string()));
                        }
                    }
                    for fix in &issue.fixes {
                        let single_prefer = single_file.is_some()
                            && can_prefer
                            && fix.commands.len() == 1
                            && fix.commands[0].starts_with("prefer ");
                        if single_prefer {
                            continue;
                        }
                        if widgets::compact_button(ui, &fix.label).clicked() {
                            acts.push(Act::Fix(fix.commands.clone()));
                        }
                    }
                    if let Some(other) = &other {
                        if listing.find(other).is_some()
                            && widgets::text_button(ui, &format!("Show {}", title(other))).clicked()
                        {
                            acts.push(Act::Select(other.clone()));
                        }
                    }
                });
            });
        ui.add_space(theme::SPACE_2);
    }
}

/// The panel's header: a title in the heading style, a meta line, and
/// `×`. With `back`, it starts with `← Mod list`. Returns true when the
/// player closed the panel.
pub(super) fn side_header(ui: &mut egui::Ui, title: &str, meta: &str, back: bool) -> bool {
    let mut closed = false;
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: theme::SPACE_4 as i8,
            right: theme::SPACE_3 as i8,
            top: theme::SPACE_4 as i8,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            if back {
                closed |= widgets::ghost_button(ui, "← Mod list", None).clicked();
                ui.add_space(theme::SPACE_2);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if !back {
                        closed |= widgets::ghost_button(ui, "×", None)
                            .on_hover_text("Close")
                            .clicked();
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.add(
                            egui::Label::new(widgets::text(title, Text::Heading, theme::INK))
                                .wrap(),
                        );
                        if !meta.is_empty() {
                            ui.label(widgets::text(meta, Text::Label, theme::INK_FAINT));
                        }
                    });
                });
            });
        });
    closed
}

/// The panel's room: 12 pixels above and below, 16 at each side.
pub(super) fn pad(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(
            theme::SPACE_4 as i8,
            theme::SPACE_3 as i8,
        ))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(theme::SPACE_2, theme::SPACE_1);
            add(ui);
        });
}

/// A fact: a hairline above, a label in `INK_FAINT` and its sentence.
pub(super) fn fact(ui: &mut egui::Ui, label: &str, words: &str) {
    widgets::hairline(ui);
    ui.add_space(6.0);
    ui.label(widgets::text(label, Text::Label, theme::INK_FAINT));
    body(ui, words);
    ui.add_space(6.0);
}

/// A sentence in the body style that wraps.
pub(super) fn body(ui: &mut egui::Ui, words: impl Into<String>) {
    ui.add(egui::Label::new(widgets::text(words, Text::Body, theme::INK)).wrap());
}

/// A small label above a part of the panel.
pub(super) fn section_label(ui: &mut egui::Ui, words: &str) {
    ui.add_space(theme::SPACE_2);
    ui.label(widgets::text(words, Text::Label, theme::INK_FAINT));
    ui.add_space(theme::SPACE_1);
}

/// `text` with a full stop at its end.
fn sentence_of(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_string()
    } else {
        format!("{text}.")
    }
}

/// A radio row: a 14-pixel circle, the option's name, `Recommended` after
/// the first one, and its description below in `INK_FAINT`.
pub(super) fn radio(
    ui: &mut egui::Ui,
    name: &str,
    description: Option<&str>,
    on: bool,
    recommended: bool,
) -> egui::Response {
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_2;
            let (circle, _) = ui.allocate_exact_size(egui::vec2(14.0, 20.0), egui::Sense::hover());
            let middle = circle.center();
            let painter = ui.painter();
            if on {
                painter.circle_stroke(middle, 5.0, egui::Stroke::new(4.0, theme::INK));
            } else {
                painter.circle_stroke(
                    middle,
                    6.5,
                    egui::Stroke::new(theme::HAIRLINE, theme::CONTROL_BORDER),
                );
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    ui.label(widgets::text(name, Text::Body, theme::INK));
                    if recommended {
                        ui.label(widgets::text("Recommended", Text::Label, theme::INK_MUTED));
                    }
                });
                if let Some(description) = description.filter(|d| !d.trim().is_empty()) {
                    ui.add(
                        egui::Label::new(widgets::text(description, Text::Label, theme::INK_FAINT))
                            .wrap(),
                    );
                }
            });
        })
        .response;
    let response = ui
        .interact(
            response.rect,
            ui.scope_id().with(("radio", name)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    widgets::focus_outline(ui, &response);
    ui.add_space(theme::SPACE_1);
    response
}
