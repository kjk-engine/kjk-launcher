//! The drawing of the Game setup rows of the Mods tab (section 7.2 of
//! `docs/mod-manager-plan.md` in kjk): the Game setup row, one row for each
//! part of the game, and one for each Steam Workshop item.
//! `crate::game_setup` decides which rows there are and what they say.

use super::activity_panel::buttons;
use super::mods_list::{bordered, menu_item, menu_line, paint_row_back, Mark, RowEvent, Shown};
use super::*;
use crate::game_setup::{self, Part, State};
use crate::mod_list as list;
use crate::service::view::Listing;
use serde_json::json;
use std::collections::BTreeSet;

/// What the player does with a Steam Workshop item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ItemAction {
    Switch(bool),
    Top,
    Up,
    Down,
    Bottom,
    /// Opens the item's page on Steam.
    Page,
}

/// The open menu of a Steam Workshop item.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ItemMenu {
    pub(super) at: egui::Pos2,
    pub(super) id: String,
    /// The control that opened the menu, when the player used the keyboard
    /// or a controller. It gets the focus back when the menu closes.
    pub(super) opener: Option<egui::Id>,
    /// Whether the first item of the menu still has to get the focus.
    pub(super) focus: bool,
}

/// Where a row of Game setup has its signs and its words.
struct Columns {
    /// The middle of the chevron, in the column of the mods' numbers.
    chevron: egui::Pos2,
    check: egui::Rect,
    words: f32,
    end: f32,
    middle: f32,
}

impl Columns {
    /// The columns of the row in `rect`, whose check box is `indent` further
    /// to the right than the check box of a mod.
    fn new(rect: egui::Rect, indent: f32) -> Columns {
        let middle = rect.center().y;
        let number = rect.left() + theme::SPACE_2 + theme::MOD_NUMBER;
        let check = egui::Rect::from_center_size(
            egui::pos2(
                number + theme::SPACE_2 + indent + theme::MOD_CHECK / 2.0,
                middle,
            ),
            egui::Vec2::splat(theme::MOD_CHECK),
        );
        Columns {
            chevron: egui::pos2(number - theme::SIGN / 2.0, middle),
            check,
            words: check.right() + theme::SPACE_2,
            end: rect.right() - theme::SPACE_2,
            middle,
        }
    }
}

