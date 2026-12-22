//! The Mods tab's list (section 6.3 of `docs/mod-manager-plan.md` in kjk):
//! the filter strip, the alert bar, the list header and the rows.
//! `crate::mod_list` decides which rows there are and what each edit sends.
//! This module draws the rows, reads the pointer and the keys, and sends the
//! player's edits to the mod service.

use super::ask::Held;
use super::mods::NameDialog;
use super::*;
use crate::kept::Kept;
use crate::mod_list::{self as list, Chip, KeyAction, Line, Partner};
use crate::service::names::quoted;
use crate::service::view::{actor_name, count, Change, Issue, Listing, ModRow};
use crate::service::{Edit, Query};
use serde_json::{json, Value};
use std::collections::{BTreeSet, VecDeque};
use std::time::Instant;

/// The most characters of a fix button's label. The plan keeps fix labels
/// short, because a button does not wrap its words.
const FIX_LABEL: usize = 28;

/// How many change messages the list keeps, to tell who changed a row.
const CHANGES_KEPT: usize = 64;
/// The width of a right-click menu.
const MENU_WIDTH: f32 = 220.0;
/// How near the list's top or bottom edge a drag scrolls the list, and how
/// far it scrolls on each frame.
const DRAG_EDGE: f32 = 24.0;
const DRAG_SCROLL: f32 = 8.0;
/// The room on the left of the list's rows and on their right.
const LIST_LEFT: f32 = 8.0;
const LIST_RIGHT: f32 = 12.0;
/// How far the drop line is drawn above a row's top.
const DROP_LINE: f32 = 2.0;

/// The change the window makes in its own copy of the list while the
/// service has not answered an edit.
pub(super) type Local = Box<dyn FnOnce(&mut Listing)>;

/// The Mods tab's own state.
#[derive(Default)]
pub(super) struct ModsView {
    pub(super) filter: list::Filter,
    pub(super) selection: list::Selection,
    /// Whether Game setup shows each part of the game.
    setup_open: bool,
    flashes: list::Flashes,
    /// The list as the window showed it last, to find the rows that a new
    /// list changes.
    pub(super) seen: Option<Arc<Listing>>,
    /// Everything that the list is drawn from, worked out again only when
    /// the list, the filter or the folds change.
    layout: Arc<list::Layout>,
    /// The newest change messages, oldest first.
    changes: Vec<Change>,
    /// Whether the alert card is open, and which issue it shows.
    pub(super) alert_open: bool,
    alert_page: usize,
    /// Whether a menu of a button was open when the frame began. egui closes
    /// it on Escape before the list reads the keys, and that key press must
    /// not close anything else.
    popup_open: bool,
    drag: Option<Drag>,
    menu: Option<Menu>,
    /// The open profile dialog.
    pub(super) dialog: Option<super::mods::NameDialog>,
    /// A change to a locked profile, while the launcher asks the player.
    pub(super) locked: Option<ask::LockedAsk>,
    /// The locked profiles that the player agreed to change in this session.
    pub(super) unlocked: BTreeSet<String>,
    /// The undo and redo keys that wait until the service answered the
    /// player's last change. The value is true for an undo.
    pub(super) steps: VecDeque<bool>,
    /// The notice about a deleted profile, and the revision before it went,
    /// until the service answers.
    pub(super) deleted: Option<(String, u64)>,
    /// A profile the player made, which becomes the active one once the
    /// service lists it: its game, and the slugs that were there before.
    pub(super) activate: Option<(String, BTreeSet<String>, Instant)>,
    /// Puts the focus in the search field on the next frame.
    focus_search: bool,
    /// A mod whose row the list scrolls into view.
    pub(super) scroll_to: Option<String>,
    /// The list's scroll offset and height on the last frame.
    scrolled: (f32, f32),
    /// The top of the list's first line on the last frame, on the screen.
    list_top: f32,
    /// The scroll offset that a drag at the list's edge asks for.
    drag_scroll: Option<f32>,
    /// Opens the profile menu on the next frame.
    pub(super) profile_menu: bool,
    /// The picture setup of `KJK_LAUNCHER_LIST`, until the list loads.
    pub(super) setup: Option<shot::ListSetup>,
    /// Whether the picture waits for a row to flash, which
    /// `KJK_LAUNCHER_LIST=flash` asks for.
    pub(super) wait_flash: bool,
    /// The right panel, when it is open.
    pub(super) side: Option<inspector::Side>,
    /// Whether the player opened the right panel over the list. In a narrow
    /// window the list comes first, and the panel shows only then.
    pub(super) side_over: bool,
    /// Whether the folder of the mod in the inspector exists, by the folder
    /// and the revision at which the launcher looked for it.
    pub(super) folder: Kept<(PathBuf, u64), bool>,
    /// How many conflict cards the inspector shows, and for which mod.
    pub(super) cards: (String, usize),
    pub(super) tab: inspector::InspectorTab,
    /// The full-pane view that replaces the list, when one is open.
    pub(super) pane: Option<panes::Pane>,
    pub(super) library: panes::LibraryView,
    pub(super) sheet: Option<add_sheet::Sheet>,
    pub(super) approval: activity_panel::Approval,
    pub(super) undo_ask: Option<ask::UndoAsk>,
    /// The profile and the revisions that Review marks in the Activity
    /// panel, until the panel closes.
    pub(super) reviewing: Option<(String, Vec<u64>)>,
    /// The mods whose changes from while the launcher was closed are not
    /// reviewed, and the profile and revisions that they come from.
    unreviewed: ((String, Vec<u64>), HashSet<String>),
    /// The Mods page of Settings.
    pub(super) folders: settings::FoldersPage,
    /// A library mod that the player wants to delete from disk.
    pub(super) delete: Option<crate::service::view::LibraryEntry>,
    /// The game whose profile a Library add went to, until kjk answers.
    pub(super) added_elsewhere: Option<String>,
    /// The `(profile, rev, trimmed_query)` of the last `files` search sent.
    file_search_key: Option<(String, u64, String)>,
}

impl ModsView {
    /// The Mods tab's state, with the inspector open when the player left
    /// it open.
    pub(super) fn new(inspector: bool) -> ModsView {
        let setup = shot::list();
        ModsView {
            wait_flash: setup.flash,
            side: inspector.then_some(inspector::Side::Inspector),
            setup: (setup != shot::ListSetup::default()).then_some(setup),
            ..ModsView::default()
        }
    }

    /// Whether a dialog or the add sheet is open over the tab.
    pub(super) fn dialog_open(&self) -> bool {
        self.dialog.is_some()
            || self.locked.is_some()
            || self.sheet.is_some()
            || self.undo_ask.is_some()
            || self.delete.is_some()
    }

    /// Closes what belongs to the profile that Mods showed before: its
    /// dialogs, its menu, a drag and the selection. The add sheet and the
    /// marks of Review stay when they are for the profile `next`. The marks
    /// also stay until the launcher knows which profile is next.
    fn leave_profile(&mut self, next: Option<&str>) {
        self.sheet = self.sheet.take().filter(|sheet| sheet.stays_for(next));
        self.dialog = None;
        self.locked = None;
        self.undo_ask = None;
        self.steps.clear();
        self.menu = None;
        self.drag = None;
        self.selection.clear();
        self.alert_open = false;
        self.alert_page = 0;
        self.approval.shown = None;
        self.reviewing =
            (self.reviewing.take()).filter(|(profile, _)| next.is_none_or(|next| next == profile));
    }
}

/// Mods dragged with the pointer.
struct Drag {
    names: BTreeSet<String>,
    /// The mod above which they would go, or `None` for the bottom.
    before: Option<String>,
}

/// An open right-click menu: where it opened, and for which mods. A group's
/// menu keeps the names of its mods, because the places in the load order
/// can change while the menu is open.
enum Menu {
    Row {
        at: egui::Pos2,
        name: String,
        /// The mod's folder, when it exists.
        folder: Option<PathBuf>,
    },
    Group {
        at: egui::Pos2,
        key: String,
        mods: Vec<String>,
    },
}

/// What the player did on a row, handled after the list is drawn.
enum RowEvent {
    Click(String, egui::Modifiers),
    Menu(String, egui::Pos2),
    Check(String),
    Pin(String),
    DragStart(String),
    Fold(String),
    GroupSwitch(Line, bool),
    GroupMenu(Line, egui::Pos2),
    Setup,
    Part(&'static str, bool),
    AddMod,
}

/// What the list draws with, worked out once per frame.
struct Shown<'a> {
    layout: &'a list::Layout,
    game: &'a str,
    filtering: bool,
    now: Instant,
}

impl Ready {
    /// The game that the Mods tab shows.
    pub(super) fn mods_game(&self) -> Game {
        (self.config.mods_game.as_deref())
            .and_then(Game::from_key)
            .filter(|game| *game != Game::Ja)
            .unwrap_or(Game::K1)
    }

