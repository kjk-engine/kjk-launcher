//! The design system's controls, drawn with the `theme` tokens: buttons,
//! status words, hairlines and section labels.

use crate::service::names::plain;
use crate::service::view::{joined, Meaning, Part};
use crate::theme::{self, Text};
use eframe::egui::{self, CornerRadius, RichText, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Error,
    Muted,
}

impl Status {
    pub fn color(self) -> egui::Color32 {
        match self {
            Status::Ok => theme::OK,
            Status::Warn => theme::WARN,
            Status::Error => theme::ERROR,
            Status::Muted => theme::INK_FAINT,
        }
    }
}

/// Text in one of the design system's styles and colors.
pub fn text(words: impl Into<String>, style: Text, color: egui::Color32) -> RichText {
    RichText::new(plain(words))
        .font(theme::font(style))
        .color(color)
}

/// `words` on one line in `style`, for a control that is drawn by hand.
pub fn galley(
    ui: &egui::Ui,
    words: &str,
    style: Text,
    color: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    (ui.painter()).layout_no_wrap(plain(words), theme::font(style), color)
}

/// The words that show while the pointer is on a control.
pub trait Tip {
    fn tip(self, words: impl Into<String>) -> Self;

    /// As `tip`, for a control that does not work now.
    fn tip_disabled(self, words: impl Into<String>) -> Self;
}

impl Tip for egui::Response {
    fn tip(self, words: impl Into<String>) -> Self {
        self.on_hover_text(plain(words))
    }

    fn tip_disabled(self, words: impl Into<String>) -> Self {
        self.on_disabled_hover_text(plain(words))
    }
}

/// The menu under a button that the player opens and closes with a click.
/// `set` changes the menu, such as its width, and `add` draws its rows, which
/// touch. A controller stays in the menu while it is open. The menu closes
/// when the player picks a row with the mouse, the keyboard or a controller.
pub fn menu<'a, R>(
    button: &'a egui::Response,
    set: impl FnOnce(egui::Popup<'a>) -> egui::Popup<'a>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    let menu = egui::Popup::from_toggle_button_response(button)
        .frame(raised_frame())
        .align(egui::RectAlign::BOTTOM_START)
        .gap(theme::SPACE_1);
    set(menu).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        crate::ui::nav::set_active_layer(ui.ctx(), ui.layer_id());
        let drawn = add(ui);
        // egui itself closes a menu only after a click of the mouse.
        if crate::ui::nav::picked_with_key(ui) {
            ui.close();
        }
        drawn
    })
}

/// The button that clears a search field.
const CLEAR: &str = "×";

/// A search field, `width` wide and `COMPACT` high, with a clear button
/// while it has words. It takes the keyboard when `focus` is true.
pub fn search_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    width: f32,
    hint: &str,
    words: &mut String,
    focus: bool,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, theme::COMPACT), egui::Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(theme::RADIUS_MD),
        theme::SURFACE,
        Stroke::new(theme::HAIRLINE, theme::LINE),
        egui::StrokeKind::Inside,
    );
    let mut inner = rect.shrink2(egui::vec2(theme::SPACE_2, 0.0));
    let sign = (!words.is_empty()).then(|| {
        let mut sign = inner;
        sign.min.x = sign.max.x - self::width(ui, CLEAR, Text::Label);
        inner.max.x = sign.min.x - theme::SPACE_1;
        sign
    });
    // The field puts its words at its top, so it starts where the middle of
    // the small letters is in the middle of the box.
    inner.min.y = rect.center().y - x_middle(ui, Text::Label);
    let field = egui::TextEdit::singleline(words)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(theme::font(Text::Label))
        .text_color(theme::INK)
        .hint_text(text(hint, Text::Label, theme::INK_FAINT))
        .desired_width(inner.width());
    // A child that the line does not count, because the box has its room
    // already.
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(inner));
    let response = inside.add(field);
    crate::ui::nav::register(ui, &response, crate::ui::nav::Role::Normal, true);
    if focus {
        response.request_focus();
    }
    let Some(sign) = sign else { return };
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let sign = egui::UiBuilder::new().max_rect(sign).layout(layout);
    if text_button(&mut ui.new_child(sign), CLEAR).clicked() {
        words.clear();
    }
}

/// The page's one primary button: an `INK` fill with an `ON_INK` label.
pub fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let button = egui::Button::new(text(label, Text::Body, theme::ON_INK))
        .fill(theme::INK)
        // The outline makes it as high as a secondary button beside it.
        .stroke(Stroke::new(theme::HAIRLINE, theme::INK))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .wrap_mode(egui::TextWrapMode::Extend);
    add(ui, button)
}

/// A secondary button: a 1px `CONTROL_BORDER` outline and no fill.
pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    add(ui, outlined(label, Text::Body))
}

fn outlined(label: &str, style: Text) -> egui::Button<'static> {
    egui::Button::new(text(label, style, theme::INK))
        .fill(egui::Color32::TRANSPARENT)
        .stroke(Stroke::new(theme::HAIRLINE, theme::CONTROL_BORDER))
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .wrap_mode(egui::TextWrapMode::Extend)
}

/// A compact secondary button for the end of a row or the side of a line
/// of text: label-size words, `COMPACT` high, `SPACE_3` at each side.
pub fn compact_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    compact(ui, outlined(label, Text::Label))
}

/// How wide `compact_button` with these words is.
pub fn compact_width(ui: &egui::Ui, label: &str) -> f32 {
    width(ui, label, Text::Label) + 2.0 * theme::SPACE_3
}

/// Adds `button` as a compact one, whose words stay on one line. It uses no
/// child `Ui`, because a row that wraps cannot move a child `Ui` to its next
/// line.
fn compact(ui: &mut egui::Ui, button: egui::Button) -> egui::Response {
    let button = button
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .min_size(egui::vec2(0.0, theme::COMPACT))
        .wrap_mode(egui::TextWrapMode::Extend);
    let compact = egui::vec2(theme::SPACE_3, 0.0);
    let padding = std::mem::replace(&mut ui.spacing_mut().button_padding, compact);
    let response = add(ui, button);
    ui.spacing_mut().button_padding = padding;
    response
}

/// A compact primary button: an `INK` fill with label-size `ON_INK` words,
/// `COMPACT` high.
pub fn compact_primary(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let button = egui::Button::new(text(label, Text::Label, theme::ON_INK))
        .fill(theme::INK)
        .stroke(Stroke::NONE);
    compact(ui, button)
}

