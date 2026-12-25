//! The rows of a long list, which all have the height `LIST_ROW`.

use super::nav;
use crate::theme;
use eframe::egui;

/// Draws a list of `count` rows with `row`, which gets the place and the
/// number of each row. Only the rows that the player can see or go to with a
/// key or a controller are drawn. `focus` is the row that had the focus on the
/// last frame. Returns the row that has it now.
pub(super) fn rows(
    ui: &mut egui::Ui,
    count: usize,
    focus: Option<usize>,
    mut row: impl FnMut(&mut egui::Ui, egui::Rect, usize),
) -> Option<usize> {
    let step = theme::LIST_ROW;
    let size = egui::vec2(ui.available_width(), step * count as f32);
    let (space, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    // The controls below keep their ids when other rows show, because the
    // rows are in a `Ui` of their own.
    let ui = &mut ui.new_child(egui::UiBuilder::new().id_salt("rows").max_rect(space));
    let near = near(ui.clip_rect().y_range(), space.top(), step);
    let ctx = ui.ctx().clone();
    let mut focused = None;
    for at in 0..count {
        let next_to_focus = focus.is_some_and(|focus| focus.abs_diff(at) <= 1);
        let an_end = at == 0 || at + 1 == count;
        if !(near.contains(&at) || next_to_focus || an_end) {
            continue;
        }
        let top = space.top() + step * at as f32;
        let rect = egui::Rect::from_x_y_ranges(space.x_range(), top..=top + step);
        if nav::has_focus_in(&ctx, || row(ui, rect, at)) {
            focused = Some(at);
        }
    }
    focused
}

/// The rows that are on the screen, with one more above and one more below.
/// `seen` is the part of the page on the screen, `top` is where the first row
/// starts, and a row is `step` high.
fn near(seen: egui::Rangef, top: f32, step: f32) -> std::ops::RangeInclusive<usize> {
    let row = |y: f32| ((y - top) / step).floor().max(0.0) as usize;
    row(seen.min).saturating_sub(1)..=row(seen.max) + 1
}