    /// Follows the list on every frame. It keeps the newest change
    /// messages, starts the flash of the rows that another program changed,
    /// and forgets selected mods that are gone.
    pub(super) fn track_list(&mut self, ctx: &egui::Context, changes: &[Change]) {
        let game = self.mods_game().key();
        let mods = &mut self.mods;
        mods.changes.extend(changes.iter().cloned());
        let extra = mods.changes.len().saturating_sub(CHANGES_KEPT);
        mods.changes.drain(..extra);
        let now = Instant::now();
        if mods.flashes.prune(now) {
            ctx.request_repaint();
        }
        let view = self.service.view();
        let Some(listing) = view.listing.clone() else {
            // A service that starts again loads the same profile, whose
            // dialogs then stay open.
            let gone = mods.seen.as_ref().is_some_and(|seen| {
                seen.game != game || (view.loaded && view.active(game) != Some(&seen.profile))
            });
            if gone {
                mods.seen = None;
                mods.leave_profile(None);
            }
            return;
        };
        let seen = mods.seen.take();
        if seen
            .as_ref()
            .is_some_and(|seen| Arc::ptr_eq(seen, &listing))
        {
            mods.seen = seen;
            return;
        }
        match &seen {
            Some(seen) if seen.profile == listing.profile => {
                let (from, to) = (seen.rev, listing.rev);
                let changed = list::others_change(&mods.changes, &listing.profile, from, to);
                if let Some(change) = changed {
                    let rows = list::flashed_mods(
                        &mods.changes,
                        &listing.profile,
                        from,
                        to,
                        seen,
                        &listing,
                    );
                    mods.flashes.start(&rows, change, now);
                    mods.wait_flash = false;
                    let typing = ctx.memory(|m| m.has_focus(search_id()));
                    if mods.drag.is_none() && !typing {
                        mods.scroll_to = rows.first().cloned();
                    }
                    ctx.request_repaint();
                }
            }
            _ => mods.leave_profile(Some(&listing.profile)),
        }
        mods.selection.retain(&listing);
        mods.seen = Some(listing);
    }

    /// Sends an edit of the shown profile's mods as the player. The window
    /// shows it at once with `local`. A locked profile asks the player first.
    pub(super) fn edit_mods(&mut self, edit: Edit, local: Local) {
        if matches!(&edit, Edit::Commands(commands) if commands.is_empty()) {
            return;
        }
        if let Some(profile) = self.shown_profile() {
            self.change(&[profile], Held::Edit(edit, local));
        }
    }

    /// Sends `commands` with the change `local`.
    pub(super) fn edit_commands(
        &mut self,
        commands: Vec<Value>,
        local: impl FnOnce(&mut Listing) + 'static,
    ) {
        self.edit_mods(Edit::Commands(commands), Box::new(local));
    }

    /// The Mods tab while the service answers: the header, then the list.
    pub(super) fn mods_view(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        self.mods.popup_open = egui::Popup::is_any_open(ui.ctx());
        self.mods_header(ui);
        let Some(listing) = self.service.view().listing.clone() else {
            self.mods_without_list(ui);
            return;
        };
        self.apply_list_setup(&listing);
        self.update_file_search(&listing);
        let layout = self.keep_layout(&listing);
        if let Some(pane) = self.mods.pane {
            self.full_pane(ui, pane, &layout);
            self.pane_keys(ui.ctx());
            return;
        }
        let narrow = ui.ctx().content_rect().width() < theme::MODS_NARROW;
        if self.mods_side(ui, &layout, narrow) {
            self.side_keys(ui.ctx());
            return;
        }
        let frame = Shown {
            layout: &layout,
            game: self.mods_game().name(),
            filtering: self.mods.filter.active(),
            now: Instant::now(),
        };
        self.filter_strip(ui, &frame);
        self.alert_slot(ui, &frame);
        self.list_header(ui, &frame);
        let events = if layout.lines.total == 0 && !frame.filtering {
            self.empty_list(ui, &frame)
        } else {
            self.list_rows(ui, &frame)
        };
        self.row_events(ui.ctx(), &frame, events);
        self.list_keys(ui.ctx(), &frame);
        self.row_menu(ui.ctx(), &frame);
        self.keep_dragging(ui.ctx(), &frame);
    }

    /// The layout of `listing`, which stays the same until the list, the
    /// filter or the folds change, and the mods that Review is about.
    fn keep_layout(&mut self, listing: &Arc<Listing>) -> Arc<list::Layout> {
        let none = BTreeSet::new();
        let folded = (self.config.mods_folded.get(&listing.profile)).unwrap_or(&none);
        let mods = &mut self.mods;
        let open = mods.setup_open || listing.health.cant_start();
        if !mods.layout.fits(listing, &mods.filter, folded, open) {
            mods.layout = Arc::new(list::Layout::new(
                listing.clone(),
                &mods.filter,
                folded,
                open,
            ));
        }
        let marked = match &mods.reviewing {
            Some((profile, revs)) if *profile == listing.profile => revs.as_slice(),
            _ => &[],
        };
        let revs: Vec<u64> = (self.catch_up.iter())
            .filter(|line| line.touches(&listing.profile))
            .map(|line| line.rev)
            .chain(marked.iter().copied())
            .collect();
        let key = (listing.profile.clone(), revs);
        if mods.unreviewed.0 != key {
            let history = &self.service.view().history;
            let touched = (self.catch_up.iter().chain(history))
                .filter(|line| key.1.contains(&line.rev))
                .flat_map(|line| line.mods.iter().flatten().cloned())
                .collect();
            mods.unreviewed = (key, touched);
        }
        mods.layout.clone()
    }

    /// Sends the `files` search query once per `(profile, rev, trimmed_query)`
    /// while the service supports `file_search` and the search has at least
    /// two characters.
    fn update_file_search(&mut self, listing: &Listing) {
        if let Some(answer) = self.service.take_answer(Query::Files) {
            self.mods.filter.file_matches.clear();
            if let Ok(value) = answer {
                if let Some(matches) = value.get("matches").and_then(Value::as_array) {
                    for entry in matches {
                        if let Some(name) = entry.get("mod").and_then(Value::as_str) {
                            self.mods.filter.file_matches.insert(name.to_string());
                        }
                    }
                }
            }
        }
        let trimmed = self.mods.filter.search.trim().to_string();
        if !self.service.has("file_search") || trimmed.chars().count() < 2 {
            if self.mods.file_search_key.take().is_some() {
                self.service.cancel(Query::Files);
                self.mods.filter.file_matches.clear();
            }
            return;
        }
        let key = (listing.profile.clone(), listing.rev, trimmed.clone());
        if self.mods.file_search_key.as_ref() != Some(&key) {
            self.mods.filter.file_matches.clear();
            self.mods.file_search_key = Some(key);
            self.service.query(
                Query::Files,
                json!({
                    "op": "files",
                    "profile": listing.profile,
                    "query": trimmed,
                }),
            );
        }
    }

    /// The list has not come yet, or the game has no active profile.
    fn mods_without_list(&mut self, ui: &mut egui::Ui) {
        let game = self.mods_game();
        let view = self.service.view();
        let words = if view.active(game.key()).is_some() {
            "Loading the mod list…".to_string()
        } else if view.profiles_of(game.key()).next().is_some() {
            format!(
                "No profile of {} is active. Choose one in the menu above.",
                game.name()
            )
        } else {
            format!(
                "Choose the {} folder in Setup to manage its mods.",
                game.name()
            )
        };
        margin(ui, |ui| widgets::muted(ui, words));
    }

    /// Applies `KJK_LAUNCHER_LIST` once the list has loaded.
    fn apply_list_setup(&mut self, listing: &Listing) {
        let Some(setup) = self.mods.setup.take() else {
            return;
        };
        for name in &setup.select {
            if listing.find(name).is_some() {
                self.mods.selection.toggle(name);
            }
        }
        if let Some(name) = setup.menu.filter(|name| listing.find(name).is_some()) {
            if !self.mods.selection.contains(&name) {
                self.mods.selection.click(&name);
            }
            self.mods.menu = Some(Menu::Row {
                at: egui::pos2(320.0, 300.0),
                name,
                folder: None,
            });
        }
        if let Some(words) = setup.search {
            self.mods.filter.search = words;
        }
        self.mods.alert_open = setup.alert;
        self.mods.profile_menu = setup.profiles;
    }