/// A compact primary button that opens a menu: `compact_primary` with a
/// painted chevron after its words.
pub fn compact_primary_menu(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let galley = galley(ui, label, Text::Label, theme::ON_INK);
    let gap = theme::SPACE_1 + theme::SIGN;
    let size = egui::vec2(galley.size().x + gap + 2.0 * theme::SPACE_3, theme::COMPACT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let fill = if response.hovered() {
        theme::INK_BRIGHT
    } else {
        theme::INK
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), fill);
    let top = egui::pos2(
        rect.left() + theme::SPACE_3,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(top, galley, theme::ON_INK);
    let middle = egui::pos2(
        rect.right() - theme::SPACE_3 - theme::SIGN / 2.0,
        rect.center().y,
    );
    paint_menu_chevron(painter, middle, theme::ON_INK);
    focus_outline(ui, &response);
    name(&response, label);
    response
}

/// A compact ghost button: label-size words with no outline, `COMPACT`
/// high, on a `LINE` fill under the pointer. A `dot` in its color comes
/// before the words.
pub fn ghost_button(ui: &mut egui::Ui, label: &str, dot: Option<egui::Color32>) -> egui::Response {
    ghost(ui, label, dot, theme::SPACE_2)
}

/// How wide `ghost_button` with these words and no dot is.
pub fn ghost_width(ui: &egui::Ui, label: &str) -> f32 {
    width(ui, label, Text::Label) + 2.0 * theme::SPACE_2
}

/// A ghost button at the left edge of a page or a panel. Its words start
/// where the text below it starts, and its fill under the pointer reaches
/// further to the left.
pub fn edge_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ghost(ui, label, None, 0.0)
}

/// A button with the words `label` for a row in a list. Its words stand on one
/// line with the words that [`paint_centred`] paints in the row, and they are
/// `INK_MUTED` until the pointer is on it, so that the names of the rows stand
/// out.
pub fn quiet_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let (rect, response, color) = row_button(ui, label, ghost_width(ui, label));
    let left = rect.left() + theme::SPACE_2;
    paint_centred(ui, label, Text::Label, color, left, rect.center().y);
    response
}

/// A button with three dots at the end of a row in a list, which opens the
/// menu of the row.
pub fn more_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, response, color) = row_button(ui, "More", theme::COMPACT);
    for x in [-1.0, 0.0, 1.0] {
        let dot = rect.center() + egui::vec2(x * theme::SPACE_1, 0.0);
        ui.painter().circle_filled(dot, theme::MORE_DOT, color);
    }
    response
}

/// The part that the buttons of a row have in common. Returns its place, its
/// response and the color of what is on it.
fn row_button(
    ui: &mut egui::Ui,
    label: &str,
    width: f32,
) -> (egui::Rect, egui::Response, egui::Color32) {
    let size = egui::vec2(width, theme::COMPACT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut color = theme::INK_MUTED;
    if response.hovered() {
        let round = CornerRadius::same(theme::RADIUS_MD);
        ui.painter().rect_filled(rect, round, theme::LINE);
        color = theme::INK;
    }
    focus_outline(ui, &response);
    name(&response, label);
    (rect, response, color)
}

/// A ghost button whose words start `inset` from its left end.
fn ghost(ui: &mut egui::Ui, label: &str, dot: Option<egui::Color32>, inset: f32) -> egui::Response {
    let galley = galley(ui, label, Text::Label, theme::INK);
    let lead = if dot.is_some() {
        theme::DOT + theme::SPACE_2
    } else {
        0.0
    };
    let size = egui::vec2(
        inset + galley.size().x + lead + theme::SPACE_2,
        theme::COMPACT,
    );
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    if response.hovered() {
        let mut fill = rect;
        fill.min.x -= theme::SPACE_2 - inset;
        painter.rect_filled(fill, CornerRadius::same(theme::RADIUS_MD), theme::LINE);
    }
    let mut left = rect.left() + inset;
    if let Some(color) = dot {
        painter.circle_filled(
            egui::pos2(left + theme::DOT / 2.0, rect.center().y),
            theme::DOT / 2.0,
            color,
        );
        left += lead;
    }
    let top = label_top(ui, &galley, Text::Label, rect.center().y);
    painter.galley(egui::pos2(left, top), galley, theme::INK);
    focus_outline(ui, &response);
    name(&response, label);
    response
}

/// Where the top of `galley` goes so that its words stand on one line with
/// a plain label in `style` whose middle is `middle`. A sign from another
/// font, such as "←", makes a line of text higher than a plain one.
fn label_top(ui: &egui::Ui, galley: &egui::Galley, style: Text, middle: f32) -> f32 {
    let baseline = |galley: &egui::Galley| {
        let row = galley.rows.first();
        row.and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
    };
    let letter = self::galley(ui, "x", style, theme::INK);
    let shift = match (baseline(&letter), baseline(galley)) {
        (Some(letter), Some(other)) => letter - other,
        _ => 0.0,
    };
    middle - letter.size().y / 2.0 + shift
}

/// A compact button in the AI color: an `AI` outline, `AI` words and a
/// light `AI` fill, for approving an AI's plan.
pub fn ai_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let button = egui::Button::new(text(label, Text::Label, theme::AI))
        .fill(theme::over_ground(theme::AI, 120))
        .stroke(Stroke::new(theme::HAIRLINE, theme::AI));
    compact(ui, button)
}

/// A compact number field, `COMPACT` high, that takes whole numbers in
/// `range`.
pub fn number_field(
    ui: &mut egui::Ui,
    value: &mut usize,
    range: std::ops::RangeInclusive<usize>,
) -> egui::Response {
    ui.scope(|ui| {
        let spacing = ui.spacing_mut();
        spacing.button_padding = egui::vec2(theme::SPACE_2, 0.0);
        spacing.interact_size = egui::vec2(theme::NUMBER_WIDTH, theme::COMPACT);
        add(ui, egui::DragValue::new(value).range(range))
    })
    .inner
}

/// A line of controls and words, all centred on one line `COMPACT` high.
pub fn line<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let size = egui::vec2(ui.available_width(), theme::COMPACT);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, add).inner
}

/// Adds controls at the right end of a line. `add` adds them from the left
/// to the right, because the Tab key goes through controls in the order in
/// which the launcher draws them. A layout from the right would turn that
/// order around.
pub fn at_end<R>(
    ui: &mut egui::Ui,
    align: egui::Align,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let id = ui.auto_id_with("line end");
    at_end_as(ui, id, align, add)
}

