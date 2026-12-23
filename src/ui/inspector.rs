//! The right panel of the Mods tab (section 6.3 of the plan): the
//! inspector of the selected mod with its four tabs, or the Activity panel.
//! At 880 pixels of window width and wider it sits beside the list. Below
//! that it takes the list's place and has a `← Mod list` button.

use super::mods_list::{fix_button, narrow, row_id, underline_tab};
use super::*;
use crate::adding::game_name;
use crate::kept::Later;
use crate::mod_list::Layout;
use crate::service::names::{plain, quoted};
use crate::service::view::{count, Fix, HistoryLine, Issue, LibraryEntry, Listing, ModRow, Press};
use serde_json::json;

/// How wide the right panel is.
pub(super) const SIDE_WIDTH: f32 = 320.0;

/// What the right panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Inspector,
    Activity,
}

/// Whether the folder of a mod is on the disk, by the folder and the revision
/// at which the launcher looked for it.
pub(super) type FolderLook = Later<(PathBuf, u64), bool>;

/// The folder in `folder`, unless the launcher knows that it is gone. It looks
/// once for each folder and revision, and not on each frame.
pub(super) fn not_gone(
    look: &mut FolderLook,
    ctx: &egui::Context,
    folder: Option<(PathBuf, u64)>,
) -> Option<PathBuf> {
    let folder = folder?;
    let path = folder.0.clone();
    let known = look.get(ctx, folder, |(path, _)| crate::folders::is_there(path));
    let gone = known.is_some_and(|((known, _), there)| *known == path && !there);
    (!gone).then_some(path)
}

/// The inspector's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum InspectorTab {
    #[default]
    Overview,
    Options,
    Conflicts,
    Info,
}

impl InspectorTab {
    fn words(self) -> &'static str {
        match self {
            InspectorTab::Overview => "Overview",
            InspectorTab::Options => "Options",
            InspectorTab::Conflicts => "Conflicts",
            InspectorTab::Info => "Info",
        }
    }
}

/// The button that makes kjk use this mod's copy of a file.
const USE_FILE: &str = "Use this mod's file";

/// How many file names a conflict card lists before "And N more.".
const FILES_SHOWN_IN_CARD: usize = 8;

/// How many conflict cards the inspector shows before "Show more", and how
/// many more each press of it shows. A large mod can have hundreds.
const CARDS: usize = 20;

/// What the player did in the inspector, handled after it is drawn.
enum Act {
    Close,
    Tab(InspectorTab),
    Switch(bool),
    Remove,
    Option(String),
    Prefer(String),
    Fix(Press),
    Select(String),
    OpenFolder(std::path::PathBuf),
    OpenStudio(std::path::PathBuf),
    ShowInCreate,
    MoreCards,
}

/// The kind of a mod as the inspector's header names it.
pub(super) fn kind_words(row: &ModRow, mine: bool) -> &'static str {
    if mine {
        return "My mod";
    }
    match row.kind.as_str() {
        "tsl_patch" => "Patcher",
        "kjkmod" => "kjk mod",
        "workshop" => "Workshop",
        // A mod with a mod.toml can also be a folder.
        _ if row.title_from.as_deref() == Some("mod_toml") => "kjk mod",
        _ => "Plain files",
    }
}

/// What the mod needs: whether kjk finds the game, then the mod's problems.
fn needs(layout: &Layout, row: &ModRow) -> Vec<String> {
    let game = game_name(&layout.listing.game);
    let folder = if layout.listing.health.cant_start() {
        format!("kjk cannot find the {game} folder.")
    } else {
        format!("{game} is installed.")
    };
    let problems = (layout.issues_of(&row.name)).filter(|issue| issue.is_problem());
    std::iter::once(folder)
        .chain(problems.map(|issue| sentence_of(issue.title())))
        .collect()
}

/// The history lines that touched the mod `name`.
pub(super) fn history_of<'a>(
    history: &'a [HistoryLine],
    name: &'a str,
) -> impl Iterator<Item = &'a HistoryLine> {
    (history.iter()).filter(move |line| line.mods.iter().flatten().any(|m| m == name))
}