    /// The filter strip: All, Issues with its count, the sub-filter, the
    /// Filter menu and the search field.
    fn filter_strip(&mut self, ui: &mut egui::Ui, frame: &Shown) {
        let flagged = frame.layout.flagged;
        let count_color = if frame.layout.listing.health.problems > 0 {
            theme::ERROR
        } else {
            theme::WARN
        };
        strip(ui, theme::FILTER_STRIP, |ui, rect| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_4;
            for (tab, words) in [(list::Tab::All, "All"), (list::Tab::Issues, "Issues")] {
                let count =
                    (tab == list::Tab::Issues && flagged > 0).then_some((flagged, count_color));
                let on = self.mods.filter.tab == tab;
                if underline_tab(ui, rect, words, count, on).clicked() {
                    self.mods.filter.tab = tab;
                }
            }
            if let Some(only) = self.mods.filter.only {
                let pill = widgets::compact_button(ui, &format!("{} ×", only.label()))
                    .on_hover_text("Show every mod again.");
                if pill.clicked() {
                    self.mods.filter.only = None;
                }
            }
            self.filter_menu(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.search_field(ui);
            });
        });
    }

    /// `Filter ▾` and its menu of sub-filters.
    fn filter_menu(&mut self, ui: &mut egui::Ui) {
        let response = menu_button(ui, "Filter", theme::INK_FAINT);
        egui::Popup::from_toggle_button_response(&response)
            .frame(widgets::raised_frame())
            .width(MENU_WIDTH)
            .align(egui::RectAlign::BOTTOM_START)
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for only in list::Only::ALL {
                    let on = self.mods.filter.only == Some(only);
                    if menu_item(ui, only.label(), "", on, true).clicked() {
                        self.mods.filter.only = (!on).then_some(only);
                    }
                }
            });
    }

    /// The search field, `SEARCH_WIDTH` wide, with a clear button while it
    /// has words.
    fn search_field(&mut self, ui: &mut egui::Ui) {
        let clear = !self.mods.filter.search.is_empty();
        let hint = if self.service.has("file_search") {
            "Search mods or files"
        } else {
            "Search mods"
        };
        let size = egui::vec2(theme::SEARCH_WIDTH, theme::COMPACT);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter().rect(
            rect,
            egui::CornerRadius::same(theme::RADIUS_MD),
            theme::SURFACE,
            egui::Stroke::new(theme::HAIRLINE, theme::LINE),
            egui::StrokeKind::Inside,
        );
        let mut inner = rect.shrink2(egui::vec2(theme::SPACE_2, 0.0));
        if clear {
            let sign = egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::right_to_left(egui::Align::Center));
            let clear = ui.scope_builder(sign, |ui| widgets::text_button(ui, "×"));
            inner.max.x = clear.inner.rect.left() - theme::SPACE_1;
            if clear.inner.clicked() {
                self.mods.filter.search.clear();
            }
        }
        // The field puts its words at its top, so it starts where the
        // middle of the small letters is in the middle of the box.
        inner.min.y = rect.center().y - widgets::x_middle(ui, Text::Label);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            let width = ui.available_width();
            let field = egui::TextEdit::singleline(&mut self.mods.filter.search)
                .id(search_id())
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::ZERO)
                .font(theme::font(Text::Label))
                .text_color(theme::INK)
                .hint_text(widgets::text(hint, Text::Label, theme::INK_FAINT))
                .desired_width(width);
            let response = ui.add(field);
            if std::mem::take(&mut self.mods.focus_search) {
                response.request_focus();
            }
        });
    }

    /// The slot above the list: the open alert card, the card about changes
    /// made while the launcher was closed, the line about kjk running, or
    /// the alert bar. One of them shows at a time.
    fn alert_slot(&mut self, ui: &mut egui::Ui, frame: &Shown) {
        let (listing, order) = (&frame.layout.listing, &frame.layout.alerts);
        self.mods.alert_open &= !order.is_empty();
        self.mods.alert_page = self.mods.alert_page.min(order.len().saturating_sub(1));
        let open = self.mods.alert_open;
        let missed = (self.catch_up.iter()).any(|line| line.touches(&listing.profile));
        if !open && self.has_plan(listing) {
            self.approval_banner(ui, listing);
        } else if !open && missed {
            self.catch_up_banner(ui, listing);
        } else if !open && self.game_running() {
            let words = self.running_words(Some(self.mods_game()));
            slot(ui, |ui| {
                bordered(ui, theme::SURFACE, theme::LINE, |ui| {
                    bar_line(ui, |ui| {
                        widgets::dot(ui, theme::OK);
                        ui.label(widgets::text(words, Text::Label, theme::INK));
                    });
                });
            });
        } else if open {
            let issue = &listing.issues[order[self.mods.alert_page]];
            slot(ui, |ui| self.alert_card(ui, issue, order.len()));
        } else if let Some(first) = order.first() {
            let issue = &listing.issues[*first];
            let mut clicked = false;
            slot(ui, |ui| {
                clicked = self.alert_bar(ui, issue, order.len()).clicked();
            });
            if clicked {
                self.mods.alert_open = true;
                self.mods.alert_page = 0;
            }
        }
    }

    /// The collapsed alert bar: a dot, the first issue's sentence and
    /// `1 of N · Show`.
    fn alert_bar(&mut self, ui: &mut egui::Ui, issue: &Issue, count: usize) -> egui::Response {
        let response = bordered(ui, theme::SURFACE, theme::LINE, |ui| {
            bar_line(ui, |ui| {
                widgets::dot(ui, issue_color(issue));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    chevron_after(ui, &format!("1 of {count} · Show"), false);
                    // The sentence starts at the dot, in the room that the
                    // pager leaves.
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(widgets::text(issue.title(), Text::Label, theme::INK))
                                .truncate(),
                        );
                    });
                });
            });
        });
        let response = ui
            .interact(
                response.rect,
                ui.scope_id().with("alert bar"),
                egui::Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        widgets::focus_outline(ui, &response);
        response
    }

    /// The open alert card: one issue at a time, with a pager, its
    /// sentences and its fixes.
    fn alert_card(&mut self, ui: &mut egui::Ui, issue: &Issue, count: usize) {
        let mut fix = None;
        let mut keep = None;
        let mut ignore = None;
        let can_ignore =
            self.service.has("ignore_warnings") && !issue.is_problem() && !issue.mods.is_empty();
        bordered(ui, theme::SURFACE, theme::LINE, |ui| {
            bar_line(ui, |ui| {
                widgets::dot(ui, issue_color(issue));
                let kind = if issue.is_problem() {
                    "Problem"
                } else {
                    "Warning"
                };
                ui.label(widgets::text(kind, Text::Label, theme::INK_BRIGHT));
                if count > 1 {
                    let page = self.mods.alert_page;
                    if widgets::text_button(ui, "‹").clicked() {
                        self.mods.alert_page = (page + count - 1) % count;
                    }
                    ui.label(widgets::text(
                        format!("{} of {count}", page + 1),
                        Text::Label,
                        theme::INK_MUTED,
                    ));
                    if widgets::text_button(ui, "›").clicked() {
                        self.mods.alert_page = (page + 1) % count;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if chevron_after(ui, "Hide", true).clicked() {
                        self.mods.alert_open = false;
                    }
                });
            });
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 28,
                    right: theme::SPACE_3 as i8,
                    top: 2,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = theme::SPACE_1;
                    widgets::wrapped(ui, issue.title(), Text::Body, theme::INK_BRIGHT);
                    if let Some(body) = issue.body() {
                        widgets::wrapped(ui, body, Text::Label, theme::INK_MUTED);
                    }
                    let (keeps, fixes): (Vec<_>, Vec<_>) =
                        issue.fixes.iter().partition(|fix| is_keep(&fix.commands));
                    if fixes.is_empty() && keeps.is_empty() && !can_ignore {
                        return;
                    }
                    ui.add_space(theme::SPACE_1);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = theme::SPACE_2;
                        for each in fixes {
                            if fix_button(ui, &each.label).clicked() {
                                fix = Some(each.commands.clone());
                            }
                        }
                        if !keeps.is_empty() || can_ignore {
                            let more = menu_button(ui, "More", theme::INK);
                            egui::Popup::from_toggle_button_response(&more)
                                .frame(widgets::raised_frame())
                                .width(MENU_WIDTH)
                                .show(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    if let Some(each) = keeps.first() {
                                        if menu_item(ui, "Keep order", "", false, true).clicked() {
                                            keep = Some(each.commands.clone());
                                        }
                                    }
                                    if can_ignore
                                        && menu_item(ui, "Ignore warning", "", false, true)
                                            .clicked()
                                    {
                                        ignore = Some(json!({
                                            "cmd": "ignore",
                                            "code": issue.code,
                                            "mods": issue.mods,
                                        }));
                                    }
                                });
                        }
                    });
                });
        });
        if let Some(lines) = fix.or(keep) {
            self.edit_mods(Edit::Lines(lines), Box::new(|_| {}));
        } else if let Some(command) = ignore {
            self.edit_commands(vec![command], |_| {});
        }
    }

    /// The list header: `#`, `Mod`, the note while a filter hides mods, and
    /// `Sort`.
    fn list_header(&mut self, ui: &mut egui::Ui, frame: &Shown) {
        let mut clear = false;
        strip_bare(ui, theme::COMPACT, |ui, rect| {
            let middle = rect.center().y;
            let number = rect.left() + theme::MOD_NUMBER;
            let painter = ui.painter();
            painter.text(
                egui::pos2(number, middle),
                egui::Align2::RIGHT_CENTER,
                "#",
                theme::font(Text::Label),
                theme::INK_FAINT,
            );
            let name = number + theme::SPACE_2 + theme::MOD_CHECK + theme::SPACE_2;
            widgets::paint_centred(ui, "Mod", Text::Label, theme::INK_FAINT, name, middle);
            let name_end = name + widgets::width(ui, "Mod", Text::Label) + theme::SPACE_4;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = theme::SPACE_3;
                ui.add_enabled_ui(false, |ui| widgets::text_button(ui, "Sort"))
                    .response
                    .on_disabled_hover_text(
                        "Sort waits for kjk's load order rules, which come in a later version.",
                    );
                if frame.filtering {
                    clear = widgets::text_button(ui, "Clear filter").clicked();
                    let note = format!(
                        "Showing {} of {}. Clear the filter to drag mods.",
                        frame.layout.lines.shown,
                        count(frame.layout.lines.total, "mod")
                    );
                    // The note keeps clear of "Mod" on the left.
                    let room = (ui.available_rect_before_wrap().right() - name_end).max(0.0);
                    ui.allocate_ui(egui::vec2(room, ui.available_height()), |ui| {
                        ui.add(
                            egui::Label::new(widgets::text(note, Text::Label, theme::INK_FAINT))
                                .truncate(),
                        );
                    });
                }
            });
        });
        if clear {
            self.mods.filter = list::Filter::default();
        }
    }

    /// The rows of a profile with mods, in a list that draws only the rows
    /// in view.
    fn list_rows(&mut self, ui: &mut egui::Ui, frame: &Shown) -> Vec<RowEvent> {
        let mut area = egui::ScrollArea::vertical()
            .id_salt("mod list")
            .auto_shrink([false, false]);
        if let Some(name) = self.mods.scroll_to.take() {
            if let Some(at) = frame.layout.lines.row_of(&frame.layout.listing, &name) {
                let top = at as f32 * theme::MOD_ROW;
                let (offset, height) = self.mods.scrolled;
                if top < offset || top + theme::MOD_ROW > offset + height {
                    // The row goes to the middle, but the list never
                    // scrolls past its last row.
                    let end = frame.layout.lines.lines.len() as f32 * theme::MOD_ROW - height;
                    let middle = top - (height - theme::MOD_ROW) / 2.0;
                    area = area.vertical_scroll_offset(middle.min(end).max(0.0));
                }
            }
        }
        if let Some(offset) = self.mods.drag_scroll.take().or_else(shot::scroll) {
            area = area.vertical_scroll_offset(offset);
        }
        let mut events = Vec::new();
        let total = frame.layout.lines.lines.len();
        let output = area.show_rows(ui, theme::MOD_ROW, total, |ui, range| {
            let first = range.start;
            for at in range {
                let rect = row_rect(ui);
                if at == first {
                    self.mods.list_top = rect.top() - at as f32 * theme::MOD_ROW;
                }
                self.line(ui, rect, frame, at, &mut events);
            }
            self.drop_line(ui, frame);
        });
        self.mods.scrolled = (output.state.clamped_offset().y, output.inner_rect.height());
        events
    }

    /// Game setup and the drop area of a profile without mods.
    fn empty_list(&mut self, ui: &mut egui::Ui, frame: &Shown) -> Vec<RowEvent> {
        let mut events = Vec::new();
        for at in 0..frame.layout.lines.lines.len() {
            let rect = row_rect(ui);
            self.line(ui, rect, frame, at, &mut events);
        }
        ui.add_space(theme::SPACE_2);
        let width = ui.available_width() - 2.0 * LIST_LEFT;
        ui.horizontal(|ui| {
            ui.add_space(LIST_LEFT);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 96.0), egui::Sense::hover());
            dashed_box(ui.painter(), rect);
            let inner = rect.shrink2(egui::vec2(theme::SPACE_4, 14.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(theme::SPACE_2, theme::SPACE_3);
                    ui.label(widgets::text(
                        "Drop mod files or folders here.",
                        Text::Body,
                        theme::INK_MUTED,
                    ));
                    ui.horizontal(|ui| {
                        let words = (widgets::width(ui, "Add mod", Text::Body)
                            + widgets::width(ui, "Browse collections", Text::Body))
                            + 4.0 * theme::SPACE_4
                            + theme::SPACE_2;
                        ui.add_space(((ui.available_width() - words) / 2.0).max(0.0));
                        if widgets::secondary_button(ui, "Add mod").clicked() {
                            events.push(RowEvent::AddMod);
                        }
                        ui.add_enabled_ui(false, |ui| {
                            widgets::secondary_button(ui, "Browse collections")
                        })
                        .response
                        .on_disabled_hover_text(
                            "Collections come with a later version of the mod manager.",
                        );
                    });
                },
            );
        });
        events
    }

    /// One line of the list in `rect`.
    fn line(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        frame: &Shown,
        at: usize,
        events: &mut Vec<RowEvent>,
    ) {
        let line = &frame.layout.lines.lines[at];
        let id = ui.scope_id().with(("mod line", at));
        match line {
            Line::Setup => self.setup_line(ui, rect, id, frame, events),
            Line::Part(index) => part_line(
                ui,
                rect,
                id,
                frame,
                &frame.layout.listing.mods[*index],
                events,
            ),
            Line::Group {
                key, shown, folded, ..
            } => group_line(ui, rect, id, frame, line, key, *shown, *folded, events),
            Line::Mod { index, number } => {
                self.mod_line(ui, rect, id, frame, *index, *number, events)
            }
        }
    }

    /// The Game setup row: a chevron, "Game setup", the parts of the game
    /// that are on, and the profile's state.
    fn setup_line(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        id: egui::Id,
        frame: &Shown,
        events: &mut Vec<RowEvent>,
    ) {
        let response = ui
            .interact(rect, id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS_SM),
            theme::SURFACE,
        );
        let middle = rect.center().y;
        let open = self.mods.setup_open || frame.layout.listing.health.cant_start();
        let chevron = rect.left() + theme::SPACE_2 + theme::MOD_NUMBER - theme::SIGN / 2.0;
        widgets::paint_fold(painter, egui::pos2(chevron, middle), open, theme::INK_FAINT);
        let left = rect.left() + theme::SPACE_2 + theme::MOD_NUMBER + theme::SPACE_2;
        let title = widgets::paint_centred(
            ui,
            "Game setup",
            Text::Label,
            theme::INK_MUTED,
            left,
            middle,
        );
        let (state, color) = if frame.layout.listing.health.cant_start() {
            ("Can't start", theme::ERROR)
        } else {
            ("Ready", theme::OK)
        };
        let state = painter.text(
            egui::pos2(rect.right() - theme::SPACE_2, middle),
            egui::Align2::RIGHT_CENTER,
            state,
            theme::font(Text::Label),
            color,
        );
        let summary = list::setup_summary(&frame.layout.listing, frame.game);
        let from = title.right() + theme::SPACE_3;
        widgets::paint_centred_within(
            ui,
            &summary,
            Text::Label,
            theme::INK_FAINT,
            from,
            middle,
            state.left() - from - theme::SPACE_3,
        );
        widgets::focus_outline(ui, &response);
        widgets::name(&response, "Game setup");
        if response.clicked() {
            events.push(RowEvent::Setup);
        }
    }

    /// One mod row: its number, its check box, its name, its chip, its
    /// replacement counters, its pin and its drag handle.
    #[allow(clippy::too_many_arguments)]
    fn mod_line(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        id: egui::Id,
        frame: &Shown,
        index: usize,
        number: usize,
        events: &mut Vec<RowEvent>,
    ) {
        let row = &frame.layout.listing.mods[index];
        let name = row.name.as_str();
        let response = ui.interact(rect, id, egui::Sense::CLICK | egui::Sense::DRAG);
        widgets::name_check(&response, row.enabled, row.title());
        let hovered = response.hovered() && self.mods.drag.is_none();
        let pointer = response.hover_pos();
        let middle = rect.center().y;
        let selected = self.mods.selection.contains(name);
        let partner = (self.mods.selection.single())
            .filter(|single| *single != name)
            .and_then(|single| list::partner(&frame.layout.marks, single, name));
        let flash = self.mods.flashes.get(name, frame.now);
        let mark = match (flash, partner) {
            (Some((flash, strength)), _) => Mark::Flash(flash.ai, strength),
            (None, Some(partner)) => Mark::Partner(partner),
            (None, None) if self.mods.unreviewed.1.contains(name) => Mark::Unreviewed,
            (None, None) => Mark::None,
        };
        paint_row_back(ui.painter(), rect, selected, hovered, mark);

        // From the left: the number and the check box.
        let painter = ui.painter();
        let number_right = rect.left() + theme::SPACE_2 + theme::MOD_NUMBER;
        painter.text(
            egui::pos2(number_right, middle),
            egui::Align2::RIGHT_CENTER,
            number.to_string(),
            theme::font(Text::Mono),
            theme::INK_FAINT,
        );
        let check = egui::Rect::from_center_size(
            egui::pos2(
                number_right + theme::SPACE_2 + theme::MOD_CHECK / 2.0,
                middle,
            ),
            egui::Vec2::splat(theme::MOD_CHECK),
        );
        let on_check = pointer.is_some_and(|at| check.expand(theme::SPACE_1).contains(at));
        widgets::paint_check(painter, check, row.enabled, on_check);

        // From the right: the handle, the pin, the counters and the chip.
        let handle = egui::Rect::from_center_size(
            egui::pos2(
                rect.right() - theme::SPACE_2 - theme::MOD_HANDLE / 2.0,
                middle,
            ),
            egui::vec2(theme::MOD_HANDLE, 12.0),
        );
        let handle_color = if frame.filtering {
            theme::INK_FAINT.gamma_multiply(0.12)
        } else if hovered {
            theme::INK_MUTED
        } else {
            theme::INK_FAINT.gamma_multiply(0.24)
        };
        widgets::paint_handle(painter, handle, handle_color);
        let pin = egui::Rect::from_center_size(
            egui::pos2(
                handle.left() - theme::SPACE_2 - theme::MOD_PIN / 2.0,
                middle,
            ),
            egui::Vec2::splat(theme::MOD_PIN),
        );
        let on_pin = pointer.is_some_and(|at| pin.contains(at));
        if row.pinned || hovered {
            let color = if row.pinned || on_pin {
                theme::INK
            } else {
                theme::INK_FAINT
            };
            widgets::paint_pin(painter, pin.center(), color);
        }
        let mut right = pin.left() - theme::SPACE_2;
        if let Some(mark) = frame.layout.marks.get(name) {
            right = self.counters(ui, id, mark, right, middle);
        }
        let chip = chip_of(row, flash.map(|(flash, _)| flash));
        if let Some((words, fill, color)) = chip {
            let width = widgets::width(ui, &words, Text::Label) + 12.0;
            let rect = widgets::paint_chip(ui, &words, fill, color, right - width, middle);
            right = rect.left() - theme::SPACE_2;
        }

        // The name takes the room between.
        let left = check.right() + theme::SPACE_2;
        let color = if row.enabled {
            theme::INK
        } else {
            theme::INK_FAINT
        };
        let (_, cut) = widgets::paint_centred_within(
            ui,
            row.title(),
            Text::Body,
            color,
            left,
            middle,
            right - left,
        );
        let mut response = response;
        if frame.filtering && pointer.is_some_and(|at| handle.expand(theme::SPACE_1).contains(at)) {
            response = response.on_hover_text("Clear the filter to drag mods.");
        } else if on_pin {
            response = response.on_hover_text(pin_words(row.pinned));
        } else if cut {
            response = response.on_hover_text(row.title());
        }

        if response.drag_started_by(egui::PointerButton::Primary) && !frame.filtering {
            events.push(RowEvent::DragStart(name.to_string()));
        } else if response.clicked() {
            let modifiers = ui.input(|i| i.modifiers);
            events.push(if on_check {
                RowEvent::Check(name.to_string())
            } else if on_pin {
                RowEvent::Pin(name.to_string())
            } else {
                RowEvent::Click(name.to_string(), modifiers)
            });
        } else if response.secondary_clicked() {
            let at = response
                .interact_pointer_pos()
                .unwrap_or(rect.left_bottom());
            events.push(RowEvent::Menu(name.to_string(), at));
        }
    }

    /// The replacement counters of a row, such as `▲2 ▼1`, ending at
    /// `right`. Returns where they start.
    fn counters(
        &self,
        ui: &mut egui::Ui,
        id: egui::Id,
        mark: &list::Marks,
        right: f32,
        middle: f32,
    ) -> f32 {
        let parts = [
            (mark.replaces.len(), "▲", theme::INK_FAINT),
            (mark.replaced_by.len(), "▼", theme::WARN),
        ];
        let mut x = right;
        let mut words = Vec::new();
        for (count, sign, color) in parts.into_iter().rev().filter(|(count, ..)| *count > 0) {
            let text = format!("{sign}{count}");
            let width = widgets::width(ui, &text, Text::Mono);
            ui.painter().text(
                egui::pos2(x, middle),
                egui::Align2::RIGHT_CENTER,
                &text,
                theme::font(Text::Mono),
                color,
            );
            x -= width + theme::SPACE_1;
            words.push(count);
        }
        if words.is_empty() {
            return right;
        }
        let rect = egui::Rect::from_x_y_ranges(
            (x + theme::SPACE_1)..=right,
            (middle - 8.0)..=(middle + 8.0),
        );
        ui.interact(rect, id.with("counters"), egui::Sense::hover())
            .on_hover_text(counter_words(mark));
        x - theme::SPACE_1
    }

    /// The line that shows where the dragged mods would go.
    fn drop_line(&self, ui: &egui::Ui, frame: &Shown) {
        let Some(drag) = &self.mods.drag else {
            return;
        };
        let at = match &drag.before {
            Some(name) => frame.layout.lines.row_of(&frame.layout.listing, name),
            None => Some(frame.layout.lines.lines.len()),
        };
        let Some(at) = at else {
            return;
        };
        let y = self.mods.list_top + at as f32 * theme::MOD_ROW;
        let rect = ui.max_rect();
        let x = (rect.left() + LIST_LEFT)..=(rect.right() - LIST_RIGHT);
        ui.painter()
            .hline(x, y, egui::Stroke::new(DROP_LINE, theme::INK));
    }

    /// Handles what the player did on the rows.
    fn row_events(&mut self, ctx: &egui::Context, frame: &Shown, events: Vec<RowEvent>) {
        let listing = &frame.layout.listing;
        for event in events {
            match event {
                RowEvent::Click(name, modifiers) => {
                    let selection = &mut self.mods.selection;
                    if modifiers.shift {
                        selection.extend(&name, &frame.layout.lines.names(listing));
                    } else if modifiers.command {
                        selection.toggle(&name);
                    } else {
                        selection.click(&name);
                    }
                    ctx.memory_mut(|m| m.surrender_focus(search_id()));
                    let wide = ctx.content_rect().width() >= theme::MODS_NARROW;
                    if wide && self.mods.side.is_none() && !modifiers.shift && !modifiers.command {
                        self.set_inspector(true);
                    }
                }
                RowEvent::Menu(name, at) => {
                    if !self.mods.selection.contains(&name) {
                        self.mods.selection.click(&name);
                    }
                    let folder = (frame.layout.row(&name)).and_then(|row| self.mod_folder(row));
                    self.mods.menu = Some(Menu::Row { at, name, folder });
                }
                RowEvent::Check(name) => {
                    let on = !frame.layout.row(&name).is_some_and(|row| row.enabled);
                    self.switch_mods(listing, vec![name], on);
                }
                RowEvent::Pin(name) => {
                    let pinned = frame.layout.row(&name).is_some_and(|row| row.pinned);
                    self.pin_mods(vec![name], !pinned);
                }
                RowEvent::DragStart(name) => {
                    if !self.mods.selection.contains(&name) {
                        self.mods.selection.click(&name);
                    }
                    let names = self.mods.selection.names().clone();
                    self.mods.drag = Some(Drag {
                        names,
                        before: None,
                    });
                }
                RowEvent::Fold(key) => self.fold(&frame.layout.listing.profile, &key),
                RowEvent::GroupSwitch(line, on) => {
                    let names = list::group_mods(&frame.layout.listing, &line);
                    self.switch_mods(&frame.layout.listing, names, on);
                }
                RowEvent::GroupMenu(line, at) => {
                    if let Line::Group { key, .. } = &line {
                        self.mods.menu = Some(Menu::Group {
                            at,
                            key: key.clone(),
                            mods: list::group_mods(listing, &line),
                        });
                    }
                }
                RowEvent::Setup => self.mods.setup_open = !self.mods.setup_open,
                RowEvent::AddMod => self.choose_files(),
                RowEvent::Part(part, on) => {
                    let command = json!({ "cmd": "foundation", "part": part, "on": on });
                    let kind = part.to_string();
                    self.edit_commands(vec![command], move |listing| {
                        for row in listing.mods.iter_mut().filter(|row| row.kind == kind) {
                            row.enabled = on;
                        }
                    });
                }
            }
        }
    }

    /// Turns the mods `names` on or off as one revision.
    pub(super) fn switch_mods(&mut self, listing: &Listing, names: Vec<String>, on: bool) {
        let commands = list::switch_commands(listing, &names, on);
        self.edit_commands(commands, move |listing| {
            list::set_enabled(listing, &names, on)
        });
    }

    /// Pins or unpins the mods `names` as one revision.
    fn pin_mods(&mut self, names: Vec<String>, pin: bool) {
        let commands = list::each(if pin { "pin" } else { "unpin" }, &names);
        self.edit_commands(commands, move |listing| {
            for row in listing
                .mods
                .iter_mut()
                .filter(|row| names.contains(&row.name))
            {
                row.pinned = pin;
            }
        });
    }

    /// Moves the selected mods to the order `new` as one revision.
    fn move_mods(&mut self, listing: &Listing, new: Vec<String>) {
        if (listing.mods().map(|row| &row.name)).eq(&new) {
            return;
        }
        let moved = self.mods.selection.names().clone();
        let commands = list::move_commands(&new, &moved);
        self.edit_commands(commands, move |listing| list::reorder(listing, &new));
    }

    /// Removes the mods `names` from the profile as one revision. Undo
    /// brings them back.
    pub(super) fn remove_mods(&mut self, names: Vec<String>) {
        let commands = list::each("remove", &names);
        self.edit_commands(commands, move |listing| {
            listing.mods.retain(|row| !names.contains(&row.name));
        });
    }

    /// Folds or unfolds the group `key` of the profile `profile`.
    fn fold(&mut self, profile: &str, key: &str) {
        let folded = self
            .config
            .mods_folded
            .entry(profile.to_string())
            .or_default();
        if !folded.remove(key) {
            folded.insert(key.to_string());
        }
        self.save();
    }

    /// Whether a dialog is open over the window.
    pub(super) fn dialog_over(&self) -> bool {
        self.mods.dialog_open()
            || self.confirm.is_some()
            || self.typed.is_some()
            || self.adding.is_some()
    }

    /// Whether something over the Mods tab takes the keys: a dialog, a
    /// right-click menu or the menu of a button.
    fn keys_taken(&self) -> bool {
        self.dialog_over() || self.mods.menu.is_some() || self.mods.popup_open
    }

    /// The keys of the list (section 6.3, "Keyboard"). They work while no
    /// field has the focus and no dialog or menu is open. While a control
    /// has the focus, only Ctrl+F reaches the list. Escape in the search
    /// field only leaves the field.
    fn list_keys(&mut self, ctx: &egui::Context, frame: &Shown) {
        if self.keys_taken() {
            return;
        }
        let focus = ctx.memory(|m| m.focused().is_some());
        let left_search = ctx.memory(|m| m.had_focus_last_frame(search_id()));
        let pressed: Vec<(egui::Key, egui::Modifiers, bool)> = ctx.input(|i| {
            (i.events.iter())
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } => Some((*key, *modifiers, *repeat)),
                    _ => None,
                })
                .collect()
        });
        for (key, modifiers, repeat) in pressed {
            let Some(action) = list::key_action(key, modifiers) else {
                continue;
            };
            let moves = matches!(action, KeyAction::Step { .. } | KeyAction::Nudge { .. });
            let skip = (focus && action != KeyAction::Search)
                || (left_search && action == KeyAction::Escape)
                || (repeat && !moves);
            if !skip {
                self.key(ctx, frame, action);
            }
        }
    }

    fn key(&mut self, ctx: &egui::Context, frame: &Shown, action: KeyAction) {
        let listing = &frame.layout.listing;
        let order = &frame.layout.order;
        let selected = self.mods.selection.in_order(order);
        match action {
            KeyAction::Step { down, extend } => {
                let visible = frame.layout.lines.names(listing);
                self.mods.selection.step(&visible, down, extend);
                self.mods.scroll_to = self.mods.selection.focus().map(str::to_string);
            }
            KeyAction::Nudge { up } if !frame.filtering && !selected.is_empty() => {
                let new = list::nudge(order, self.mods.selection.names(), up);
                self.move_mods(&frame.layout.listing, new);
                self.mods.scroll_to = self.mods.selection.focus().map(str::to_string);
            }
            KeyAction::Nudge { .. } => {}
            KeyAction::Switch if !selected.is_empty() => {
                let on = list::turns_on(&frame.layout.listing, &selected);
                self.switch_mods(&frame.layout.listing, selected, on);
            }
            KeyAction::Switch => {}
            KeyAction::Inspect if !selected.is_empty() => {
                self.set_inspector(true);
            }
            KeyAction::Inspect => {}
            KeyAction::Search => self.mods.focus_search = true,
            KeyAction::Undo | KeyAction::Redo => {
                self.mods.steps.push_back(action == KeyAction::Undo);
                ctx.request_repaint();
            }
            KeyAction::Escape => {
                // In a narrow window the list shows only while the panel does
                // not.
                let wide = ctx.content_rect().width() >= theme::MODS_NARROW;
                let open = wide && self.mods.side.is_some();
                match list::escape_closes(self.mods.alert_open, open) {
                    list::Topmost::AlertCard => self.mods.alert_open = false,
                    list::Topmost::Side => self.close_side(),
                    list::Topmost::Selection => self.mods.selection.clear(),
                }
            }
        }
    }

    /// Escape returns from a full-pane view to the list.
    fn pane_keys(&mut self, ctx: &egui::Context) {
        if self.keys_taken() || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.mods.pane = None;
        }
    }

    /// Escape closes the panel that took the list's place.
    fn side_keys(&mut self, ctx: &egui::Context) {
        if self.keys_taken() || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.close_side();
        }
    }

    /// The open right-click menu of a row or a group header. A click
    /// outside it or Escape closes it.
    fn row_menu(&mut self, ctx: &egui::Context, frame: &Shown) {
        let at = match &self.mods.menu {
            // Someone else removed the mod while its menu was open.
            Some(Menu::Row { name, .. }) if frame.layout.row(name).is_none() => {
                self.mods.menu = None;
                return;
            }
            Some(Menu::Row { at, .. } | Menu::Group { at, .. }) => *at,
            None => return,
        };
        let mut picked: Option<MenuAction> = None;
        let area = egui::Area::new(egui::Id::unique("mods row menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain(true)
            .show(ctx, |ui| {
                widgets::raised_frame().show(ui, |ui| {
                    ui.set_width(MENU_WIDTH);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    picked = match &self.mods.menu {
                        None => None,
                        Some(Menu::Row { folder, .. }) => {
                            self.row_menu_items(ui, frame, folder.as_deref())
                        }
                        Some(Menu::Group { key, mods, .. }) => group_menu_items(
                            ui,
                            frame,
                            key,
                            mods,
                            &self.config,
                            self.service.has("groups"),
                        ),
                    };
                });
            });
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|at| !area.response.rect.contains(at))
        });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if picked.is_some() || outside || escape {
            self.mods.menu = None;
        }
        if let Some(action) = picked {
            self.menu_action(frame, action);
        }
    }

    /// The items of a mod row's menu. They act on every selected mod.
    /// `folder` is the folder of the mod under the pointer.
    fn row_menu_items(
        &self,
        ui: &mut egui::Ui,
        frame: &Shown,
        folder: Option<&std::path::Path>,
    ) -> Option<MenuAction> {
        let listing = &frame.layout.listing;
        let selected = self.mods.selection.in_order(&frame.layout.order);
        let many = selected.len() > 1;
        let on = list::turns_on(listing, &selected);
        let pinned = selected
            .iter()
            .all(|n| frame.layout.row(n).is_some_and(|row| row.pinned));
        let count = |words: &str| {
            if many {
                format!("{words} {} mods", selected.len())
            } else {
                words.to_string()
            }
        };
        let mut picked = None;
        let mut item = |ui: &mut egui::Ui, words: String, action: MenuAction| {
            if menu_item(ui, &words, "", false, true).clicked() {
                picked = Some(action);
            }
        };
        item(
            ui,
            count(if on { "Turn on" } else { "Turn off" }),
            MenuAction::Switch(on),
        );
        item(ui, "Move to top".into(), MenuAction::Top);
        item(ui, "Move to bottom".into(), MenuAction::Bottom);
        if self.service.has("groups") {
            item(ui, "Move to new group".into(), MenuAction::NewGroup);
            for group in listing.groups.iter().flatten() {
                item(
                    ui,
                    format!("Move to {}", quoted(&group.name)),
                    MenuAction::ToGroup(group.name.clone()),
                );
            }
            let grouped = listing.group_names();
            if selected.iter().any(|n| grouped.contains_key(n.as_str())) {
                item(ui, "Take out of group".into(), MenuAction::Ungroup);
            }
        }
        item(
            ui,
            count(if pinned { "Unpin" } else { "Pin" }),
            MenuAction::Pin(!pinned),
        );
        menu_line(ui);
        item(ui, "Details".into(), MenuAction::Details);
        if let Some(folder) = folder {
            let action = MenuAction::OpenFolder(folder.to_path_buf());
            item(ui, "Open folder".into(), action);
        }
        menu_line(ui);
        item(ui, count("Remove"), MenuAction::Remove);
        picked
    }

    fn menu_action(&mut self, frame: &Shown, action: MenuAction) {
        let listing = &frame.layout.listing;
        let order = &frame.layout.order;
        let selected = self.mods.selection.in_order(order);
        match action {
            MenuAction::Switch(on) => self.switch_mods(&frame.layout.listing, selected, on),
            MenuAction::Top | MenuAction::Bottom => {
                let new = list::to_end(
                    order,
                    self.mods.selection.names(),
                    action == MenuAction::Top,
                );
                self.move_mods(&frame.layout.listing, new);
            }
            MenuAction::Pin(pin) => self.pin_mods(selected, pin),
            MenuAction::Remove => self.remove_mods(selected),
            MenuAction::Details => self.set_inspector(true),
            MenuAction::OpenFolder(folder) => crate::launch::open_folder(&folder),
            MenuAction::NewGroup => {
                self.mods.dialog = Some(NameDialog::NewGroup {
                    mods: selected,
                    name: String::new(),
                });
            }
            MenuAction::ToGroup(group) => {
                let command = json!({ "cmd": "group_add", "name": group, "mods": selected });
                self.edit_commands(vec![command], move |listing| {
                    list::put_in_group(listing, &group, &selected);
                });
            }
            MenuAction::Ungroup => {
                let command = json!({ "cmd": "ungroup", "mods": selected });
                self.edit_commands(vec![command], move |listing| {
                    list::take_out_of_groups(listing, &selected);
                });
            }
            MenuAction::RenameGroup(from) => {
                let name = from.clone();
                self.mods.dialog = Some(NameDialog::RenameGroup { from, name });
            }
            MenuAction::GroupSwitch(names, on) => self.switch_mods(listing, names, on),
            MenuAction::FoldAll(fold) => {
                let keys: BTreeSet<String> = (frame.layout.lines.lines.iter())
                    .filter_map(|line| match line {
                        Line::Group { key, .. } => Some(key.clone()),
                        _ => None,
                    })
                    .collect();
                let folded = self
                    .config
                    .mods_folded
                    .entry(frame.layout.listing.profile.clone())
                    .or_default();
                if fold {
                    folded.extend(keys);
                } else {
                    folded.clear();
                }
                self.save();
            }
        }
    }

    /// Follows a drag. It finds where the dragged mods would go, scrolls the
    /// list when the pointer is near its top or bottom edge, and moves the
    /// mods when the player lets go of the button.
    fn keep_dragging(&mut self, ctx: &egui::Context, frame: &Shown) {
        let Some(drag) = &mut self.mods.drag else {
            return;
        };
        let (pointer, down) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        if let Some(at) = pointer {
            let boundary = ((at.y - self.mods.list_top) / theme::MOD_ROW)
                .round()
                .max(0.0) as usize;
            drag.before = (frame.layout.lines.lines.iter().enumerate().skip(boundary)).find_map(
                |(_, line)| match line {
                    Line::Mod { index, .. } => Some(frame.layout.listing.mods[*index].name.clone()),
                    _ => None,
                },
            );
            let (offset, height) = self.mods.scrolled;
            let top = self.mods.list_top + offset;
            let edge = if at.y < top + DRAG_EDGE {
                -DRAG_SCROLL
            } else if at.y > top + height - DRAG_EDGE {
                DRAG_SCROLL
            } else {
                0.0
            };
            if edge != 0.0 {
                self.mods.scroll_to = None;
                self.mods.drag_scroll = Some((offset + edge).max(0.0));
            }
        }
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
        if down {
            return;
        }
        let Some(drag) = self.mods.drag.take() else {
            return;
        };
        let order = &frame.layout.order;
        let new = list::drop_at(order, &drag.names, drag.before.as_deref());
        self.move_mods(&frame.layout.listing, new);
    }
}