/// `at_end` for controls that keep their ids when the line changes before
/// them. `id` names them.
///
/// The launcher knows how wide the controls are only after it drew them. It
/// keeps their width for the next frame, and draws a frame again before it
/// shows when their width changed.
pub fn at_end_as<R>(
    ui: &mut egui::Ui,
    id: egui::Id,
    align: egui::Align,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let mut place = ui.available_rect_before_wrap();
    let (known, end) = (end_width(ui, id), place.right());
    // Words at the end stay on one line, so the room has some points more.
    let room = place.width().max(known) + theme::SPACE_1;
    place = place.with_min_x(end - known).with_max_x(end - known + room);
    let builder = egui::UiBuilder::new()
        .scope_id(id)
        .max_rect(place)
        .layout(egui::Layout::left_to_right(align));
    let mut inside = ui.new_child(builder);
    let inner = add(&mut inside);
    let mut drawn = inside.min_rect();
    if (drawn.width() - known).abs() > 0.1 {
        ui.data_mut(|data| data.insert_temp(id, drawn.width()));
        if !ui.is_sizing_pass() {
            ui.ctx()
                .request_discard("the controls at the end of a line");
        }
        // The page must not grow while the controls are out of their place.
        drawn = drawn.with_max_x(end).with_min_x(drawn.left().min(end));
    }
    ui.advance_cursor_after_rect(drawn);
    let mut response = inside.response();
    response.rect = drawn;
    egui::InnerResponse::new(inner, response)
}

/// How wide the controls `id` at the end of a line were.
fn end_width(ui: &egui::Ui, id: egui::Id) -> f32 {
    ui.data(|data| data.get_temp(id)).unwrap_or(0.0)
}

/// A line with `left` at its left end, in the room that the controls of
/// `right` leave at the right end. Both add their controls from the left to
/// the right.
pub fn sides<L, R>(
    ui: &mut egui::Ui,
    align: egui::Align,
    left: impl FnOnce(&mut egui::Ui) -> L,
    right: impl FnOnce(&mut egui::Ui) -> R,
) -> (L, R) {
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
    let layout = egui::Layout::left_to_right(align);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        let id = ui.auto_id_with("line end");
        let taken = end_width(ui, id) + ui.spacing().item_spacing.x;
        let mut room = ui.available_rect_before_wrap();
        room.max.x = (room.max.x - taken).max(room.min.x);
        let builder = egui::UiBuilder::new().max_rect(room).layout(layout);
        let left = ui.scope_builder(builder, left).inner;
        (left, at_end_as(ui, id, align, right).inner)
    })
    .inner
}

/// How far below the top of a line of text in `style` the middle of its
/// lower-case letters is. Text whose top is put this far above a line has
/// its x-height centred on that line.
pub fn x_middle(ui: &egui::Ui, style: Text) -> f32 {
    let galley = galley(ui, "x", style, theme::INK);
    let Some(row) = galley.rows.first() else {
        return galley.size().y / 2.0;
    };
    match row.glyphs.first() {
        Some(x) => row.pos.y + x.pos.y + x.uv_rect.offset.y + x.uv_rect.size.y / 2.0,
        None => galley.size().y / 2.0,
    }
}

/// How wide `words` are in `style`.
pub fn width(ui: &egui::Ui, words: &str, style: Text) -> f32 {
    galley(ui, words, style, theme::INK).size().x
}

/// How wide the ring of a choice is on the outside.
pub const RING: f32 = 14.0;

/// Paints the ring of a choice around `middle`. The ring is thick while the
/// choice is `on`.
pub fn paint_ring(painter: &egui::Painter, middle: egui::Pos2, on: bool) {
    let (width, color) = if on {
        (4.0, theme::INK)
    } else {
        (theme::HAIRLINE, theme::CONTROL_BORDER)
    };
    // The painter draws a circle's line outside its radius.
    painter.circle_stroke(middle, RING / 2.0 - width, Stroke::new(width, color));
}

/// Paints `words` with the middle of their x-height on `middle_y`, from
/// `left`, and returns where they are.
pub fn paint_centred(
    ui: &egui::Ui,
    words: &str,
    style: Text,
    color: egui::Color32,
    left: f32,
    middle_y: f32,
) -> egui::Rect {
    paint_centred_within(ui, words, style, color, left, middle_y, f32::INFINITY).0
}

/// `paint_centred`, cut with "…" when the words are wider than `room`.
/// Also says whether they were cut.
pub fn paint_centred_within(
    ui: &egui::Ui,
    words: &str,
    style: Text,
    color: egui::Color32,
    left: f32,
    middle_y: f32,
    room: f32,
) -> (egui::Rect, bool) {
    let galley = fitted(ui, words, theme::font(style), color, room);
    let cut = galley.elided;
    let top = egui::pos2(left, middle_y - x_middle(ui, style));
    let rect = egui::Rect::from_min_size(top, galley.size());
    ui.painter().galley(top, galley, color);
    (rect, cut)
}

/// Paints `words` as [`paint_centred`] does, but so that they end at
/// `right`.
pub fn paint_centred_to(
    ui: &egui::Ui,
    words: &str,
    style: Text,
    color: egui::Color32,
    right: f32,
    middle_y: f32,
) -> egui::Rect {
    let left = right - width(ui, words, style);
    paint_centred(ui, words, style, color, left, middle_y)
}

/// `words` in `style`, cut with "…" when they are wider than `room`.
pub fn cut_to(ui: &egui::Ui, words: &str, style: Text, room: f32) -> String {
    let galley = fitted(ui, words, theme::font(style), theme::INK, room);
    if !galley.elided {
        return words.to_string();
    }
    let glyphs = galley.rows.iter().flat_map(|row| row.glyphs.iter());
    glyphs.map(|glyph| glyph.chr).collect()
}

/// `words` on one line in `font`, cut with "…" at `room` when they are
/// wider. The galley's `elided` says whether they were cut.
pub fn fitted(
    ui: &egui::Ui,
    words: &str,
    font: egui::FontId,
    color: egui::Color32,
    room: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(plain(words), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    ui.painter().layout_job(job)
}

/// Words in one column of a list line.
#[derive(Clone, Copy)]
pub struct Cell<'a> {
    pub words: &'a str,
    pub style: Text,
    pub color: egui::Color32,
}