impl Ready {
    /// Opens or closes the inspector, and remembers the choice.
    pub(super) fn set_inspector(&mut self, open: bool) {
        if open {
            self.nav.opens_view();
        }
        self.mods.side = open.then_some(Side::Inspector);
        self.mods.side_over = open;
        if self.config.mods_inspector != Some(open) {
            self.config.mods_inspector = Some(open);
            self.save();
        }
    }

    /// Opens the panel `side`, in a narrow window over the list.
    pub(super) fn show_side(&mut self, side: Side) {
        self.nav.opens_view();
        self.mods.side = Some(side);
        self.mods.side_over = true;
    }

    /// The right panel that is on screen. In an empty profile the inspector
    /// stays closed, and in a `narrow` window the panel shows only after the
    /// player opened it there.
    pub(super) fn side_on_screen(&self, narrow: bool) -> Option<Side> {
        let empty = self.mods.layout.order.is_empty();
        (self.mods.side)
            .filter(|side| !empty || *side != Side::Inspector)
            .filter(|_| !narrow || self.mods.side_over)
    }

    /// The right panel beside the list, or in the list's place when the
    /// window is narrow. Returns true when it took the list's place.
    pub(super) fn mods_side(&mut self, ui: &mut egui::Ui, layout: &Layout) -> bool {
        let narrow = narrow(ui.ctx());
        // A panel beside the list does not cover it when the window becomes
        // narrow.
        self.mods.side_over &= narrow;
        let focused = std::mem::take(&mut self.mods.side_focused);
        let Some(side) = self.side_on_screen(narrow) else {
            return false;
        };
        // The right stick scrolls either the panel or the list.
        let scroll = if narrow || focused {
            std::mem::take(&mut self.pending_scroll_delta)
        } else {
            0.0
        };
        let frame = egui::Frame::new().fill(theme::GROUND);
        if narrow {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(ui.available_height());
                self.side_body(ui, side, layout, true, scroll);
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
                self.side_body(ui, side, layout, false, scroll);
            });
        false
    }

    /// The panel `side`. `back` is whether it is in the list's place, and
    /// `scroll` is how far the right stick scrolls it in this frame.
    fn side_body(
        &mut self,
        ui: &mut egui::Ui,
        side: Side,
        layout: &Layout,
        back: bool,
        scroll: f32,
    ) {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let ctx = ui.ctx().clone();
        self.mods.side_focused = nav::has_focus_in(&ctx, || match side {
            Side::Inspector => self.inspector(ui, layout, back, scroll),
            Side::Activity => self.activity_panel(ui, &layout.listing, back, scroll),
        });
    }

    /// The inspector of the selected mod.
    fn inspector(&mut self, ui: &mut egui::Ui, layout: &Layout, back: bool, scroll: f32) {
        let listing = &layout.listing;
        let selected = &self.mods.selection;
        let focus = (selected.focus()).or_else(|| layout.first_of(selected.names()));
        let row = focus.and_then(|name| layout.row(name).cloned());
        let Some(row) = row else {
            if side_header(ui, "Mod details", "", back) {
                self.close_side();
            }
            pad(ui, |ui| {
                widgets::muted(ui, "Select a mod to view details.");
            });
            return;
        };
        let library = self.service.view().library.clone();
        let entry = (row.library.as_deref()).and_then(|key| library.entry(key));
        let mut meta: Vec<String> = Vec::new();
        meta.extend(entry.and_then(|e| e.version().map(str::to_string)));
        meta.push(kind_words(&row, layout.is_mine(&row)).into());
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
        let options = entry.map(LibraryEntry::options).unwrap_or_default();
        let warnings = (layout.marks.get(&row.name)).map_or(0, |marks| marks.warnings);
        let folder = self.folder_to_open(&row);
        let folder = not_gone(&mut self.mods.folder, ui.ctx(), folder);
        let places = Places {
            folder,
            studio: self.studio_folder(&row),
            cannot_studio: self.cannot_open_studio(),
            // Without the player's own mods in the service, Create has no
            // rows.
            create: layout.is_mine(&row) && self.service.has(create::MY_MODS),
        };
        if self.mods.cards.0 != row.name {
            self.mods.cards = (row.name.clone(), CARDS);
        }
        let cards = self.mods.cards.1;
        let mut tabs = vec![InspectorTab::Overview];
        if options.len() >= 2 {
            tabs.push(InspectorTab::Options);
        }
        tabs.extend([InspectorTab::Conflicts, InspectorTab::Info]);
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
                nav::apply_scroll(ui, scroll);
                pad(ui, |ui| match open {
                    InspectorTab::Overview => {
                        overview(ui, layout, &row, entry, places, &mut acts);
                    }
                    InspectorTab::Options => options_tab(ui, &row, &options, &mut acts),
                    InspectorTab::Conflicts => conflicts_tab(ui, layout, &row, cards, &mut acts),
                    InspectorTab::Info => self.info(ui, &row, entry),
                });
            });
        for act in acts {
            self.inspector_act(ui.ctx(), listing, &row, act);
        }
    }

    /// The folder of a mod that the player can open, for [`not_gone`]: a mod
    /// in My mods, or a library mod. gamescope shows no file manager, so there
    /// the player can open no folder.
    pub(super) fn folder_to_open(&self, row: &ModRow) -> Option<(PathBuf, u64)> {
        let path = self.folder_path(row).filter(|_| !self.gamescope)?;
        Some((path, self.service.view().rev))
    }

    /// Where the folder of a mod is, by the service's word.
    pub(super) fn folder_path(&self, row: &ModRow) -> Option<PathBuf> {
        let path = row
            .untrusted_metadata
            .get("path")
            .and_then(serde_json::Value::as_str)?;
        let path = PathBuf::from(path);
        Some(if path.is_absolute() {
            path
        } else {
            self.service.hello()?.root.join("profiles").join(path)
        })
    }

    fn info(&self, ui: &mut egui::Ui, row: &ModRow, entry: Option<&LibraryEntry>) {
        let files = match entry {
            Some(entry) => format!(
                "{} in all. kjk keeps them in the library.",
                count(entry.files as usize, "file")
            ),
            None => "kjk reads this mod from its own folder.".into(),
        };
        fact(ui, "Files", &[files]);
        let history = &self.service.view().history;
        let lines: Vec<&HistoryLine> = history_of(history, &row.name).take(12).collect();
        section_label(ui, "History");
        if lines.is_empty() {
            widgets::muted(ui, "No change in the recent history names this mod.");
        }
        for line in lines {
            super::activity_panel::log_line(ui, line, &[]);
        }
    }

    fn inspector_act(&mut self, ctx: &egui::Context, listing: &Listing, row: &ModRow, act: Act) {
        let name = row.name.clone();
        match act {
            Act::Close => self.close_side(),
            Act::Tab(tab) => self.mods.tab = tab,
            Act::Switch(on) => self.switch_mods(listing, vec![name], on),
            Act::Remove => self.remove_mods(vec![name]),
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
            Act::Fix(press) => self.do_fix(press),
            Act::Select(other) => {
                self.mods.selection.click(&other);
                self.mods.scroll_to = Some(other);
            }
            Act::OpenFolder(folder) => self.open_mod_folder(ctx, &folder, row.title()),
            Act::OpenStudio(folder) => self.open_studio(ctx, Some((&folder, row.title()))),
            Act::ShowInCreate => {
                if let Some(folder) = self.folder_path(row) {
                    self.show_in_create(folder);
                }
            }
            Act::MoreCards => self.mods.cards.1 += CARDS,
        }
    }

    /// Closes the right panel. Beside the list, the inspector remembers that
    /// it is closed. Over the list, closing only brings the list back. The
    /// marks of Review go with the panel.
    pub(super) fn close_side(&mut self) {
        let row = (self.mods.selection.focus()).map(|name| row_id("mod", name));
        self.nav.closes_view(row);
        self.mods.reviewing = None;
        let over = std::mem::take(&mut self.mods.side_over);
        match self.mods.side {
            Some(Side::Inspector) if !over => self.set_inspector(false),
            _ => {
                let inspector = self.config.mods_inspector.unwrap_or(true);
                self.mods.side = inspector.then_some(Side::Inspector);
            }
        }
    }
}