/// What a right-click menu item does.
#[derive(Clone, Debug, PartialEq)]
enum MenuAction {
    Switch(bool),
    Top,
    Bottom,
    Pin(bool),
    Remove,
    Details,
    OpenFolder(PathBuf),
    NewGroup,
    ToGroup(String),
    Ungroup,
    RenameGroup(String),
    GroupSwitch(Vec<String>, bool),
    FoldAll(bool),
}

/// The items of a group header's menu. `mods` are the mods that the group
/// had when the menu opened.
fn group_menu_items(
    ui: &mut egui::Ui,
    frame: &Shown,
    key: &str,
    mods: &[String],
    config: &Config,
    groups: bool,
) -> Option<MenuAction> {
    let listing = &frame.layout.listing;
    let names: Vec<String> = (mods.iter())
        .filter(|name| frame.layout.row(name).is_some())
        .cloned()
        .collect();
    let on = list::turns_on(listing, &names);
    let folded = config.mods_folded.get(&listing.profile);
    let all_folded = (frame.layout.lines.lines.iter())
        .filter_map(|line| match line {
            Line::Group { key, .. } => Some(key),
            _ => None,
        })
        .all(|key| folded.is_some_and(|folded| folded.contains(key)));
    let mut picked = None;
    let named = groups && key != list::NO_GROUP;
    if named && menu_item(ui, "Rename group", "", false, true).clicked() {
        picked = Some(MenuAction::RenameGroup(key.to_string()));
    }
    let words = if on {
        "Turn on group"
    } else {
        "Turn off group"
    };
    if menu_item(ui, words, "", false, true).clicked() {
        picked = Some(MenuAction::GroupSwitch(names, on));
    }
    let words = if all_folded {
        "Unfold all groups"
    } else {
        "Fold all groups"
    };
    if menu_item(ui, words, "", false, true).clicked() {
        picked = Some(MenuAction::FoldAll(!all_folded));
    }
    picked
}