impl<'a> Cell<'a> {
    pub fn new(words: &'a str, style: Text, color: egui::Color32) -> Cell<'a> {
        Cell {
            words,
            style,
            color,
        }
    }
}

/// Where each column of a list starts, so the columns line up down the
/// list: each one `SPACE_8` after the widest words of the column before.
/// A column is never wider than `COLUMN_MAX`, so one long tag does not push
/// the other columns under the controls.
pub fn columns(ui: &egui::Ui, rows: &[Vec<Cell>]) -> Vec<f32> {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut starts = vec![0.0];
    for column in 0..count.saturating_sub(1) {
        let widest = rows
            .iter()
            .filter_map(|row| row.get(column))
            .map(|cell| width(ui, cell.words, cell.style))
            .fold(0.0, f32::max)
            .min(theme::COLUMN_MAX);
        starts.push(starts[column] + widest + theme::SPACE_8);
    }
    starts
}

/// One line of a list, `LIST_ROW` high: `cells` at the column `starts`,
/// centred on the line, and the controls of `right` at the right end.
/// A cell too wide for the room before the next column, or before the
/// controls, is cut with "…", and the line shows it whole under the pointer.
/// Screen readers read the words of the cells as one text.
pub fn list_line(
    ui: &mut egui::Ui,
    starts: &[f32],
    cells: &[Cell],
    right: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, theme::LIST_ROW), egui::Sense::hover());
    let words: Vec<&str> = (cells.iter().map(|cell| cell.words))
        .filter(|words| !words.is_empty())
        .collect();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, true, plain(words.join(", ")))
    });
    let middle = rect.center().y;
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let controls = ui
        .scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), |ui| {
            at_end(ui, egui::Align::Center, right).response.rect
        })
        .inner;
    let end = controls.left() - theme::SPACE_6;
    let mut cut = Vec::new();
    for (i, (cell, start)) in cells.iter().zip(starts).enumerate() {
        let left = rect.left() + start;
        let next = starts
            .get(i + 1)
            .map_or(end, |next| (rect.left() + next - theme::SPACE_4).min(end));
        let (_, was_cut) = paint_centred_within(
            ui,
            cell.words,
            cell.style,
            cell.color,
            left,
            middle,
            next - left,
        );
        if was_cut {
            cut.push(cell.words);
        }
    }
    if cut.is_empty() {
        response
    } else {
        response.tip(cut.join("\n"))
    }
}

/// A state word at the right of a list line, such as "Selected".
pub fn state_word(ui: &mut egui::Ui, word: &str, color: egui::Color32) {
    ui.label(text(word, Text::Label, color));
}

/// A button that is only its words, such as "Show details".
pub fn text_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let button = egui::Button::new(text(label, Text::Label, theme::INK))
        .frame(false)
        .wrap_mode(egui::TextWrapMode::Extend);
    add(ui, button)
}

/// Adds a control, with a 2px `INK` outline 2px outside it while it has
/// the keyboard/controller focus, and registers it in the controller focus ring.
pub fn add(ui: &mut egui::Ui, widget: impl egui::Widget) -> egui::Response {
    add_role(ui, widget, crate::ui::nav::Role::Normal)
}

/// Like `add`, with an explicit focus-ring priority `role`.
pub fn add_role(
    ui: &mut egui::Ui,
    widget: impl egui::Widget,
    role: crate::ui::nav::Role,
) -> egui::Response {
    let response = ui.add(widget);
    focus_outline_with(ui, &response, role, false);
    response
}

/// Names a control drawn by hand, for screen readers and for the scripts of
/// `ui/offscreen.rs`. egui names only its own controls.
pub fn name(response: &egui::Response, words: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, plain(words)));
}

/// Names a row drawn by hand that is `on` or off, such as a mod.
pub fn name_check(response: &egui::Response, on: bool, words: &str) {
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, plain(words)));
}

/// Names a choice drawn by hand, of which one at a time is `on`.
pub fn name_choice(response: &egui::Response, on: bool, words: &str) {
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, plain(words))
    });
}

/// Adds the other words of a row drawn by hand to its name, such as its tag,
/// for screen readers and for the scripts of `ui/offscreen.rs`. The row must
/// have a name.
pub fn describe(ui: &egui::Ui, response: &egui::Response, words: &str) {
    (ui.ctx()).accesskit_node_builder(response.id, |node| node.set_description(plain(words)));
}

/// The focus outline of `add`, for a control drawn by hand. A control that
/// gets the focus from the keyboard is scrolled into view. The outline may
/// reach past the edge of a scrolling list, so it is drawn a little outside
/// the list's own clip.
/// Adds a `TextEdit`, drawing the focus outline and marking it as a text
/// field in the controller focus ring (for D-pad vertical escape and
/// on-screen keyboard invocation).
pub fn add_text_edit(ui: &mut egui::Ui, widget: impl egui::Widget) -> egui::Response {
    let response = ui.add(widget);
    focus_outline_with(ui, &response, crate::ui::nav::Role::Normal, true);
    response
}

/// A compact choice pill for settings (e.g. Couch Mode: Auto / Always on / Off).
pub fn choice_button(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let button = if selected {
        egui::Button::new(text(label, Text::Label, theme::ON_INK))
            .fill(theme::INK)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(theme::RADIUS_MD))
            .min_size(egui::vec2(0.0, theme::COMPACT))
    } else {
        outlined(label, Text::Label).min_size(egui::vec2(0.0, theme::COMPACT))
    };
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(theme::SPACE_3, 0.0);
        add(ui, button)
    })
    .inner
}

/// The focus outline of `add`, for a control drawn by hand. Registers the
/// control in the controller focus ring.
pub fn focus_outline(ui: &egui::Ui, response: &egui::Response) {
    focus_outline_with(ui, response, crate::ui::nav::Role::Normal, false);
}

/// `focus_outline` with an explicit focus-ring `role`.
pub fn focus_outline_role(ui: &egui::Ui, response: &egui::Response, role: crate::ui::nav::Role) {
    focus_outline_with(ui, response, role, false);
}

/// Draws the focus outline without registering into the controller focus
/// ring (for top-bar tabs controlled by LB/RB).
pub fn focus_outline_unregistered(ui: &egui::Ui, response: &egui::Response) {
    paint_focus_outline(ui, response, theme::RADIUS_MD);
}

/// The focus outline of a row that has controls of its own after its words.
/// The focus ring has the row at `words`, so that a controller goes from there
/// to the controls. A page with rows opens with the focus on the `first` one.
pub fn focus_outline_row(ui: &egui::Ui, row: &egui::Response, words: egui::Rect, first: bool) {
    let role = if first {
        crate::ui::nav::Role::Landing
    } else {
        crate::ui::nav::Role::Normal
    };
    let mut place = row.clone();
    place.rect = words;
    crate::ui::nav::register(ui, &place, role, false);
    paint_focus_outline(ui, row, theme::RADIUS_SM);
}

fn focus_outline_with(
    ui: &egui::Ui,
    response: &egui::Response,
    role: crate::ui::nav::Role,
    is_text_edit: bool,
) {
    crate::ui::nav::register(ui, response, role, is_text_edit);
    paint_focus_outline(ui, response, theme::RADIUS_MD);
}