/// Where else the player can see a mod.
struct Places {
    /// The mod's folder, which the player can open.
    folder: Option<PathBuf>,
    /// The mod's folder when kjk Studio can open it, and why it cannot now.
    studio: Option<PathBuf>,
    cannot_studio: Option<String>,
    /// Whether Create lists the mod.
    create: bool,
}

/// What the mod is, what it needs and where it came from, then its buttons.
fn overview(
    ui: &mut egui::Ui,
    layout: &Layout,
    row: &ModRow,
    entry: Option<&LibraryEntry>,
    places: Places,
    acts: &mut Vec<Act>,
) {
    if let Some(entry) = entry {
        let files = count(entry.files as usize, "file");
        let size = crate::size::size(entry.bytes);
        fact(ui, "Size", &[format!("{files}, {size}")]);
    }
    fact(ui, "Needs", &needs(layout, row));
    let unknown = "kjk does not know where this mod came from.";
    let source = match entry.map(LibraryEntry::source) {
        Some(Some(source)) => quoted(source),
        None if layout.is_mine(row) => "My mods".into(),
        _ => unknown.into(),
    };
    fact_with(ui, "Source", &[source], |ui| {
        if places.create && widgets::text_button(ui, "Show in Create").clicked() {
            acts.push(Act::ShowInCreate);
        }
    });
    let added = (entry.filter(|entry| entry.added > 0))
        .and_then(|entry| chrono::DateTime::from_timestamp(entry.added as i64, 0));
    if let Some(added) = added {
        fact(ui, "Added", &[added.format("%-d %B %Y").to_string()]);
    }
    ui.add_space(theme::SPACE_3);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(theme::SPACE_2);
        let words = if row.enabled { "Turn off" } else { "Turn on" };
        if widgets::compact_button(ui, words).clicked() {
            acts.push(Act::Switch(!row.enabled));
        }
        if widgets::compact_button(ui, "Remove").clicked() {
            acts.push(Act::Remove);
        }
        if let Some(folder) = places.studio {
            let open = |ui: &mut egui::Ui| widgets::compact_button(ui, studio::OPEN_IN_STUDIO);
            if studio::unless(ui, places.cannot_studio, open).clicked() {
                acts.push(Act::OpenStudio(folder));
            }
        }
        if let Some(folder) = places.folder {
            if widgets::compact_button(ui, "Open folder").clicked() {
                acts.push(Act::OpenFolder(folder));
            }
        }
    });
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
        let about = option.description.as_deref();
        if radio(ui, i, &option.name, about, on, i == 0).clicked() && !on {
            acts.push(Act::Option(option.name.clone()));
        }
    }
    ui.add_space(theme::SPACE_2);
    widgets::muted(
        ui,
        "kjk applies the new option the next time the game starts.",
    );
}