/// A group header: a chevron, the group's name and its mod count. Under
/// the pointer it shows `Turn off` or `Turn on` at its right end.
#[allow(clippy::too_many_arguments)]
fn group_line(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    frame: &Shown,
    line: &Line,
    key: &str,
    count: usize,
    folded: bool,
    events: &mut Vec<RowEvent>,
) {
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS_SM),
            theme::SURFACE,
        );
    }
    let color = if hovered {
        theme::INK
    } else {
        theme::INK_FAINT
    };
    let middle = rect.center().y;
    let chevron = rect.left() + theme::SPACE_2 + theme::MOD_NUMBER - theme::SIGN / 2.0;
    widgets::paint_fold(painter, egui::pos2(chevron, middle), !folded, color);
    let left = rect.left() + theme::SPACE_2 + theme::MOD_NUMBER + theme::SPACE_2;
    let title =
        widgets::paint_centred(ui, list::group_title(key), Text::Label, color, left, middle);
    widgets::paint_centred(
        ui,
        &count.to_string(),
        Text::Mono,
        color,
        title.right() + theme::SPACE_2,
        middle,
    );
    let mut switch = None;
    if hovered {
        let names = list::group_mods(&frame.layout.listing, line);
        let on = list::turns_on(&frame.layout.listing, &names);
        let words = if on { "Turn on" } else { "Turn off" };
        let galley =
            ui.painter()
                .layout_no_wrap(words.into(), theme::font(Text::Label), theme::INK);
        let pill = egui::Rect::from_min_max(
            egui::pos2(
                rect.right() - theme::SPACE_2 - galley.size().x - 2.0 * theme::SPACE_2,
                middle - 10.0,
            ),
            egui::pos2(rect.right() - theme::SPACE_2, middle + 10.0),
        );
        let painter = ui.painter();
        painter.rect_filled(
            pill,
            egui::CornerRadius::same(theme::RADIUS_SM),
            theme::SURFACE_RAISED,
        );
        painter.galley(pill.center() - galley.size() / 2.0, galley, theme::INK);
        if response.hover_pos().is_some_and(|at| pill.contains(at)) {
            switch = Some(on);
        }
    }
    widgets::focus_outline(ui, &response);
    widgets::name(&response, list::group_title(key));
    if response.clicked() {
        events.push(match switch {
            Some(on) => RowEvent::GroupSwitch(line.clone(), on),
            None => RowEvent::Fold(key.to_string()),
        });
    } else if response.secondary_clicked() {
        let at = response
            .interact_pointer_pos()
            .unwrap_or(rect.left_bottom());
        events.push(RowEvent::GroupMenu(line.clone(), at));
    }
}