/// The outline around a control whose corners have the radius `radius`.
fn paint_focus_outline(ui: &egui::Ui, response: &egui::Response, radius: u8) {
    if response.gained_focus() {
        ui.scroll_to_rect(response.rect.expand2(egui::vec2(0.0, theme::SPACE_6)), None);
    }
    if crate::ui::nav::is_focused(ui, response) {
        let gap = theme::FOCUS_GAP + theme::FOCUS_WIDTH / 2.0;
        let clip = ui.clip_rect().expand(gap + theme::FOCUS_WIDTH);
        ui.painter().with_clip_rect(clip).rect_stroke(
            response.rect.expand(gap),
            CornerRadius::same(radius + gap as u8),
            Stroke::new(theme::FOCUS_WIDTH, theme::INK),
            egui::StrokeKind::Middle,
        );
    }
}

/// A check box with the focus outline.
pub fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    add(ui, egui::Checkbox::new(value, plain(label)))
}

/// A link to the web page `url`, with the focus outline. The words get a line
/// under them below the pointer.
pub fn link(ui: &mut egui::Ui, words: &str, url: &str) -> egui::Response {
    let words = text(words, Text::Label, theme::INK_MUTED);
    add(ui, egui::Hyperlink::from_label_and_url(words, url))
}

/// A command on one line, in a dark box that is `width` wide. A command that
/// is too long is cut with "…", and the pointer shows all of it.
pub fn command_line(ui: &mut egui::Ui, command: &str, width: f32) {
    let size = egui::vec2(width, theme::COMPACT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let radius = CornerRadius::same(theme::RADIUS_SM);
    ui.painter().rect_filled(rect, radius, theme::GROUND);
    let (left, room) = (
        rect.left() + theme::SPACE_2,
        rect.width() - 2.0 * theme::SPACE_2,
    );
    let (ink, middle) = (theme::INK_MUTED, rect.center().y);
    let (_, cut) = paint_centred_within(ui, command, Text::Mono, ink, left, middle, room);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, plain(command)));
    if cut {
        response.tip(command);
    }
}

/// Mono text, such as a path or a command line, that wraps only after a
/// path separator or a space, so no name is cut in two. A name longer
/// than the whole line is cut where it must be.
pub fn wrapped_mono(ui: &mut egui::Ui, words: &str, color: egui::Color32) {
    let room = ui.available_width();
    let lines = wrap_at_separators(words, |line| width(ui, line, Text::Mono) <= room);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for line in lines {
            ui.add(egui::Label::new(text(line, Text::Mono, color)).wrap());
        }
    });
}

/// Splits `words` into lines that each `fit`, breaking only after a `/`, a
/// `\` or a space. A piece that does not fit by itself gets a line of its
/// own.
pub fn wrap_at_separators(words: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut start = 0;
    for (at, c) in words.char_indices() {
        if matches!(c, '/' | '\\' | ' ') {
            let end = at + c.len_utf8();
            pieces.push(&words[start..end]);
            start = end;
        }
    }
    if start < words.len() {
        pieces.push(&words[start..]);
    }
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for piece in pieces {
        let longer = format!("{line}{piece}");
        if line.is_empty() || fits(longer.trim_end()) {
            line = longer;
        } else {
            lines.push(line.trim_end().to_string());
            line = piece.to_string();
        }
    }
    if !line.is_empty() {
        lines.push(line.trim_end().to_string());
    }
    lines
}

/// An 8px dot in the status color, then the word in the label style.
pub fn status(ui: &mut egui::Ui, status: Status, word: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_2;
        let size = egui::vec2(theme::DOT, theme::DOT);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), theme::DOT / 2.0, status.color());
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        ui.label(text(word, Text::Label, theme::INK));
    });
}

/// What the player pressed on a notice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoticeClick {
    pub dismissed: bool,
    /// The notice's own action, such as Undo.
    pub action: bool,
}

/// A notice: the dot in the status color, then the words in the label
/// style, wrapped over as many lines as they need, and "Dismiss" at the
/// right end. An `action`, such as "Undo", stands before Dismiss.
pub fn notice(ui: &mut egui::Ui, status: Status, words: &str, action: Option<&str>) -> NoticeClick {
    let words = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_2;
        dot(ui, status.color());
        ui.add(egui::Label::new(text(words, Text::Label, theme::INK)).wrap());
    };
    let buttons = |ui: &mut egui::Ui| NoticeClick {
        action: action.is_some_and(|action| text_button(ui, action).clicked()),
        dismissed: text_button(ui, "Dismiss").clicked(),
    };
    sides(ui, egui::Align::Min, words, buttons).1
}

/// A 1px `LINE` across the width.
pub fn hairline(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, theme::HAIRLINE), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::LINE);
}

/// A section's name in the label style, in `INK_FAINT`.
pub fn section_label(ui: &mut egui::Ui, words: &str) {
    ui.label(text(words, Text::Label, theme::INK_FAINT));
}

/// A `SURFACE` panel with `RADIUS_LG` corners, such as the update notice.
pub fn panel<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    panel_with(ui, egui::Margin::same(theme::SPACE_4 as i8), add)
}

/// A panel for one line of controls, `COMPACT` high.
pub fn bar<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    panel_with(ui, theme::BAR_PAD, |ui| line(ui, add))
}

/// A `SURFACE` panel with `RADIUS_LG` corners and the room `margin` inside.
pub fn panel_with<R>(
    ui: &mut egui::Ui,
    margin: egui::Margin,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(theme::SURFACE)
        .corner_radius(CornerRadius::same(theme::RADIUS_LG))
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A progress line: a 2px `INK` line on a 2px `LINE` track.
pub fn progress(ui: &mut egui::Ui, fraction: f32) {
    let width = ui.available_width();
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(width, theme::PROGRESS), egui::Sense::hover());
    paint_progress(ui.painter(), rect, fraction);
}

/// Paints a progress line in `rect`.
pub fn paint_progress(painter: &egui::Painter, rect: egui::Rect, fraction: f32) {
    painter.rect_filled(rect, 0.0, theme::LINE);
    let mut done = rect;
    done.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    painter.rect_filled(done, 0.0, theme::INK);
}

/// A `SURFACE_RAISED` frame with `RADIUS_LG` corners, for menus and dialogs.
pub fn raised_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::SURFACE_RAISED)
        .stroke(Stroke::new(theme::HAIRLINE, theme::LINE))
        .corner_radius(CornerRadius::same(theme::RADIUS_LG))
        .inner_margin(egui::Margin::same(theme::SPACE_3 as i8))
}

