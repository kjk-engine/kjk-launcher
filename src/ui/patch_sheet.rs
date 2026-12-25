//! The sheet that makes a patch of two mods. It lists the fields that both
//! mods set to different values, and the player chooses the value of each one.
//! The patch is a small mod with these values.

use super::ask::Held;
use super::*;
use crate::patch::{Choices, Field, SEARCH_FROM};
use crate::service::names::Names;
use crate::service::{Answer, Query};
use serde_json::json;

/// How wide the sheet is, when the window has the room.
const WIDTH: f32 = 680.0;

/// How wide the column with the values of one mod is.
const VALUES: f32 = 180.0;

/// The open sheet.
pub(super) struct Sheet {
    /// The two mods, the one that loads first at the front.
    mods: [String; 2],
    /// The profile that gets the patch.
    profile: String,
    /// The revision that the values are of. The sheet reads them again after
    /// another change of the mods.
    rev: Option<u64>,
    choices: Option<Choices>,
    /// Why kjk cannot say which values the two mods have.
    unread: Option<String>,
    /// Why kjk did not make the patch.
    problem: Option<String>,
    /// Whether kjk is making the patch now.
    making: bool,
    search: String,
    /// The field whose row has the focus.
    row: Option<String>,
    /// What gets the focus on the next frame.
    focus: Option<Focus>,
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    /// The first row, once the values are there.
    Rows,
    /// The main button, once it works again.
    Main,
}

/// What the player did in the sheet.
enum Act {
    Cancel,
    Make,
    /// Selected the value of the mod at this side for the fields at these
    /// places.
    Pick(Vec<usize>, usize),
}

impl Sheet {
    fn new(mods: [String; 2], profile: String) -> Sheet {
        Sheet {
            mods,
            profile,
            rev: None,
            choices: None,
            unread: None,
            problem: None,
            making: false,
            search: String::new(),
            row: None,
            focus: None,
        }
    }

    /// Whether the sheet stays open while Mods shows `profile`.
    pub(super) fn stays_for(&self, profile: Option<&str>) -> bool {
        profile == Some(&self.profile)
    }

    /// Takes the values of the two mods. When the service went away before it
    /// answered, the sheet asks again later.
    fn read(&mut self, answer: Answer, names: &Names) {
        let answer = match answer {
            Ok(answer) => Choices::read(&answer)
                .ok_or_else(|| "The launcher cannot read the values of the two mods.".to_string()),
            Err(refusal) if refusal.stopped() => {
                self.rev = None;
                return;
            }
            Err(refusal) => Err(refusal.sentence_with(names, &self.mods)),
        };
        self.unread = answer.as_ref().err().cloned();
        let Ok(new) = answer else { return };
        self.mods = new.mods.clone();
        match &mut self.choices {
            Some(choices) => choices.renew(new),
            None => {
                self.choices = Some(new);
                self.focus = Some(Focus::Rows);
            }
        }
    }

    /// The choices, unless kjk cannot make a patch of the two mods any more.
    fn choices(&self) -> Option<&Choices> {
        let choices = self.choices.as_ref()?;
        (self.unread.is_none() && !choices.fields.is_empty()).then_some(choices)
    }

    /// The line below the title.
    fn intro(&self) -> (String, egui::Color32) {
        if let Some(why) = self.problem.as_ref().or(self.unread.as_ref()) {
            return (why.clone(), theme::ERROR);
        }
        let words = match &self.choices {
            None => "kjk is reading the values of the two mods…".into(),
            Some(choices) if choices.fields.is_empty() => {
                "The two mods do not set any field to different values now.".into()
            }
            Some(Choices { fields, count, .. }) if *count > fields.len() => format!(
                "Choose the value of each field. The list has the first {} of {count} fields, and the patch changes only these.",
                fields.len()
            ),
            Some(_) => "Choose the value of each field. The patch is a small mod with these values.".into(),
        };
        (words, theme::INK_MUTED)
    }
}

/// Where the two choices of the line `rect` are. The scroll bar has the room
/// at the end of the line.
fn cells(rect: egui::Rect) -> [egui::Rect; 2] {
    let end = rect.right() - theme::SPACE_3;
    [2.0, 1.0].map(|n| {
        rect.with_min_x(end - n * VALUES)
            .with_max_x(end - (n - 1.0) * VALUES)
    })
}

fn search_id() -> egui::Id {
    egui::Id::unique("patch search")
}