/// A part of the game while Game setup is unfolded: a lock for the game,
/// which is always on, or a check box for a part that the player can turn
/// off, then its name.
fn part_line(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    frame: &Shown,
    row: &ModRow,
    events: &mut Vec<RowEvent>,
) {
    let part = list::part_key(row);
    let sense = if part.is_some() {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let mut response = ui.interact(rect, id, sense);
    let middle = rect.center().y;
    let check = egui::Rect::from_center_size(
        egui::pos2(
            rect.left()
                + theme::SPACE_2
                + theme::MOD_NUMBER
                + theme::SPACE_2
                + theme::MOD_CHECK / 2.0,
            middle,
        ),
        egui::Vec2::splat(theme::MOD_CHECK),
    );
    let painter = ui.painter();
    if part.is_some() {
        widgets::paint_check(painter, check, row.enabled, response.hovered());
    } else {
        widgets::paint_lock(painter, check.center(), theme::INK_FAINT);
        response = response.on_hover_text("The game is always on.");
    }
    let title = list::part_title(row, frame.game);
    widgets::paint_centred(
        ui,
        &title,
        Text::Body,
        theme::INK,
        check.right() + theme::SPACE_2,
        middle,
    );
    if part.is_some() {
        widgets::name_check(&response, row.enabled, &title);
    }
    let tag = match (part, row.enabled) {
        (None, _) => "Required",
        (Some(_), true) => "On",
        (Some(_), false) => "Off",
    };
    ui.painter().text(
        egui::pos2(rect.right() - theme::SPACE_2, middle),
        egui::Align2::RIGHT_CENTER,
        tag,
        theme::font(Text::Label),
        theme::INK_FAINT,
    );
    if let Some(part) = part.filter(|_| response.clicked()) {
        events.push(RowEvent::Part(part, !row.enabled));
    }
}

/// What marks a mod row with a tint and a 2-pixel bar at its left edge.
#[derive(Clone, Copy)]
enum Mark {
    None,
    /// Another program changed the mod a moment ago: whether it was an AI,
    /// and how strong the flash still is.
    Flash(bool, f32),
    /// The selected mod and this one replace each other's files.
    Partner(Partner),
    /// Someone changed the mod while the launcher was closed, and the
    /// player has not reviewed it.
    Unreviewed,
}

/// The background of a mod row: selected or under the pointer, with its
/// mark.
fn paint_row_back(
    painter: &egui::Painter,
    rect: egui::Rect,
    selected: bool,
    hovered: bool,
    mark: Mark,
) {
    let radius = egui::CornerRadius::same(theme::RADIUS_SM);
    let base = if selected {
        Some(theme::SURFACE_RAISED)
    } else if hovered {
        Some(theme::SURFACE)
    } else {
        None
    };
    let tint = match mark {
        Mark::Flash(ai, strength) => {
            let (fill, bar) = if ai {
                (theme::AI_FLASH, theme::AI)
            } else {
                (theme::FLASH, theme::INK)
            };
            let under = base.unwrap_or(theme::GROUND);
            Some((
                under.lerp_to_gamma(fill, strength),
                bar.gamma_multiply(strength),
            ))
        }
        Mark::Partner(Partner::Earlier) => Some((theme::EARLIER_WASH, theme::OK)),
        Mark::Partner(Partner::Later) => Some((theme::LATER_WASH, theme::WARN)),
        Mark::Unreviewed => Some((theme::AI_WASH, theme::AI)),
        Mark::None => None,
    };
    match tint {
        Some((fill, bar)) => {
            painter.rect_filled(
                rect,
                radius,
                if selected {
                    theme::SURFACE_RAISED
                } else {
                    fill
                },
            );
            let bar_rect = egui::Rect::from_x_y_ranges(
                rect.left()..=rect.left() + theme::ROW_BAR,
                (rect.top() + theme::SPACE_1)..=(rect.bottom() - theme::SPACE_1),
            );
            painter.rect_filled(bar_rect, 0.0, bar);
        }
        None => {
            if let Some(fill) = base {
                painter.rect_filled(rect, radius, fill);
            }
        }
    }
}

/// The chip of a row: the name of whoever changed it a moment ago, or why
/// kjk pauses it. Returns its words, its fill and its words' colour.
fn chip_of(
    row: &ModRow,
    flash: Option<&list::Flash>,
) -> Option<(String, egui::Color32, egui::Color32)> {
    if let Some(flash) = flash {
        let (fill, color) = if flash.ai {
            (theme::AI_WASH, theme::AI)
        } else {
            (theme::SURFACE_RAISED, theme::INK_MUTED)
        };
        return Some((actor_name(&flash.actor).to_string(), fill, color));
    }
    let chip = Chip::of(row)?;
    let (fill, color) = match chip {
        Chip::FilesMissing => (theme::ERROR_CHIP, theme::ERROR),
        Chip::Paused => (theme::WARN_CHIP, theme::WARN),
    };
    Some((chip.label().to_string(), fill, color))
}

/// The words under the pointer on a row's replacement counters.
fn counter_words(mark: &list::Marks) -> String {
    let mut lines = Vec::new();
    if !mark.replaces.is_empty() {
        let mods = count(mark.replaces.len(), "earlier mod");
        lines.push(format!("Replaces files in {mods}."));
    }
    match mark.replaced_by.len() {
        0 => {}
        1 => lines.push("1 later mod replaces files here.".to_string()),
        n => lines.push(format!("{n} later mods replace files here.")),
    }
    lines.join("\n")
}

/// The words under the pointer on a row's pin.
fn pin_words(pinned: bool) -> &'static str {
    if pinned {
        "Pinned. Sort leaves this mod where it is."
    } else {
        "Pin this mod so that Sort leaves it where it is."
    }
}