/// A card for each issue that names the mod, `cards` of them at first.
fn conflicts_tab(
    ui: &mut egui::Ui,
    layout: &Layout,
    row: &ModRow,
    cards: usize,
    acts: &mut Vec<Act>,
) {
    let issues: Vec<&Issue> = layout.issues_of(&row.name).collect();
    if issues.is_empty() {
        widgets::muted(
            ui,
            "This mod has no conflicts with the other mods of the profile.",
        );
        return;
    }
    for issue in issues.iter().take(cards) {
        egui::Frame::new()
            .fill(theme::SURFACE)
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
            .inner_margin(egui::Margin::symmetric(theme::SPACE_3 as i8, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = theme::SPACE_1;
                conflict_card(ui, layout, row, issue, acts);
            });
        ui.add_space(theme::SPACE_2);
    }
    let hidden = issues.len().saturating_sub(cards);
    if hidden > 0 {
        let words = format!("Show {}", count(hidden.min(CARDS), "more conflict"));
        if widgets::compact_button(ui, &words).clicked() {
            acts.push(Act::MoreCards);
        }
    }
}

fn conflict_card(
    ui: &mut egui::Ui,
    layout: &Layout,
    row: &ModRow,
    issue: &Issue,
    acts: &mut Vec<Act>,
) {
    let files = issue.files();
    let file_count = issue.file_count();
    let single_file = (file_count == 1).then(|| files.first().copied()).flatten();
    let (head, style) = match (single_file, file_count) {
        (Some(file), _) => (file.to_string(), Text::Mono),
        (None, n) if n > 1 => (count(n, "file"), Text::Body),
        _ => (issue.title().to_string(), Text::Body),
    };
    let can_prefer = layout.can_prefer(issue, &row.name);
    // The code stands at the right end, and the title wraps in the room that
    // the code leaves.
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_2;
        let code = widgets::width(ui, &issue.code, Text::Mono) + theme::SPACE_2;
        let room = egui::vec2((ui.available_width() - code).max(0.0), 0.0);
        ui.allocate_ui_with_layout(room, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(room.x);
            widgets::wrapped(ui, head, style, theme::INK);
        });
        ui.label(widgets::text(&issue.code, Text::Mono, theme::INK_FAINT));
    });
    if file_count > 0 {
        widgets::wrapped(ui, issue.title(), Text::Label, theme::INK);
    }
    if let Some(body) = issue.body() {
        widgets::wrapped(ui, body, Text::Label, theme::INK_MUTED);
    } else if let Some(winner) = layout.winner(issue).filter(|_| issue.replaces()) {
        let words = format!("kjk uses the file of {}.", quoted(layout.title(winner)));
        widgets::wrapped(ui, words, Text::Label, theme::INK_MUTED);
    }
    if file_count > 1 && !files.is_empty() {
        ui.add_space(theme::SPACE_1);
        for file in files.iter().take(FILES_SHOWN_IN_CARD) {
            if file_line(ui, file, can_prefer) {
                acts.push(Act::Prefer((*file).to_string()));
            }
        }
        if file_count > FILES_SHOWN_IN_CARD {
            let more = format!("And {} more.", file_count - FILES_SHOWN_IN_CARD);
            ui.label(widgets::text(more, Text::Label, theme::INK_FAINT));
        }
    }
    let prefer = single_file.filter(|_| can_prefer);
    // The button for the one file does the same as this fix.
    let same = |fix: &Fix| {
        prefer.is_some() && fix.commands.len() == 1 && fix.commands[0].starts_with("prefer ")
    };
    let mut fixes = issue.presses();
    fixes.retain(|(fix, _)| !same(fix));
    let other = (issue.mods.iter()).find(|m| **m != row.name && layout.row(m).is_some());
    if prefer.is_none() && fixes.is_empty() && other.is_none() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(theme::SPACE_2, theme::SPACE_1);
        if let Some(file) = prefer {
            if widgets::compact_button(ui, USE_FILE).clicked() {
                acts.push(Act::Prefer(file.to_string()));
            }
        }
        for (fix, press) in fixes {
            if fix_button(ui, &fix.label).clicked() {
                acts.push(Act::Fix(press));
            }
        }
        if let Some(other) = other {
            let words = format!("Show {}", quoted(layout.title(other)));
            let words = widgets::cut_to(ui, &words, Text::Label, ui.max_rect().width());
            if widgets::text_button(ui, &words).clicked() {
                acts.push(Act::Select(other.clone()));
            }
        }
    });
}