impl Ready {
    /// The Game setup row: a chevron, "Game setup", the parts of the game
    /// that are on, and the profile's state.
    pub(super) fn setup_line(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        id: egui::Id,
        frame: &Shown,
        events: &mut Vec<RowEvent>,
    ) {
        let listing = &frame.layout.listing;
        let response = ui
            .interact(rect, id, egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let radius = egui::CornerRadius::same(theme::RADIUS_SM);
        ui.painter().rect_filled(rect, radius, theme::SURFACE);
        let at = Columns::new(rect, 0.0);
        let open = self.mods.unfolded(listing).parts;
        widgets::paint_fold(ui.painter(), at.chevron, open, theme::INK_FAINT);
        let title = widgets::paint_centred(
            ui,
            "Game setup",
            Text::Label,
            theme::INK_MUTED,
            at.check.left(),
            at.middle,
        );
        let combat = State::of(listing);
        let color = match combat {
            State::CantStart => theme::ERROR,
            State::Classic => theme::WARN,
            State::Ready => theme::OK,
        };
        let state =
            widgets::paint_centred_to(ui, combat.label(), Text::Label, color, at.end, at.middle);
        let from = title.right() + theme::SPACE_3;
        let summary = game_setup::summary(listing, frame.game);
        widgets::paint_centred_within(
            ui,
            &summary,
            Text::Label,
            theme::INK_FAINT,
            from,
            at.middle,
            state.left() - from - theme::SPACE_3,
        );
        widgets::focus_outline(ui, &response);
        widgets::name(&response, "Game setup");
        widgets::describe(ui, &response, &format!("{summary}\n{}", combat.label()));
        if response.clicked() {
            events.push(RowEvent::Setup);
        }
    }

    /// A part of the game while Game setup is unfolded: a lock for the game,
    /// which is always on, or a check box for a part that the player can
    /// turn off. Its name, a muted line and a tag follow. The row of the
    /// Steam Workshop folds its items, and its check box is a control of its
    /// own. A missing Jedi Academy has a button for its folder instead.
    pub(super) fn part_line(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        id: egui::Id,
        frame: &Shown,
        part: Part,
        events: &mut Vec<RowEvent>,
    ) {
        let listing = &frame.layout.listing;
        let at = Columns::new(rect, 0.0);
        let title = part.title(frame.game);
        let on = part.on(listing);
        let missing = part == Part::JediAcademy && game_setup::academy_missing(listing);
        let folds = part == Part::Workshop && !game_setup::items(listing).is_empty();
        let sense = if part.key().is_some() && !missing {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let mut row = ui.interact(rect, id, sense);
        let check = folds.then(|| {
            let place = at.check.expand(theme::SPACE_1);
            ui.interact(place, id.with("check"), egui::Sense::click())
        });

        let painter = ui.painter();
        if part.key().is_none() {
            widgets::paint_lock(painter, at.check.center(), theme::INK_FAINT);
            row = row.on_hover_text("The game is always on.");
        } else if missing {
            let mut dimmed = painter.clone();
            dimmed.set_opacity(theme::DIMMED);
            widgets::paint_check(&dimmed, at.check, false, false);
        } else {
            let switch = check.as_ref().unwrap_or(&row);
            widgets::paint_check(painter, at.check, on, switch.hovered());
        }
        if folds {
            let color = if row.hovered() {
                theme::INK
            } else {
                theme::INK_FAINT
            };
            widgets::paint_fold(painter, at.chevron, self.mods.items_open, color);
        }

        let color = if missing {
            theme::INK_FAINT
        } else {
            theme::INK
        };
        let name = widgets::paint_centred(ui, title, Text::Body, color, at.words, at.middle);
        let tag = part.tag(listing);
        let end = if missing {
            self.academy_folder(ui, rect, &at, events)
        } else {
            let color = if part == Part::JediAcademy && !on {
                theme::WARN
            } else {
                theme::INK_FAINT
            };
            widgets::paint_centred_to(ui, &tag, Text::Label, color, at.end, at.middle).left()
        };
        let checking = missing && self.checks_academy();
        let line = if checking {
            Some("Checking the folder.".to_string())
        } else {
            part.line(listing)
        };
        let mut words = line.clone().unwrap_or_default();
        if !missing {
            words = format!("{words}\n{tag}");
        }
        if let Some(line) = line {
            let from = name.right() + theme::SPACE_3;
            let room = end - theme::SPACE_3 - from;
            let (_, cut) = widgets::paint_centred_within(
                ui,
                &line,
                Text::Label,
                theme::INK_MUTED,
                from,
                at.middle,
                room,
            );
            if cut {
                row = row.on_hover_text(line);
            }
        }

        if missing {
            row.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::CheckBox, false, false, title)
            });
            widgets::describe(ui, &row, &words);
        } else if part.key().is_none() {
            row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
            widgets::describe(ui, &row, &words);
        } else {
            let switch = check.as_ref().unwrap_or(&row);
            widgets::name_check(switch, on, title);
            widgets::describe(ui, switch, &words);
            widgets::focus_outline(ui, switch);
            if switch.clicked() {
                events.push(RowEvent::Part(part, !on));
            }
        }
        if folds {
            let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
            widgets::name(&row, "Steam Workshop items");
            widgets::focus_outline(ui, &row);
            if row.clicked() {
                events.push(RowEvent::Items);
            }
        }
    }

    /// Whether kjk is checking a folder for Jedi Academy.
    fn checks_academy(&self) -> bool {
        (self.folder_check.as_ref()).is_some_and(|check| check.game == Game::Ja)
    }

    /// The button for the folder of a missing Jedi Academy, at the right end
    /// of its row. Returns where the button starts.
    fn academy_folder(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        at: &Columns,
        events: &mut Vec<RowEvent>,
    ) -> f32 {
        let room = egui::Rect::from_x_y_ranges(at.words..=at.end, rect.y_range());
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let idle = self.folder_check.is_none();
        let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(room).layout(layout), |ui| {
            folder_buttons(ui, "Choose folder", idle, self.couch)
        });
        let (pick, typed) = shown.inner;
        if pick || typed {
            events.push(RowEvent::AcademyFolder { typed });
        }
        shown.response.rect.left()
    }

    /// Asks for the folder of Jedi Academy, as Setup on Play does. `typed`
    /// asks for a typed path.
    pub(super) fn choose_academy(&mut self, ctx: &egui::Context, typed: bool) {
        if typed {
            self.type_folder(FolderFor::Game(Game::Ja));
        } else {
            self.choose_game_folder(ctx, Game::Ja);
        }
    }

    /// The Steam Workshop item at `index`: its check box, its title, a note
    /// when the game does not load it, and its drag handle. A click on the
    /// handle opens the item's menu, so that the keyboard and a controller
    /// reach it too.
    pub(super) fn item_line(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        id: egui::Id,
        frame: &Shown,
        index: usize,
        events: &mut Vec<RowEvent>,
    ) {
        let listing = &frame.layout.listing;
        let Some(workshop) = listing.setup.as_ref().map(|setup| &setup.workshop) else {
            return;
        };
        let item = &workshop.items[index];
        let title = item.title();
        let at = Columns::new(rect, theme::MOD_CHECK + theme::SPACE_2);
        let handle = egui::Rect::from_center_size(
            egui::pos2(at.end - theme::MOD_HANDLE / 2.0, at.middle),
            egui::vec2(theme::MOD_HANDLE, 12.0),
        );
        let sense = egui::Sense::click_and_drag();
        let row = ui.interact(rect, id, sense);
        let grip = handle.expand2(egui::vec2(theme::SPACE_1, theme::SPACE_1));
        let grip = ui.interact(grip, id.with("handle"), sense);
        let hovered = (row.hovered() || grip.hovered()) && !self.mods.dragging();

        let painter = ui.painter();
        paint_row_back(painter, rect, false, hovered, Mark::None);
        let mut check = painter.clone();
        if !workshop.on {
            check.set_opacity(theme::DIMMED);
        }
        widgets::paint_check(&check, at.check, item.on, row.hovered());
        let handle_color = if hovered {
            theme::INK_MUTED
        } else {
            theme::INK_FAINT.gamma_multiply(0.24)
        };
        widgets::paint_handle(painter, handle, handle_color);

        let mut end = handle.left() - theme::SPACE_2;
        let left_out = game_setup::left_out(workshop, item);
        if left_out {
            let words = "Not loaded";
            end = widgets::paint_centred_to(ui, words, Text::Label, theme::WARN, end, at.middle)
                .left()
                - theme::SPACE_2;
        }
        let color = if item.on && workshop.on {
            theme::INK
        } else {
            theme::INK_FAINT
        };
        let (_, cut) = widgets::paint_centred_within(
            ui,
            &title,
            Text::Body,
            color,
            at.words,
            at.middle,
            end - at.words,
        );
        widgets::name_check(&row, item.on, &title);
        if left_out {
            widgets::describe(ui, &row, "Not loaded");
        }
        widgets::name(&grip, &format!("Menu of {title}"));
        widgets::focus_outline(ui, &row);
        widgets::focus_outline(ui, &grip);
        let row = if left_out {
            row.on_hover_text(format!(
                "{} loads the first {} items that are on. Turn off an item above this one to load it.",
                frame.game,
                game_setup::MAX_ITEMS,
            ))
        } else if cut {
            row.on_hover_text(&title)
        } else {
            row
        };
        let grip = grip.on_hover_text("Drag to move this item. Click to open its menu.");

        let primary = egui::PointerButton::Primary;
        let menu = [&row, &grip].into_iter().find(|r| r.secondary_clicked());
        if row.drag_started_by(primary) || grip.drag_started_by(primary) {
            events.push(RowEvent::ItemDrag(item.id.clone()));
        } else if row.clicked() {
            let action = ItemAction::Switch(!item.on);
            events.push(RowEvent::Item(item.id.clone(), action));
        } else if let Some(from) = menu.or(grip.clicked().then_some(&grip)) {
            let pointer = from.interact_pointer_pos();
            events.push(RowEvent::ItemMenu(ItemMenu {
                at: pointer.unwrap_or(from.rect.left_bottom()),
                id: item.id.clone(),
                opener: pointer.is_none().then_some(from.id),
                focus: pointer.is_none(),
            }));
        }
    }

    /// What the card about the Override folder says, until the player
    /// answered it for the game of `listing`.
    pub(super) fn override_question(&self, listing: &Listing) -> Option<[String; 2]> {
        let answered = self.config.override_answered.contains(&listing.game);
        (!answered).then(|| game_setup::override_question(listing))?
    }

    /// The card that asks once for each game whether kjk loads the files
    /// that were in the Override folder before.
    pub(super) fn override_card(
        &mut self,
        ui: &mut egui::Ui,
        listing: &Listing,
        question: &[String; 2],
    ) {
        let [files, choice] = question;
        let (mut load, mut skip) = (false, false);
        bordered(ui, theme::SURFACE, theme::LINE, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(theme::SPACE_3 as i8, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = theme::SPACE_1;
                    widgets::wrapped(ui, files, Text::Body, theme::INK_BRIGHT);
                    widgets::wrapped(ui, choice, Text::Label, theme::INK_MUTED);
                    buttons(ui, |ui| {
                        load = widgets::compact_primary(ui, "Use Override").clicked();
                        skip = widgets::compact_button(ui, "Skip Override").clicked();
                    });
                });
        });
        if load {
            self.answer_override(listing.game.clone());
        } else if skip {
            // The card is answered once the service turned the folder off.
            self.switch_part(Part::Override, false);
        }
    }

    /// Remembers that the player answered the card about the Override
    /// folder of `game`.
    pub(super) fn answer_override(&mut self, game: String) {
        if self.config.override_answered.insert(game) {
            self.save();
        }
    }

    /// Turns a part of the game on or off as one revision.
    pub(super) fn switch_part(&mut self, part: Part, on: bool) {
        if let Some(key) = part.key() {
            let command = json!({ "cmd": "foundation", "part": key, "on": on });
            self.edit_commands(vec![command], move |listing| {
                game_setup::set_part(listing, part, on);
            });
        }
    }

    /// Does `action` with the Steam Workshop item `id`.
    pub(super) fn item_action(
        &mut self,
        ctx: &egui::Context,
        listing: &Listing,
        id: &str,
        action: ItemAction,
    ) {
        let order = game_setup::item_order(listing);
        let one = BTreeSet::from([id.to_string()]);
        let new = match action {
            ItemAction::Switch(on) => {
                let command = json!({ "cmd": "workshop_item", "item": id, "on": on });
                let id = id.to_string();
                self.edit_commands(vec![command], move |listing| {
                    game_setup::set_item(listing, &id, on);
                });
                return;
            }
            ItemAction::Page => {
                if let Some(item) = game_setup::items(listing).iter().find(|item| item.id == id) {
                    ctx.open_url(egui::OpenUrl::new_tab(item.page()));
                }
                return;
            }
            ItemAction::Top | ItemAction::Bottom => {
                list::to_end(&order, &one, action == ItemAction::Top)
            }
            ItemAction::Up | ItemAction::Down => {
                list::nudge(&order, &one, action == ItemAction::Up)
            }
        };
        self.move_item(&order, id, new);
    }

    /// Moves the Steam Workshop item `id` as one revision, from the order
    /// `order` to the order `new`.
    pub(super) fn move_item(&mut self, order: &[String], id: &str, new: Vec<String>) {
        if order != new {
            self.edit_commands(list::move_item(&new, id), move |listing| {
                game_setup::reorder_items(listing, &new);
            });
        }
    }
}

/// The items of the menu of a Steam Workshop item, and which one the player
/// picked.
pub(super) fn item_menu_items(
    ui: &mut egui::Ui,
    listing: &Listing,
    menu: &mut ItemMenu,
) -> Option<ItemAction> {
    let items = game_setup::items(listing);
    let at = items.iter().position(|item| item.id == menu.id)?;
    let (first, last) = (at == 0, at + 1 == items.len());
    let on = items[at].on;
    let mut picked = None;
    for (words, action, enabled) in [
        (
            if on { "Turn off" } else { "Turn on" },
            ItemAction::Switch(!on),
            true,
        ),
        ("Move to top", ItemAction::Top, !first),
        ("Move up", ItemAction::Up, !first),
        ("Move down", ItemAction::Down, !last),
        ("Move to bottom", ItemAction::Bottom, !last),
        ("Open Steam page", ItemAction::Page, true),
    ] {
        if action == ItemAction::Page {
            menu_line(ui);
        }
        let response = menu_item(ui, words, "", false, enabled);
        if std::mem::take(&mut menu.focus) {
            response.request_focus();
        }
        if response.clicked() {
            picked = Some(action);
        }
    }
    picked
}