/// The dot colour of an issue: red for a problem, amber for a warning.
fn issue_color(issue: &Issue) -> egui::Color32 {
    if issue.is_problem() {
        theme::ERROR
    } else {
        theme::WARN
    }
}

/// Whether a fix's commands keep the order of two mods, which the card
/// offers under `More` as `Keep order`.
fn is_keep(commands: &[String]) -> bool {
    !commands.is_empty() && commands.iter().all(|line| line.starts_with("keep "))
}

/// A button for a fix. A label that is too long for the button is cut, and
/// the pointer shows all of it.
pub(super) fn fix_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let shown = short(label);
    let button = widgets::compact_button(ui, &shown);
    if shown == label {
        button
    } else {
        button.on_hover_text(label)
    }
}

/// A fix button's label, cut to `FIX_LABEL` characters.
pub(super) fn short(label: &str) -> String {
    if label.chars().count() <= FIX_LABEL {
        return label.to_string();
    }
    let cut: String = label.chars().take(FIX_LABEL - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The id of the search field.
fn search_id() -> egui::Id {
    egui::Id::unique("mods search")
}

/// The rectangle of the next list row: the whole width, less the list's
/// room at the left and right.
fn row_rect(ui: &mut egui::Ui) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::MOD_ROW),
        egui::Sense::hover(),
    );
    egui::Rect::from_x_y_ranges(
        (rect.left() + LIST_LEFT)..=(rect.right() - LIST_RIGHT),
        rect.y_range(),
    )
}