/// A file of a conflict, with a button that makes kjk use this mod's copy
/// when `can_prefer`. Returns true when the player pressed it.
fn file_line(ui: &mut egui::Ui, file: &str, can_prefer: bool) -> bool {
    let mut pressed = false;
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if can_prefer {
                pressed = widgets::text_button(ui, USE_FILE)
                    .tip("kjk uses this mod's copy of the file.")
                    .clicked();
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let words = widgets::text(file, Text::Mono, theme::INK_MUTED);
                ui.add(egui::Label::new(words).truncate());
            });
        });
    });
    pressed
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
                closed |= back_button(ui);
                ui.add_space(theme::SPACE_2);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if !back {
                        closed |= widgets::ghost_button(ui, "×", None).tip("Close").clicked();
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if !back {
                            // The title's first line has its middle where
                            // the button's "×" has it.
                            let title = widgets::x_middle(ui, Text::Heading);
                            ui.add_space((theme::COMPACT / 2.0 - title).max(0.0));
                        }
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

/// The `← Mod list` button, which gets the focus of a controller when the
/// view opens.
pub(super) fn back_button(ui: &mut egui::Ui) -> bool {
    let button = widgets::edge_button(ui, "← Mod list");
    nav::register(ui, &button, nav::Role::Landing, false);
    button.clicked()
}

/// The panel's room: 12 pixels above and below, 16 at each side.
pub(super) fn pad(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    pad_to(ui, theme::SPACE_4, add);
}

/// The room of [`pad`] with `right` at the right side.
pub(super) fn pad_to(ui: &mut egui::Ui, right: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: theme::SPACE_4 as i8,
            right: right as i8,
            top: theme::SPACE_3 as i8,
            bottom: theme::SPACE_3 as i8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(theme::SPACE_2, theme::SPACE_1);
            add(ui);
        });
}