/// The version title in the display style with a chevron after it. A click
/// opens the version menu.
/// A title too wide for the room left is drawn smaller, down to the size
/// of the title style, and cut with "…" when it is still too wide. The
/// whole title then shows under the pointer.
pub fn version_title(ui: &mut egui::Ui, title: &str) -> egui::Response {
    let gap = theme::SPACE_3;
    let room = ui.available_width() - gap - theme::CHEVRON;
    let display = theme::font(Text::Display);
    let full = width(ui, title, Text::Display);
    let smallest = theme::font(Text::Title).size;
    let fits = (display.size * room / full.max(1.0)).floor();
    let font = egui::FontId::new(fits.clamp(smallest, display.size), display.family);
    let galley = fitted(ui, title, font, theme::INK, room);
    let cut = galley.elided;
    let height = theme::font(Text::Display).size.max(galley.size().y);
    let size = egui::vec2(galley.size().x + gap + theme::CHEVRON, height);
    // A fixed id keeps the menu open while the page around the title
    // changes its layout, as it does once the version's report comes in.
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let response = ui.interact(
        rect,
        egui::Id::unique("version title"),
        egui::Sense::click(),
    );
    let mut response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if cut {
        response = response.tip(title);
    }
    let painter = ui.painter();
    let top = egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    painter.galley(top, galley, theme::INK);
    let middle = egui::pos2(rect.right() - theme::CHEVRON / 2.0, rect.center().y);
    let stroke = Stroke::new(theme::FOCUS_WIDTH, theme::INK);
    chevron(painter, middle, theme::CHEVRON, stroke);
    focus_outline(ui, &response);
    name(&response, title);
    response
}

/// A chevron that points down, `width` wide, centred on `middle`.
fn chevron(painter: &egui::Painter, middle: egui::Pos2, width: f32, stroke: Stroke) {
    let half = width / 2.0;
    let tip = middle + egui::vec2(0.0, half / 2.0);
    painter.line_segment([middle + egui::vec2(-half, -half / 2.0), tip], stroke);
    painter.line_segment([tip, middle + egui::vec2(half, -half / 2.0)], stroke);
}

/// A row of the Settings page list, `LIST_ROW` high, with the page's name
/// in the label style. The open page is `INK` with a 1px `INK` line on the
/// list's right border, as the top bar marks the open tab. The others are
/// `INK_FAINT`.
pub fn nav_row(ui: &mut egui::Ui, words: &str, open: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, theme::LIST_ROW), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if open || response.hovered() {
        theme::INK
    } else {
        theme::INK_FAINT
    };
    paint_centred(ui, words, Text::Label, color, rect.left(), rect.center().y);
    if open {
        let x = rect.right() - theme::HAIRLINE / 2.0;
        ui.painter()
            .vline(x, rect.y_range(), Stroke::new(theme::HAIRLINE, theme::INK));
    }
    focus_outline(ui, &response);
    name(&response, words);
    response
}

/// A segmented control: the `options` side by side on a `SURFACE` strip
/// with 2px around them. The chosen one has a `LINE` fill and
/// `INK_BRIGHT` words, the others `INK_FAINT` words. Returns the option the
/// player clicked.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    chosen: Option<T>,
    options: &[(T, &str)],
) -> Option<T> {
    let mut clicked = None;
    egui::Frame::new()
        .fill(theme::SURFACE)
        .corner_radius(CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                for (value, words) in options {
                    let on = chosen == Some(*value);
                    let (fill, color) = if on {
                        (theme::LINE, theme::INK_BRIGHT)
                    } else {
                        (egui::Color32::TRANSPARENT, theme::INK_FAINT)
                    };
                    let button = egui::Button::new(text(*words, Text::Label, color))
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(theme::RADIUS_SM));
                    let response = ui
                        .scope(|ui| {
                            ui.spacing_mut().button_padding =
                                egui::vec2(theme::PILL_PAD, theme::SPACE_1);
                            add(ui, button)
                        })
                        .inner;
                    if response.clicked() && !on {
                        clicked = Some(*value);
                    }
                }
            });
        });
    clicked
}

/// A pill that the player clicks, `PILL` high on a `SURFACE` fill, with
/// `words` in the body style in `INK_BRIGHT`. A `dot` in its color comes
/// before the words, and a small chevron after them when the pill opens a
/// `menu`.
pub fn pill(
    ui: &mut egui::Ui,
    words: &str,
    dot: Option<egui::Color32>,
    menu: bool,
) -> egui::Response {
    let format = egui::TextFormat::simple(theme::font(Text::Body), theme::INK_BRIGHT);
    let job = egui::text::LayoutJob::single_section(plain(words), format);
    pill_of(ui, job, words, dot, menu)
}

fn pill_of(
    ui: &mut egui::Ui,
    job: egui::text::LayoutJob,
    words: &str,
    dot: Option<egui::Color32>,
    menu: bool,
) -> egui::Response {
    let galley = ui.painter().layout_job(job);
    let gap = theme::SPACE_2 + theme::DOT;
    let room = [dot.is_some(), menu].iter().filter(|on| **on).count() as f32 * gap;
    let size = egui::vec2(galley.size().x + room + 2.0 * theme::PILL_PAD, theme::PILL);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    let fill = if response.hovered() {
        theme::SURFACE_RAISED
    } else {
        theme::SURFACE
    };
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS_MD), fill);
    let mut left = rect.left() + theme::PILL_PAD;
    if let Some(color) = dot {
        let middle = egui::pos2(left + theme::DOT / 2.0, rect.center().y);
        painter.circle_filled(middle, theme::DOT / 2.0, color);
        left += gap;
    }
    let top = egui::pos2(left, rect.center().y - galley.size().y / 2.0);
    let words_right = left + galley.size().x;
    painter.galley(top, galley, theme::INK_BRIGHT);
    if menu {
        let middle = egui::pos2(
            words_right + theme::SPACE_2 + theme::DOT / 2.0,
            rect.center().y,
        );
        chevron(
            painter,
            middle,
            theme::DOT,
            Stroke::new(theme::HAIRLINE * 1.5, theme::INK_FAINT),
        );
    }
    focus_outline(ui, &response);
    name(&response, words);
    response
}

/// The color of the words of a part of a health line.
pub fn meaning_color(meaning: Meaning) -> egui::Color32 {
    match meaning {
        Meaning::Ready => theme::INK,
        Meaning::Warnings => theme::WARN,
        Meaning::CantStart | Meaning::Problems | Meaning::Paused => theme::ERROR,
    }
}

/// The parts of a health line on one line, each in its color, with " · "
/// between them.
fn health_words(parts: &[Part], style: Text) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut add = |words: &str, color: egui::Color32| {
        let format = egui::TextFormat::simple(theme::font(style), color);
        job.append(&plain(words), 0.0, format);
    };
    for (n, (meaning, words)) in parts.iter().enumerate() {
        if n > 0 {
            add(" · ", theme::INK_FAINT);
        }
        add(words, meaning_color(*meaning));
    }
    job
}