/// A strip across the tab, `height` high, with a hairline at its bottom.
/// `add` lays its controls from the left, `SPACE_4` in from each side, and
/// gets the strip's rectangle.
pub(super) fn strip(ui: &mut egui::Ui, height: f32, add: impl FnOnce(&mut egui::Ui, egui::Rect)) {
    let rect = strip_bare(ui, height, add);
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - theme::HAIRLINE / 2.0,
        egui::Stroke::new(theme::HAIRLINE, theme::LINE),
    );
}

/// A strip without the hairline.
fn strip_bare(
    ui: &mut egui::Ui,
    height: f32,
    add: impl FnOnce(&mut egui::Ui, egui::Rect),
) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    let inner = rect.shrink2(egui::vec2(theme::SPACE_4, 0.0));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| add(ui, rect),
    );
    rect
}

/// The alert slot's room: `SPACE_1` above and `SPACE_4` at each side.
fn slot(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: theme::SPACE_4 as i8,
            right: theme::SPACE_4 as i8,
            top: theme::SPACE_1 as i8,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

/// A box with a 1-pixel `stroke` outline on `fill`, with `RADIUS_MD`
/// corners, as wide as the room.
fn bordered(
    ui: &mut egui::Ui,
    fill: egui::Color32,
    stroke: egui::Color32,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(theme::HAIRLINE, stroke))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(theme::SPACE_2, 0.0);
            add(ui);
        })
        .response
}

/// One line of the alert bar or the alert card's header, `ALERT_BAR - 2`
/// high inside the 1-pixel outline, with `SPACE_3` at each side.
fn bar_line(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let size = egui::vec2(
        ui.available_width(),
        theme::ALERT_BAR - 2.0 * theme::HAIRLINE,
    );
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(theme::SPACE_3, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        add,
    );
}

/// An underline tab of the filter strip, with a count after it. The open
/// tab is `INK` with a 1-pixel `INK` line on the strip's hairline.
pub(super) fn underline_tab(
    ui: &mut egui::Ui,
    strip: egui::Rect,
    words: &str,
    count: Option<(usize, egui::Color32)>,
    on: bool,
) -> egui::Response {
    let color = if on { theme::INK } else { theme::INK_FAINT };
    let response = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_1;
            ui.label(widgets::text(words, Text::Label, color));
            if let Some((count, color)) = count {
                ui.label(widgets::text(count.to_string(), Text::Mono, color));
            }
        })
        .response;
    let response = ui
        .interact(
            response.rect,
            ui.scope_id().with(("filter tab", words)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if on {
        ui.painter().hline(
            response.rect.x_range(),
            strip.bottom() - theme::HAIRLINE / 2.0,
            egui::Stroke::new(theme::HAIRLINE, theme::INK),
        );
    }
    widgets::focus_outline(ui, &response);
    widgets::name(&response, words);
    response
}

/// Words with a painted chevron after them, which opens a menu.
pub(super) fn menu_button(ui: &mut egui::Ui, words: &str, color: egui::Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(words.into(), theme::font(Text::Label), color);
    let size = egui::vec2(
        galley.size().x + theme::SPACE_1 + theme::SIGN,
        theme::COMPACT,
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if response.hovered() {
        theme::INK
    } else {
        color
    };
    let painter = ui.painter();
    painter.galley(
        egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    let middle = egui::pos2(rect.right() - theme::SIGN / 2.0, rect.center().y);
    widgets::paint_menu_chevron(painter, middle, color);
    widgets::focus_outline(ui, &response);
    widgets::name(&response, words);
    response
}

/// Words with a chevron after them that points down, or up when `up`, such
/// as `Show` and `Hide`.
fn chevron_after(ui: &mut egui::Ui, words: &str, up: bool) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(words.into(), theme::font(Text::Label), theme::INK_MUTED);
    let size = egui::vec2(
        galley.size().x + theme::SPACE_1 + theme::SIGN,
        theme::COMPACT,
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let color = if response.hovered() {
        theme::INK
    } else {
        theme::INK_MUTED
    };
    let painter = ui.painter();
    painter.galley(
        egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    let middle = egui::pos2(rect.right() - theme::SIGN / 2.0, rect.center().y);
    let half = theme::SIGN / 2.0;
    let (tip, ends) = if up {
        (-half / 2.0, half / 2.0)
    } else {
        (half / 2.0, -half / 2.0)
    };
    painter.add(egui::Shape::line(
        vec![
            middle + egui::vec2(-half, ends),
            middle + egui::vec2(0.0, tip),
            middle + egui::vec2(half, ends),
        ],
        egui::Stroke::new(1.5, color),
    ));
    widgets::name(&response, words);
    response
}

/// A menu item, `ROW` high: `left` in the body style, `right` in the mono
/// style at the right end, and a check mark before `right` when `checked`.
/// A disabled item is `INK_FAINT` and does nothing.
pub(super) fn menu_item(
    ui: &mut egui::Ui,
    left: &str,
    right: &str,
    checked: bool,
    enabled: bool,
) -> egui::Response {
    let width = ui.available_width();
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, theme::ROW), sense);
    let painter = ui.painter();
    if enabled && (response.hovered() || response.has_focus()) {
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS_SM),
            theme::LINE,
        );
    }
    let inset = rect.shrink2(egui::vec2(theme::SPACE_2, 0.0));
    let ink = if enabled {
        theme::INK
    } else {
        theme::INK_FAINT
    };
    let right_rect = painter.text(
        inset.right_center(),
        egui::Align2::RIGHT_CENTER,
        right,
        theme::font(Text::Mono),
        theme::INK_MUTED,
    );
    let mut end = right_rect.left();
    if checked {
        let mark = egui::Rect::from_center_size(
            egui::pos2(
                end - theme::SPACE_1 - theme::MOD_CHECK / 2.0,
                rect.center().y,
            ),
            egui::Vec2::splat(theme::MOD_CHECK),
        );
        let at = |x: f32, y: f32| mark.min + egui::vec2(x, y) * mark.width();
        painter.add(egui::Shape::line(
            vec![at(0.22, 0.52), at(0.42, 0.72), at(0.8, 0.3)],
            egui::Stroke::new(1.5, theme::INK),
        ));
        end = mark.left();
    }
    let galley = widgets::fitted(
        ui,
        left,
        theme::font(Text::Body),
        ink,
        end - inset.left() - theme::SPACE_3,
    );
    let top = egui::pos2(inset.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(top, galley, ink);
    widgets::focus_outline(ui, &response);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, enabled, left));
    response
}

/// A hairline between groups of menu items.
pub(super) fn menu_line(ui: &mut egui::Ui) {
    ui.add_space(theme::SPACE_1);
    widgets::hairline(ui);
    ui.add_space(theme::SPACE_1);
}

/// A 1-pixel dashed `CONTROL_BORDER` outline around `rect`.
fn dashed_box(painter: &egui::Painter, rect: egui::Rect) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    painter.extend(egui::Shape::dashed_line(
        &corners,
        egui::Stroke::new(theme::HAIRLINE, theme::CONTROL_BORDER),
        4.0,
        3.0,
    ));
}

/// The room around the Mods tab's states that have no list: `SPACE_4` at
/// each side.
pub(super) fn margin(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::same(theme::SPACE_4 as i8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(theme::SPACE_2, theme::SPACE_2);
            ui.set_width(ui.available_width());
            add(ui);
        });
}