/// A fact: a label in `INK_FAINT`, its sentences, each one on a line of its
/// own, and a hairline below them.
pub(super) fn fact(ui: &mut egui::Ui, label: &str, lines: &[String]) {
    fact_with(ui, label, lines, |_| {});
}

/// A fact with the controls of `add` below its lines.
fn fact_with(ui: &mut egui::Ui, label: &str, lines: &[String], add: impl FnOnce(&mut egui::Ui)) {
    ui.label(widgets::text(label, Text::Label, theme::INK_FAINT));
    for line in lines {
        body(ui, line);
    }
    add(ui);
    ui.add_space(6.0);
    widgets::hairline(ui);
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

/// A radio row: a ring, the option's name, `Recommended` after the first
/// one, and its description below in `INK_FAINT`. Long names continue on a
/// new line. `id` tells this row apart from the other radio rows of the
/// page, because two options can have the same name.
pub(super) fn radio(
    ui: &mut egui::Ui,
    id: impl egui::AsIdSalt,
    name: &str,
    description: Option<&str>,
    on: bool,
    recommended: bool,
) -> egui::Response {
    let response = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_2;
            let size = egui::vec2(widgets::RING, 20.0);
            let (circle, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            widgets::paint_ring(ui.painter(), circle.center(), on);
            let room = egui::vec2(ui.available_width(), 0.0);
            ui.allocate_ui_with_layout(room, egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(room.x);
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut job = egui::text::LayoutJob::default();
                let format = |style, color| egui::TextFormat::simple(theme::font(style), color);
                job.append(&plain(name), 0.0, format(Text::Body, theme::INK));
                if recommended {
                    let muted = format(Text::Label, theme::INK_MUTED);
                    job.append("Recommended", theme::SPACE_2, muted);
                }
                ui.add(egui::Label::new(job).wrap());
                if let Some(description) = description.filter(|d| !d.trim().is_empty()) {
                    widgets::wrapped(ui, description, Text::Label, theme::INK_FAINT);
                }
            });
        })
        .response;
    let response = ui
        .interact(
            response.rect,
            ui.scope_id().with(("radio", id)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    widgets::focus_outline(ui, &response);
    widgets::name_choice(&response, on, name);
    ui.add_space(theme::SPACE_1);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_list::Filter;
    use crate::service::view::{Health, Listing};
    use std::collections::BTreeSet;
    use std::sync::Arc;

    #[test]
    fn a_folder_with_a_mod_toml_is_a_kjk_mod() {
        for (kind, title_from, mine, words) in [
            ("mod_folder", Some("mod_toml"), false, "kjk mod"),
            ("mod_folder", Some("file_name"), false, "Plain files"),
            // An older kjk does not say where the title is from.
            ("mod_folder", None, false, "Plain files"),
            ("mod_folder", Some("mod_toml"), true, "My mod"),
            ("kjkmod", Some("mod_toml"), false, "kjk mod"),
            ("tsl_patch", Some("file_name"), false, "Patcher"),
            ("workshop", Some("file_name"), false, "Workshop"),
        ] {
            let row = ModRow {
                kind: kind.into(),
                title_from: title_from.map(String::from),
                ..ModRow::default()
            };
            assert_eq!(kind_words(&row, mine), words, "{kind} {title_from:?}");
        }
    }

    #[test]
    fn needs_says_when_kjk_cannot_find_the_game() {
        for (game, state, words) in [
            ("k1", "ready", "KOTOR is installed."),
            ("k1", "cant_start", "kjk cannot find the KOTOR folder."),
            ("tsl", "cant_start", "kjk cannot find the KOTOR II folder."),
        ] {
            let listing = Listing {
                game: game.into(),
                health: Health {
                    state: state.into(),
                    ..Health::default()
                },
                mods: vec![ModRow::default()],
                ..Listing::default()
            };
            let layout = Layout::new(
                Arc::new(listing),
                &Filter::default(),
                &BTreeSet::new(),
                Default::default(),
            );
            assert_eq!(needs(&layout, &layout.listing.mods[0]), [words]);
        }
    }
}