/// A choice that fills `rect`: a ring and `words`, which are cut when they are
/// too long. Also says whether they were cut.
fn choice(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    words: &str,
    on: bool,
) -> (egui::Response, bool) {
    let mut response = (ui.interact(rect, id, egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let middle = egui::pos2(rect.left() + widgets::RING / 2.0, rect.center().y);
    widgets::paint_ring(ui.painter(), middle, on);
    let color = match on || response.contains_pointer() {
        true => theme::INK,
        false => theme::INK_MUTED,
    };
    let cut = value(ui, rect, words, color);
    widgets::name_choice(&response, on, words);
    // The outline of the focus does not touch the rows and the ring beside it.
    let inner = rect.shrink2(egui::vec2(0.0, theme::SPACE_2));
    let whole = std::mem::replace(
        &mut response.rect,
        inner.with_max_x(rect.right() - theme::SPACE_3),
    );
    widgets::focus_outline(ui, &response);
    response.rect = whole;
    (response, cut)
}

/// Paints `words` in `rect` where the words of a choice are, and returns
/// whether they were cut.
fn value(ui: &egui::Ui, rect: egui::Rect, words: &str, color: egui::Color32) -> bool {
    let left = rect.left() + widgets::RING + theme::SPACE_2;
    let room = rect.right() - theme::SPACE_4 - left;
    widgets::paint_centred_within(ui, words, Text::Body, color, left, rect.center().y, room).1
}

/// What every row of the list needs.
struct Rows<'a> {
    choices: &'a Choices,
    names: &'a Names,
    /// How wide the column with the names of the fields is.
    name: f32,
}

impl<'a> Rows<'a> {
    fn new(ui: &egui::Ui, choices: &'a Choices, names: &'a Names) -> Rows<'a> {
        let widest = (choices.fields.iter())
            .map(|field| widgets::width(ui, &field.name(), Text::Body))
            .fold(0.0, f32::max);
        let room = cells(ui.available_rect_before_wrap())[0].left() - ui.cursor().left();
        Rows {
            choices,
            names,
            name: widest.min(room / 2.0) + theme::SPACE_4,
        }
    }

    /// The row of `field` in `rect`: its name, its record and the two values.
    /// Returns the side whose value the player selected. `focus` puts the
    /// focus on the selected value.
    fn row(&self, ui: &egui::Ui, rect: egui::Rect, field: &Field, focus: bool) -> Option<usize> {
        let id = egui::Id::unique("patch field").with(&field.id);
        let cells = cells(rect);
        let words = rect.with_max_x(cells[0].left() - theme::SPACE_2);
        let (name, record) = (field.name(), field.record());
        let paint = |words: &str, style, color, left: f32, end: f32| {
            widgets::paint_centred_within(
                ui,
                words,
                style,
                color,
                left,
                rect.center().y,
                end - left,
            )
            .1
        };
        let start = rect.left() + self.name;
        let end = start - theme::SPACE_4;
        let cut = paint(&name, Text::Body, theme::INK_BRIGHT, rect.left(), end)
            | paint(&record, Text::Label, theme::INK_FAINT, start, words.right());

        let other = (self.choices.other(field)).map(|other| {
            let other = self.names.in_quotes(other);
            format!("{other} loads after both mods and sets this field too, so the game uses its value.")
        });
        let why = field.why_not().map(str::to_string);
        let full = cut.then(|| format!("{record}/{name}"));
        let about = why.clone().or(other);
        // The reason is on the whole row, because nothing there can be pressed.
        let place = if why.is_some() { rect } else { words };
        let label = ui.interact(place, id, egui::Sense::hover());
        label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
        let read: Vec<&str> = [Some(record.as_str()), about.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        widgets::describe(ui, &label, &read.join("\n"));
        let tip: Vec<String> = full.into_iter().chain(about).collect();
        if !tip.is_empty() {
            label.tip(tip.join("\n"));
        }

        let selected = self.choices.side(field);
        let mut picked = None;
        for (side, cell) in cells.into_iter().enumerate() {
            let words = field.value(side);
            if why.is_some() {
                value(ui, cell, &words, theme::INK_FAINT);
                continue;
            }
            let on = selected == Some(side);
            // egui names the tooltip of the row `id.with(0)`.
            let (response, cut) = choice(ui, cell, id.with(("value", side)), &words, on);
            let of = self.names.in_quotes(&self.choices.mods[side]);
            widgets::describe(ui, &response, &format!("{name} in {of}"));
            if focus && side == selected.unwrap_or(0) {
                response.request_focus();
            }
            if response.clicked() {
                picked = Some(side);
            }
            if cut {
                response.tip(words);
            }
        }
        picked
    }
}

impl Ready {
    /// Opens the sheet for a patch of `mods` in the profile that Mods shows.
    pub(super) fn open_patch(&mut self, mods: [String; 2]) {
        if let Some(profile) = self.shown_profile() {
            self.mods.patch = Some(Sheet::new(mods, profile));
        }
    }

    /// Takes the service's answers for the sheet, and asks for the values when
    /// the sheet opens and after each change of the mods.
    fn patch_answers(&mut self) {
        let read = self.service.take_answer(Query::PatchValues);
        let made = self.service.take_answer(Query::Patch);
        let view = self.service.view();
        let Some(sheet) = &mut self.mods.patch else {
            // Mods showed another profile before kjk answered.
            if let Some(Err(refusal)) = made {
                let why = refusal.sentence_with(&view.names, &[]);
                let words = format!("kjk did not make the patch. {why}");
                self.notice = Some(Notice::Warn(words));
            }
            return;
        };
        if let Some(answer) = read {
            sheet.read(answer, &view.names);
        }
        if let Some(answer) = made.filter(|_| std::mem::take(&mut sheet.making)) {
            match answer {
                Ok(_) => {
                    self.mods.patch = None;
                    return;
                }
                Err(refusal) => {
                    sheet.problem = Some(refusal.sentence_with(&view.names, &sheet.mods));
                    sheet.focus = Some(Focus::Main);
                }
            }
        }
        let rev = Some(view.rev.max(view.shown));
        if sheet.rev != rev && !sheet.making && self.service.is_ready() {
            sheet.rev = rev;
            let request =
                json!({ "op": "patch_values", "profile": sheet.profile, "mods": sheet.mods });
            self.service.query(Query::PatchValues, request);
        }
    }

    /// Sends the choices of the open sheet, once the player agreed to change a
    /// locked profile.
    pub(super) fn make_patch(&mut self) {
        let Some(sheet) = &mut self.mods.patch else {
            return;
        };
        if let Some(command) = sheet.choices.as_ref().and_then(Choices::command) {
            sheet.making = true;
            sheet.problem = None;
            let target = json!({ "profile": sheet.profile });
            (self.service).apply_query(Query::Patch, target, vec![command]);
        }
    }

    /// Whether the right stick of a controller scrolls the list of the sheet.
    pub(super) fn patch_scrolls(&self) -> bool {
        let list = self.mods.patch.as_ref().and_then(Sheet::choices);
        list.is_some() && self.mods.locked.is_none()
    }

    /// The sheet, over a scrim, while it is open.
    pub(super) fn patch_window(&mut self, ctx: &egui::Context) {
        self.patch_answers();
        let Some(mut sheet) = self.mods.patch.take() else {
            return;
        };
        let names = &self.service.view().names;
        let [one, other] = sheet.mods.each_ref().map(|name| names.in_quotes(name));
        let title = format!("Patch for {one} and {other}");
        let typing = ctx.memory(|m| m.had_focus_last_frame(search_id()));
        let mut act = None;
        // The bar at the top stays in sight, and so do the hints for a
        // controller at the bottom.
        let window = ctx.content_rect().size() - egui::Vec2::splat(2.0 * theme::TOP_BAR);
        let width = WIDTH.min(window.x);
        let escape = dialogs::dialog_sized(ctx, "patch sheet", &title, width, |ui, _| {
            let (words, color) = sheet.intro();
            widgets::wrapped(ui, words, Text::Label, color);
            // The buttons and the margins of the sheet are below the list.
            let below = theme::SPACE_6 + dialogs::button_height(ui) + theme::SPACE_6;
            let end = window.y - theme::SPACE_6 - below;
            let room = end - ui.min_rect().height();
            let works = !sheet.making;
            let list = |ui: &mut egui::Ui| self.patch_list(ui, &mut sheet, room);
            act = ui.add_enabled_ui(works, list).inner;
            ui.add_space(theme::SPACE_6);
            act = self.patch_buttons(ui, &sheet).or(act.take());
        });
        sheet.focus = None;
        // Escape in the search only leaves the field.
        if escape && !typing && !sheet.making {
            act = Some(Act::Cancel);
        }
        self.mods.patch = Some(sheet);
        if let Some(act) = act {
            self.patch_act(act);
        }
    }

    fn patch_act(&mut self, act: Act) {
        let Some(sheet) = &mut self.mods.patch else {
            return;
        };
        match act {
            Act::Cancel => self.mods.patch = None,
            Act::Make => {
                let profile = sheet.profile.clone();
                self.change(&[profile], Held::Patch);
            }
            Act::Pick(places, side) => {
                if let Some(choices) = &mut sheet.choices {
                    choices.pick(&places, side);
                }
            }
        }
    }

    /// The names of the two mods, and below them the list of the fields, which
    /// are `room` high together at most.
    fn patch_list(&self, ui: &mut egui::Ui, sheet: &mut Sheet, room: f32) -> Option<Act> {
        sheet.choices()?;
        let choices = sheet.choices.as_ref()?;
        let names = &self.service.view().names;
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(theme::SPACE_3);
        let line = egui::vec2(ui.available_width(), theme::LIST_ROW);
        let (head, _) = ui.allocate_exact_size(line, egui::Sense::hover());
        if choices.fields.len() >= SEARCH_FROM {
            let size = egui::vec2(theme::SEARCH_WIDTH, theme::COMPACT);
            let place = egui::Align2::LEFT_CENTER.align_size_within_rect(size, head);
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(place));
            let words = &mut sheet.search;
            widgets::search_field(
                ui,
                search_id(),
                size.x,
                "Search records or fields",
                words,
                false,
            );
        }
        let shown = choices.found(&sheet.search);
        for (side, cell) in cells(head).into_iter().enumerate() {
            let id = egui::Id::unique("patch mod").with(side);
            let one = &choices.mods[side];
            let on = choices.all_from(&shown, side);
            let (response, _) = choice(ui, cell, id, names.of_mod(one), on);
            let words = format!(
                "Use the value of {} for every field in the list.",
                names.in_quotes(one)
            );
            widgets::describe(ui, &response, &words);
            if response.clicked() {
                act = Some(Act::Pick(shown.clone(), side));
            }
            response.tip(words);
        }
        widgets::hairline(ui);

        let room = room - theme::SPACE_3 - line.y - theme::HAIRLINE;
        // The sheet keeps its height while the player searches.
        let height = room.min(line.y * choices.fields.len() as f32).max(line.y);
        let was = (sheet.row.as_ref())
            .and_then(|id| shown.iter().position(|at| choices.fields[*at].id == *id));
        let focus = sheet.focus == Some(Focus::Rows) && !self.nav.player_chose(ui.ctx());
        let mut focused = None;
        let list = |ui: &mut egui::Ui| {
            if shown.is_empty() {
                ui.add_space(theme::SPACE_3);
                widgets::muted(ui, "No record or field matches these words.");
                return;
            }
            let rows = Rows::new(ui, choices, names);
            focused = rows::rows(ui, shown.len(), was, |ui, rect, at| {
                let field = &choices.fields[shown[at]];
                let picked = rows.row(ui, rect, field, focus && at == 0);
                if let Some(side) = picked {
                    act = Some(Act::Pick(vec![shown[at]], side));
                }
            });
        };
        let place = ui.allocate_ui(egui::vec2(line.x, height), |ui| {
            play::scrolling(ui, "patch fields", self.sheet_scroll_delta, list);
        });
        if self.show_pad_ui() {
            self.nav.keep_in_view(ui.ctx(), place.response.rect);
        }
        if let Some(at) = focused {
            sheet.row = Some(choices.fields[shown[at]].id.clone());
        }
        act
    }

    fn patch_buttons(&self, ui: &mut egui::Ui, sheet: &Sheet) -> Option<Act> {
        let asking = |query| self.service.asking(query);
        let works = self.service.is_ready()
            && !(sheet.making || asking(Query::PatchValues) || asking(Query::Patch))
            && (sheet.choices()).is_some_and(|choices| choices.command().is_some());
        let focus = sheet.focus == Some(Focus::Main) && !self.nav.player_chose(ui.ctx());
        let status = sheet.making.then_some("kjk is making the patch…");
        let mut act = None;
        dialogs::sheet_buttons(ui, "patch sheet", status, |ui| {
            let cancel = |ui: &mut egui::Ui| widgets::ghost_button(ui, "Cancel", None);
            if ui.add_enabled_ui(!sheet.making, cancel).inner.clicked() {
                act = Some(Act::Cancel);
            }
            let make = |ui: &mut egui::Ui| dialogs::main_button(ui, "Make patch", focus);
            if ui.add_enabled_ui(works, make).inner.clicked() {
                act = Some(Act::Make);
            }
        });
        act
    }
}