/// The dot before a health line: `OK` for a profile that is ready, and
/// else the color of the line's first part.
fn health_dot(parts: &[Part]) -> egui::Color32 {
    match parts.first() {
        Some((Meaning::Ready, _)) | None => theme::OK,
        Some((meaning, _)) => meaning_color(*meaning),
    }
}

/// A health line, such as "Ready · 2 warnings": a dot, then the parts in
/// the label style, each in the color of its meaning.
pub fn health(ui: &mut egui::Ui, parts: &[Part]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_2;
        let size = egui::vec2(theme::DOT, theme::DOT);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), theme::DOT / 2.0, health_dot(parts));
        ui.add(egui::Label::new(health_words(parts, Text::Label)).extend());
    });
}

/// A pill with the parts of a health line, such as "1 problem · 2
/// warnings", in the same words and colors as that line.
pub fn health_pill(ui: &mut egui::Ui, parts: &[Part]) -> egui::Response {
    let words = health_words(parts, Text::Body);
    pill_of(ui, words, &joined(parts), Some(health_dot(parts)), false)
}

/// A dot in `color`, `DOT` wide, centred on the middle of a line of text
/// in the label style.
pub fn dot(ui: &mut egui::Ui, color: egui::Color32) {
    let size = egui::vec2(theme::DOT, x_middle(ui, Text::Label) * 2.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), theme::DOT / 2.0, color);
}

/// A row of a menu: words on the left in `style` (a tag in the mono style)
/// and a state word on the right. The row is highlighted under the pointer.
pub fn menu_row(ui: &mut egui::Ui, left: &str, style: Text, state: &str) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, theme::ROW), egui::Sense::click());
    let painter = ui.painter();
    if response.hovered() || crate::ui::nav::is_focused(ui, &response) {
        painter.rect_filled(rect, CornerRadius::same(theme::RADIUS_SM), theme::LINE);
    }
    let inset = rect.shrink2(egui::vec2(theme::SPACE_2, 0.0));
    let state = painter.text(
        inset.right_center(),
        egui::Align2::RIGHT_CENTER,
        plain(state),
        theme::font(Text::Label),
        theme::INK_MUTED,
    );
    let room = state.left() - inset.left() - theme::SPACE_3;
    let galley = fitted(ui, left, theme::font(style), theme::INK, room);
    let cut = galley.elided;
    let top = egui::pos2(inset.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(top, galley, theme::INK);
    focus_outline(ui, &response);
    name(&response, left);
    if cut {
        response.tip(left)
    } else {
        response
    }
}

/// A page's title in the title style.
pub fn page_title(ui: &mut egui::Ui, words: &str) {
    ui.label(text(words, Text::Title, theme::INK));
    ui.add_space(theme::SPACE_4);
}

/// A sentence that continues on a new line when the room ends.
pub fn wrapped(ui: &mut egui::Ui, words: impl Into<String>, style: Text, color: egui::Color32) {
    ui.add(egui::Label::new(text(words, style, color)).wrap());
}

/// A sentence in the body style, in `INK_MUTED`.
pub fn muted(ui: &mut egui::Ui, words: impl Into<String>) {
    ui.label(text(words, Text::Body, theme::INK_MUTED));
}

/// A row of a list: `left` stacks its lines on the left, and the controls of
/// `right` are at the right end. The left lines wrap before the room kept for
/// the controls.
pub fn row(ui: &mut egui::Ui, left: impl FnOnce(&mut egui::Ui), right: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(theme::SPACE_3);
    ui.horizontal(|ui| {
        let width = (ui.available_width() - theme::ROW_CONTROLS).max(0.0);
        ui.vertical(|ui| {
            ui.set_max_width(width);
            left(ui);
        });
        at_end(ui, egui::Align::Center, right);
    });
    ui.add_space(theme::SPACE_3);
}

/// A switch, then `label` in the body style. The switch is a `SWITCH` pill
/// with a `SWITCH_KNOB` knob. Off, the track is `CONTROL_BORDER` and an
/// `INK_BRIGHT` knob sits at the left. On, the track is `INK` and a
/// `GROUND` knob sits at the right. A click on the switch or on its words
/// turns it over, and so does Space while it has the focus.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let galley = galley(ui, label, Text::Body, theme::INK);
    let size = egui::vec2(
        theme::SWITCH.x + theme::SWITCH_GAP + galley.size().x,
        theme::SWITCH.y.max(galley.size().y),
    );
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let state = *on;
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, state, plain(label)));
    let how_on = ui.ctx().animate_bool_responsive(response.id, *on);
    let track = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - theme::SWITCH.y / 2.0),
        theme::SWITCH,
    );
    let painter = ui.painter();
    let radius = CornerRadius::same((theme::SWITCH.y / 2.0) as u8);
    painter.rect_filled(
        track,
        radius,
        theme::CONTROL_BORDER.lerp_to_gamma(theme::INK, how_on),
    );
    let inset = (theme::SWITCH.y - theme::SWITCH_KNOB) / 2.0 + theme::SWITCH_KNOB / 2.0;
    let x = egui::lerp((track.left() + inset)..=(track.right() - inset), how_on);
    painter.circle_filled(
        egui::pos2(x, track.center().y),
        theme::SWITCH_KNOB / 2.0,
        theme::INK_BRIGHT.lerp_to_gamma(theme::GROUND, how_on),
    );
    let top = egui::pos2(
        track.right() + theme::SWITCH_GAP,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(top, galley, theme::INK);
    focus_outline(ui, &response);
    response
}

/// Paints the check box of a mod row in `rect`. Off, it is a
/// `CONTROL_BORDER` outline on `GROUND`. On, it is an `INK_MUTED` outline
/// on `SURFACE_RAISED` with an `INK` check mark. Under the pointer the
/// outline is `INK`.
pub fn paint_check(painter: &egui::Painter, rect: egui::Rect, on: bool, hovered: bool) {
    let (fill, outline) = if on {
        (theme::SURFACE_RAISED, theme::INK_MUTED)
    } else {
        (theme::GROUND, theme::CONTROL_BORDER)
    };
    let outline = if hovered { theme::INK } else { outline };
    let radius = CornerRadius::same(theme::RADIUS_SM);
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(theme::HAIRLINE, outline),
        egui::StrokeKind::Inside,
    );
    if on {
        let at = |x: f32, y: f32| rect.min + egui::vec2(x, y) * rect.width();
        let mark = vec![at(0.26, 0.52), at(0.43, 0.69), at(0.75, 0.33)];
        painter.add(egui::Shape::line(mark, Stroke::new(1.5, theme::INK)));
    }
}

/// Paints a chip of a mod row: `words` in the label style in `color` on
/// `fill`, from `left`, centred on `middle`. Returns where the chip is.
pub fn paint_chip(
    ui: &egui::Ui,
    words: &str,
    fill: egui::Color32,
    color: egui::Color32,
    left: f32,
    middle: f32,
) -> egui::Rect {
    let galley = galley(ui, words, Text::Label, color);
    let pad = egui::vec2(6.0, 1.0);
    let size = galley.size() + 2.0 * pad;
    let rect = egui::Rect::from_min_size(egui::pos2(left, middle - size.y / 2.0), size);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS_SM), fill);
    // The words stand on one line with the mod's name.
    let top = middle - x_middle(ui, Text::Label);
    painter.galley(egui::pos2(rect.left() + pad.x, top), galley, color);
    rect
}

/// Paints a chevron `SIGN` wide, centred on `middle`: pointing right when
/// `open` is false, and down when it is true.
pub fn paint_fold(painter: &egui::Painter, middle: egui::Pos2, open: bool, color: egui::Color32) {
    let half = theme::SIGN / 2.0;
    let stroke = Stroke::new(1.5, color);
    let points = if open {
        vec![
            middle + egui::vec2(-half, -half / 2.0),
            middle + egui::vec2(0.0, half / 2.0),
            middle + egui::vec2(half, -half / 2.0),
        ]
    } else {
        vec![
            middle + egui::vec2(-half / 2.0, -half),
            middle + egui::vec2(half / 2.0, 0.0),
            middle + egui::vec2(-half / 2.0, half),
        ]
    };
    painter.add(egui::Shape::line(points, stroke));
}

/// Paints a menu chevron that points down, as after "Restored and fixed"
/// in the Mods header, `SIGN` wide and centred on `middle`.
pub fn paint_menu_chevron(painter: &egui::Painter, middle: egui::Pos2, color: egui::Color32) {
    chevron(painter, middle, theme::SIGN, Stroke::new(1.5, color));
}

/// Paints a pin centred on `middle`: a round head, a short bar under it
/// and a point below.
pub fn paint_pin(painter: &egui::Painter, middle: egui::Pos2, color: egui::Color32) {
    let s = theme::SIGN;
    let stroke = Stroke::new(1.5, color);
    let head = middle + egui::vec2(0.0, -s * 0.3);
    painter.circle_filled(head, s * 0.32, color);
    let bar = middle.y + s * 0.1;
    painter.line_segment(
        [
            egui::pos2(middle.x - s * 0.45, bar),
            egui::pos2(middle.x + s * 0.45, bar),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(middle.x, bar),
            egui::pos2(middle.x, middle.y + s * 0.7),
        ],
        stroke,
    );
}

/// Paints a padlock centred on `middle`, for a part of the game that is
/// always on.
pub fn paint_lock(painter: &egui::Painter, middle: egui::Pos2, color: egui::Color32) {
    let s = theme::SIGN;
    let body =
        egui::Rect::from_center_size(middle + egui::vec2(0.0, s * 0.2), egui::vec2(s, s * 0.7));
    painter.rect_filled(body, CornerRadius::same(1), color);
    let (x0, x1, top) = (middle.x - s * 0.3, middle.x + s * 0.3, middle.y - s * 0.6);
    let shackle = vec![
        egui::pos2(x0, body.top()),
        egui::pos2(x0, top + s * 0.15),
        egui::pos2(middle.x - s * 0.15, top),
        egui::pos2(middle.x + s * 0.15, top),
        egui::pos2(x1, top + s * 0.15),
        egui::pos2(x1, body.top()),
    ];
    painter.add(egui::Shape::line(shackle, Stroke::new(1.5, color)));
}

/// Paints a drag handle in `rect`: two columns of three dots.
pub fn paint_handle(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    for column in [0.25, 0.75] {
        for row in [0.2, 0.5, 0.8] {
            let at = rect.min + egui::vec2(column * rect.width(), row * rect.height());
            painter.circle_filled(at, 1.0, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line with words at its left end and two controls at its right end.
    /// The second control has the words `first` when the launcher begins to
    /// draw the frame, and `then` when it draws the frame again.
    fn line_end(ctx: &egui::Context, [first, then]: [&str; 2]) -> [egui::Rect; 3] {
        let mut found = [egui::Rect::NOTHING; 3];
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 100.0),
            )),
            ..egui::RawInput::default()
        };
        let mut shown = ctx.run_ui(input, |ui| {
            let again = ui.ctx().current_pass_index() > 0;
            let second = if again { then } else { first };
            let mut draw = |ui: &mut egui::Ui| {
                let (words, [one, two]) = sides(
                    ui,
                    egui::Align::Center,
                    |ui| ui.add(egui::Label::new("many words ".repeat(20)).truncate()),
                    |ui| ["One", second].map(|words| compact_button(ui, words)),
                );
                found = [words.rect, one.rect, two.rect];
            };
            draw(ui);
        });
        shown.textures_delta.clear();
        found
    }

    #[test]
    fn the_controls_at_the_end_of_a_line_are_in_their_place_on_the_first_frame() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        // The second frame has a longer button, and shows it in its place. In
        // the last one an answer comes while the launcher draws.
        let longer = "A longer second button";
        for second in [["Two"; 2], [longer; 2], ["Two"; 2], [longer, "Other"]] {
            let [words, one, two] = line_end(&ctx, second);
            assert!((two.right() - 400.0).abs() < 1.0, "{second:?}: {two}");
            assert!(one.right() < two.left(), "{second:?}: {one} {two}");
            assert!(words.right() < one.left(), "{second:?}: {words} {one}");
            assert!(words.width() > 100.0, "{second:?}: {words}");
        }
    }

    #[test]
    fn paths_wrap_only_at_separators_and_spaces() {
        let fits = |n: usize| move |line: &str| line.chars().count() <= n;
        let cases: [(&str, usize, &[&str]); 5] = [
            ("/Users/me/kjk", 40, &["/Users/me/kjk"]),
            (
                "/Users/me/Library/Application Support/kjk",
                20,
                &["/Users/me/Library/", "Application Support/", "kjk"],
            ),
            (
                r"C:\Games\kjk launcher\kjk-launcher.exe",
                16,
                &[r"C:\Games\kjk", r"launcher\", "kjk-launcher.exe"],
            ),
            (
                "\"/opt/kjk-launcher\" --play %command%",
                20,
                &["\"/opt/kjk-launcher\"", "--play %command%"],
            ),
            // A name longer than the line keeps a line of its own.
            (
                "/a/averyveryverylongname/b",
                8,
                &["/a/", "averyveryverylongname/", "b"],
            ),
        ];
        for (words, room, expected) in cases {
            assert_eq!(wrap_at_separators(words, fits(room)), expected, "{words}");
        }
    }
}
