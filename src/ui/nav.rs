//! Controller focus ring and deterministic row-based navigation.
//!
//! `egui`'s built-in directional search uses a ±45° cone, which skips
//! right-aligned row buttons when pressing Down from a left-aligned checkbox.
//! Instead, interactive widgets register into a double-buffered `FocusRing`
//! each frame (`next` built during the frame, `prev` used to navigate).
//! Widgets are grouped into visual rows by vertical overlap so every enabled
//! control in the active layer (modal, version popup, or page) is reachable.

use crate::pad::NavDir;
use crate::theme;
use eframe::egui;

/// Priority role used to pick the landing control when a screen opens or
/// when the focused control disappears/disables in pad mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Normal,
    /// Primary landing action of a page or dialog (Play, Install, dialog main button).
    Landing,
    /// Exit in the footer. A page that still loads can have no other control
    /// yet, and then the focus waits for one.
    Exit,
    /// Active job's Cancel button (highest priority while a download/install runs).
    CancelJob,
    /// Update button in the offer box (landing control when `--play` opens for an update).
    UpdateOffer,
    /// Currently selected row inside the open version menu popup.
    SelectedMenuRow,
}

/// One focusable control recorded during a frame.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: egui::Id,
    /// The part of the control that shows, or all of it while it is hidden.
    pub rect: egui::Rect,
    /// The edge of its list, while the control is scrolled out of the list.
    pub hidden: Option<f32>,
    pub layer_id: egui::LayerId,
    pub role: Role,
    pub is_text_edit: bool,
    /// Whether X on a controller opens a menu of this control.
    pub has_menu: bool,
}

impl Entry {
    /// How far down the window a controller meets the control. One that is
    /// scrolled out of its list counts at the edge of the list, so it comes
    /// after the controls above the list and before those below it.
    fn height(&self) -> f32 {
        self.hidden.unwrap_or(self.rect.center().y)
    }

    /// The order of the controls: from the top to the bottom, and then from
    /// the left to the right.
    fn order(&self, other: &Entry) -> std::cmp::Ordering {
        let (a, b) = (self.rect.center(), other.rect.center());
        (self.height().total_cmp(&other.height()))
            .then(a.y.total_cmp(&b.y))
            .then(a.x.total_cmp(&b.x))
    }

    /// Whether both controls are in one row.
    fn beside(&self, other: &Entry) -> bool {
        self.hidden == other.hidden && vertical_overlap(self.rect, other.rect)
    }
}

/// Persistent context key for the frame's collected focus entries.
fn next_ring_id() -> egui::Id {
    egui::Id::unique("kjk_launcher_focus_ring_next")
}

/// Persistent context key for an active modal/popup layer explicitly set this frame.
fn top_layer_id() -> egui::Id {
    egui::Id::unique("kjk_launcher_focus_top_layer")
}

/// Persistent context key indicating whether focus rings should paint even
/// when winit reports `focused == false` (gamescope / scripted emulator runs
/// where the window has never received an OS focus event).
fn unfocused_focus_id() -> egui::Id {
    egui::Id::unique("kjk_launcher_show_unfocused_focus")
}

pub fn set_show_unfocused_focus(ctx: &egui::Context, allow: bool) {
    ctx.data_mut(|data| {
        data.insert_temp(unfocused_focus_id(), allow);
    });
}

/// Returns whether `response` should display its controller/keyboard focus
/// highlight (honouring `egui::Memory::has_focus` when winit under gamescope
/// or a background test run reports `focused == false`).
pub fn is_focused(ui: &egui::Ui, response: &egui::Response) -> bool {
    if response.has_focus() {
        return true;
    }
    let allow = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(unfocused_focus_id()).unwrap_or(false));
    allow && ui.ctx().memory(|m| m.has_focus(response.id))
}

/// Records an enabled widget into the current frame's focus ring.
pub fn register(ui: &egui::Ui, response: &egui::Response, role: Role, is_text_edit: bool) {
    if !response.enabled() {
        return;
    }
    // A row that is cut by the edge of its list is where its visible part
    // is, and not beside the buttons below the list.
    let (whole, list) = (response.rect, ui.clip_rect());
    let visible = whole.intersect(list);
    let hidden = !visible.is_positive();
    let entry = Entry {
        id: response.id,
        rect: if hidden { whole } else { visible },
        hidden: hidden.then(|| whole.center().y.max(list.top()).min(list.bottom())),
        layer_id: response.layer_id,
        role,
        is_text_edit,
        has_menu: false,
    };
    #[cfg(test)]
    tests::note_column(ui, entry.id);
    ui.ctx().data_mut(|data| {
        let list = data.get_temp_mut_or_default::<Vec<Entry>>(next_ring_id());
        if let Some(existing) = list.iter_mut().find(|e| e.id == entry.id) {
            existing.rect = entry.rect;
            existing.hidden = entry.hidden;
            existing.layer_id = entry.layer_id;
            if entry.role != Role::Normal {
                existing.role = entry.role;
            }
            existing.is_text_edit |= entry.is_text_edit;
        } else {
            list.push(entry);
        }
    });
}

/// Marks the control of `response`, which is in the ring already, as one that
/// has a menu for X on a controller.
pub fn offer_menu(ui: &egui::Ui, response: &egui::Response) {
    ui.ctx().data_mut(|data| {
        let list = data.get_temp_mut_or_default::<Vec<Entry>>(next_ring_id());
        if let Some(entry) = list.iter_mut().find(|e| e.id == response.id) {
            entry.has_menu = true;
        }
    });
}

/// The controls that were drawn so far in this frame.
fn drawn(ctx: &egui::Context) -> Vec<Entry> {
    ctx.data(|data| data.get_temp::<Vec<Entry>>(next_ring_id()))
        .unwrap_or_default()
}

/// Whether the player pressed Enter or Space on a control in the layer of
/// `ui`. A controller presses Enter for its A button.
pub fn picked_with_key(ui: &egui::Ui) -> bool {
    let keys = [egui::Key::Enter, egui::Key::Space];
    let focused = ui.memory(|m| m.focused());
    ui.input(|i| keys.into_iter().any(|key| i.key_pressed(key)))
        && (drawn(ui.ctx()).iter())
            .any(|entry| Some(entry.id) == focused && entry.layer_id == ui.layer_id())
}

/// Draws controls with `add`, and returns whether one of them has the focus.
pub fn has_focus_in(ctx: &egui::Context, add: impl FnOnce()) -> bool {
    let before = drawn(ctx).len();
    add();
    let focused = ctx.memory(|m| m.focused());
    (drawn(ctx).iter().skip(before)).any(|entry| Some(entry.id) == focused)
}

/// Keeps the focus in the layer `layer_id` of an open menu. The first control
/// there gets the focus when a control behind the menu has it. No control has
/// it while none in the layer works, as on the first frame of a menu, on which
/// egui only measures it.
pub fn keep_in_layer(ctx: &egui::Context, layer_id: egui::LayerId) {
    let mut ring = drawn(ctx);
    ring.retain(|entry| entry.layer_id == layer_id);
    let focused = ctx.memory(|m| m.focused());
    if ring.iter().any(|entry| Some(entry.id) == focused) {
        return;
    }
    let first = ring.first().map(|entry| entry.id);
    ctx.memory_mut(|m| match (first, focused) {
        (Some(id), _) => m.request_focus(id),
        (None, Some(id)) => m.surrender_focus(id),
        (None, None) => {}
    });
}

/// Marks `layer_id` as the active modal/popup focus layer for this frame so
/// background widgets are excluded immediately on frame 1 of the overlay.
pub fn set_active_layer(ctx: &egui::Context, layer_id: egui::LayerId) {
    ctx.data_mut(|data| {
        data.insert_temp(top_layer_id(), Some(layer_id));
    });
}

/// The layer of the menu or the dialog that is open this frame.
fn active_layer(ctx: &egui::Context) -> Option<egui::LayerId> {
    ctx.data(|data| data.get_temp::<Option<egui::LayerId>>(top_layer_id()))
        .flatten()
}

/// Clears per-frame ring collection at the beginning of a frame.
pub fn begin_frame(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        data.insert_temp::<Vec<Entry>>(next_ring_id(), Vec::new());
        data.insert_temp::<Option<egui::LayerId>>(top_layer_id(), None);
    });
}

/// Finalizes the frame's ring, filtering to only the active interactive layer
/// and ordering entries top-to-bottom (then left-to-right) so bottom-panel
/// controls such as the Couch Mode Exit button never precede page content.
/// While a menu or a dialog is open, the ring has only its controls. It is
/// empty when none of them works.
pub fn finish_frame(ctx: &egui::Context) -> Vec<Entry> {
    let mut ring = drawn(ctx);
    #[cfg(test)]
    tests::note_backwards(ctx, &ring);
    match active_layer(ctx) {
        Some(top) => ring.retain(|entry| entry.layer_id == top),
        None => ctx.memory(|m| ring.retain(|entry| m.allows_interaction(entry.layer_id))),
    }
    ring.sort_by(Entry::order);
    ring
}

/// Double-buffered controller focus navigator.
#[derive(Default)]
pub struct FocusNav {
    /// Focusable controls collected during the previous frame.
    pub prev: Vec<Entry>,
    /// Preferred horizontal column X remembered across consecutive Up/Down moves.
    preferred_x: Option<f32>,
    /// Last focused widget ID (used to detect newly focused TextEdits).
    last_focused: Option<egui::Id>,
    /// Focus ID to restore after a popup, a dialog or a view closes.
    pub return_focus: Option<egui::Id>,
    /// The control that opened the open view, such as the Library.
    opener: Option<egui::Id>,
    /// Whether a menu or a dialog was open on the last frame.
    covered: bool,
    /// The control that got the focus last without a press of the player.
    landed: Option<egui::Id>,
    /// Whether to request landing focus on the next frame (e.g. after a tab switch).
    pub want_landing: bool,
    /// When true, prefer `Role::UpdateOffer` over `Role::Landing` on initial focus
    /// (used when `--play` opened the window specifically because of an update).
    pub prefer_update: bool,
}

impl FocusNav {
    pub fn new(prefer_update: bool) -> Self {
        Self {
            prefer_update,
            ..Self::default()
        }
    }

    /// Resets preferred column X (for example after tab switch or mouse click).
    pub fn reset_column(&mut self) {
        self.preferred_x = None;
    }

    /// The control that has the focus, as the previous frame drew it.
    pub fn focused(&self, ctx: &egui::Context) -> Option<&Entry> {
        let focused = ctx.memory(|m| m.focused())?;
        self.prev.iter().find(|entry| entry.id == focused)
    }

    /// Whether the player went to the control that has the focus. This is
    /// false when no control on screen has it, and when the launcher itself
    /// gave it the focus for a controller.
    pub fn player_chose(&self, ctx: &egui::Context) -> bool {
        (self.focused(ctx)).is_some_and(|entry| Some(entry.id) != self.landed)
    }

    /// Whether the player types in the control that has the focus.
    pub fn typing(&self, ctx: &egui::Context) -> bool {
        self.focused(ctx).is_some_and(|entry| entry.is_text_edit)
    }

    /// Whether the player can reach a text field, which is one of the open
    /// dialog while a dialog is open.
    pub fn has_text_edit(&self) -> bool {
        self.prev.iter().any(|entry| entry.is_text_edit)
    }

    /// Call this when the player opens a view that takes the place of other
    /// controls. The control that opened it, or the button of the menu that
    /// did, gets the focus back when the view closes.
    pub fn opens_view(&mut self) {
        self.opener = if self.covered {
            self.return_focus
        } else {
            self.last_focused
        };
    }

    /// Call this when the open view closes. Without a control that opened
    /// it, `or` gets the focus.
    pub fn closes_view(&mut self, or: Option<egui::Id>) {
        self.return_focus = self.opener.take().or(or);
    }

    /// Computes the next widget to focus when moving in `dir` from `current`.
    pub fn step(&mut self, current: Option<egui::Id>, dir: NavDir) -> Option<egui::Id> {
        let rows = group_rows(&self.prev);
        if rows.is_empty() {
            return None;
        }
        let Some((row_idx, col_idx)) = current.and_then(|id| find_in_rows(&rows, id)) else {
            // The player asked for the focus, so Exit will do.
            return pick_landing(&self.prev, self.prefer_update)
                .or_else(|| self.prev.first().map(|entry| entry.id));
        };
        let cur_entry = rows[row_idx][col_idx];
        match dir {
            NavDir::Left => {
                if col_idx > 0 {
                    let target = rows[row_idx][col_idx - 1];
                    self.preferred_x = Some(target.rect.center().x);
                    Some(target.id)
                } else {
                    Some(cur_entry.id)
                }
            }
            NavDir::Right => {
                if col_idx + 1 < rows[row_idx].len() {
                    let target = rows[row_idx][col_idx + 1];
                    self.preferred_x = Some(target.rect.center().x);
                    Some(target.id)
                } else {
                    Some(cur_entry.id)
                }
            }
            NavDir::Up => {
                let want_x = *self.preferred_x.get_or_insert(cur_entry.rect.center().x);
                if row_idx > 0 {
                    Some(closest_in_row(&rows[row_idx - 1], want_x).id)
                } else {
                    Some(cur_entry.id)
                }
            }
            NavDir::Down => {
                let want_x = *self.preferred_x.get_or_insert(cur_entry.rect.center().x);
                if row_idx + 1 < rows.len() {
                    Some(closest_in_row(&rows[row_idx + 1], want_x).id)
                } else {
                    Some(cur_entry.id)
                }
            }
        }
    }

    /// Keeps the focus in a list that scrolls in `view`. When the focused
    /// row scrolled out of `view` or left the list, the nearest row gets the
    /// focus. That row is so far inside `view` that the list does not scroll
    /// back for it. Call this after the rows are drawn.
    pub fn keep_in_view(&self, ctx: &egui::Context, view: egui::Rect) {
        // A menu, a dialog or a view closed, and its opener gets the focus. A
        // list in an open dialog keeps the focus as every other list does.
        if self.return_focus.is_some() && !self.covered {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let was = (self.prev.iter())
            .find(|entry| Some(entry.id) == focused && view.contains(entry.rect.center()));
        let Some(was) = was else { return };
        let drawn = drawn(ctx);
        if (drawn.iter()).any(|entry| entry.id == was.id && view.intersects(entry.rect)) {
            return;
        }
        let inner = view.shrink2(egui::vec2(0.0, theme::SPACE_6)).y_range();
        let away = |entry: &Entry| (entry.rect.center() - was.rect.center()).abs();
        let nearest = (drawn.iter())
            .filter(|entry| entry.layer_id == was.layer_id)
            .filter(|entry| inner.contains(entry.rect.top()) && inner.contains(entry.rect.bottom()))
            .min_by(|a, b| {
                let (a, b) = (away(a), away(b));
                a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
            });
        if let Some(entry) = nearest {
            ctx.memory_mut(|m| m.request_focus(entry.id));
        }
    }

    /// Commits the finished frame's ring and ensures focus is valid when
    /// `pad_mode` is active. Returns `true` if a `TextEdit` newly gained focus.
    pub fn end_frame(&mut self, ctx: &egui::Context, pad_mode: bool) -> bool {
        let current_ring = finish_frame(ctx);
        let mut focused = ctx.memory(|m| m.focused());
        let in_ring = |id: egui::Id| current_ring.iter().any(|e| e.id == id);

        // The control that had the focus when a menu or a dialog opened gets
        // it back after the menu or the dialog closes.
        let covered = active_layer(ctx).is_some();
        if covered && !self.covered {
            self.return_focus = self.last_focused;
        }
        self.covered = covered;

        if pad_mode {
            if self.want_landing || !focused.is_some_and(in_ring) {
                let back = self.return_focus.filter(|id| in_ring(*id));
                let target = back
                    .filter(|_| !self.want_landing)
                    .or_else(|| pick_landing(&current_ring, self.prefer_update));
                // On the frame that closes a dialog no control works yet, so
                // the launcher still needs `return_focus` on the next frame.
                if self.want_landing || (!covered && target.is_some()) {
                    self.return_focus = None;
                }
                self.want_landing = false;
                self.landed = target;
                if let Some(id) = target {
                    ctx.memory_mut(|m| m.request_focus(id));
                    self.preferred_x = None;
                    ctx.request_repaint();
                } else if let Some(id) = focused {
                    // The page still loads, or no item of the open menu
                    // works. The focus waits, so that A does not press Exit
                    // or a control behind the menu.
                    ctx.memory_mut(|m| m.surrender_focus(id));
                }
                focused = target;
            } else if !covered {
                // The focus did not go away with what closed.
                self.return_focus = None;
            }
        } else {
            self.want_landing = false;
        }

        let newly_focused_text = focused.is_some()
            && focused != self.last_focused
            && focused.is_some_and(|id| current_ring.iter().any(|e| e.id == id && e.is_text_edit));
        self.last_focused = focused;
        self.prev = current_ring;
        newly_focused_text
    }
}

/// Picks the best landing control from `entries`.
pub fn pick_landing(entries: &[Entry], prefer_update: bool) -> Option<egui::Id> {
    let find_role = |role: Role| entries.iter().find(|e| e.role == role).map(|e| e.id);
    if let Some(id) = find_role(Role::CancelJob) {
        return Some(id);
    }
    if let Some(id) = find_role(Role::SelectedMenuRow) {
        return Some(id);
    }
    if prefer_update {
        if let Some(id) = find_role(Role::UpdateOffer) {
            return Some(id);
        }
    }
    if let Some(id) = find_role(Role::Landing) {
        return Some(id);
    }
    entries.iter().find(|e| e.role != Role::Exit).map(|e| e.id)
}

/// Groups entries into visual rows ordered top-to-bottom, each row ordered
/// left-to-right. Two entries belong to the same row when their vertical
/// ranges overlap by at least half of the shorter height.
pub fn group_rows(entries: &[Entry]) -> Vec<Vec<&Entry>> {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.order(b));
    let mut rows: Vec<Vec<&Entry>> = Vec::new();
    for entry in sorted {
        let same_row = (rows.last()).is_some_and(|row| row.iter().any(|other| other.beside(entry)));
        if same_row {
            rows.last_mut().unwrap().push(entry);
        } else {
            rows.push(vec![entry]);
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.rect.center().x.total_cmp(&b.rect.center().x));
    }
    rows
}

/// Returns true if `a` and `b` overlap vertically by at least half the
/// shorter widget's height (matching `egui`'s own row-overlap rule).
fn vertical_overlap(a: egui::Rect, b: egui::Rect) -> bool {
    let overlap = a.bottom().min(b.bottom()) - a.top().max(b.top());
    let shorter = a.height().min(b.height()).max(1.0);
    overlap >= 0.5 * shorter
}

fn find_in_rows(rows: &[Vec<&Entry>], id: egui::Id) -> Option<(usize, usize)> {
    for (r, row) in rows.iter().enumerate() {
        for (c, entry) in row.iter().enumerate() {
            if entry.id == id {
                return Some((r, c));
            }
        }
    }
    None
}

fn closest_in_row<'a>(row: &[&'a Entry], target_x: f32) -> &'a Entry {
    row.iter()
        .copied()
        .min_by(|a, b| {
            let span_dist = |r: egui::Rect| {
                if target_x < r.left() {
                    r.left() - target_x
                } else if target_x > r.right() {
                    target_x - r.right()
                } else {
                    0.0
                }
            };
            span_dist(a.rect)
                .total_cmp(&span_dist(b.rect))
                .then_with(|| {
                    (a.rect.center().x - target_x)
                        .abs()
                        .total_cmp(&(b.rect.center().x - target_x).abs())
                })
        })
        .expect("non-empty row")
}

/// Scrolls the enclosing `ScrollArea` vertically by `delta_y` points
/// (positive scrolls down) regardless of pointer position.
pub fn apply_scroll(ui: &egui::Ui, delta_y: f32) {
    if delta_y.abs() < 0.01 {
        return;
    }
    ui.scroll_with_delta_animation(
        egui::vec2(0.0, -delta_y),
        egui::style::ScrollAnimation::none(),
    );
    ui.ctx().request_repaint();
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The part of the window that shows the control `id`, such as the panel
    /// at the right of Mods.
    fn column_of(ctx: &egui::Context, id: egui::Id) -> egui::Rect {
        let of = id.with("column");
        ctx.data(|data| data.get_temp(of))
            .unwrap_or(egui::Rect::EVERYTHING)
    }

    pub fn note_column(ui: &egui::Ui, id: egui::Id) {
        let shown = ui.clip_rect();
        (ui.ctx()).data_mut(|data| data.insert_temp(id.with("column"), shown));
    }

    fn backwards_id() -> egui::Id {
        egui::Id::unique("a row that the Tab key reads backwards")
    }

    /// Remembers a row in which the Tab key goes from the right to the left.
    /// The key goes through the controls in the order in which the launcher
    /// draws them, and `drawn` has them in that order. The panel beside the
    /// mods has rows of its own.
    pub fn note_backwards(ctx: &egui::Context, drawn: &[Entry]) {
        if ctx.will_discard() {
            return;
        }
        for (at, late) in drawn.iter().enumerate() {
            let early = drawn[..at].iter().find(|early| {
                early.layer_id == late.layer_id
                    && early.beside(late)
                    && early.rect.left() >= late.rect.right()
                    && column_of(ctx, early.id).intersects(late.rect)
            });
            if let Some(early) = early {
                let row = format!("from {} back to {}", early.rect, late.rect);
                ctx.data_mut(|data| data.insert_temp(backwards_id(), row));
            }
        }
    }

    /// Fails when the Tab key went from the right to the left in a row of any
    /// frame so far. Each test that draws the launcher checks this.
    #[track_caller]
    pub fn reads_from_the_left(ctx: &egui::Context) {
        let row = ctx.data(|data| data.get_temp::<String>(backwards_id()));
        assert_eq!(row, None, "the Tab key goes to the left");
    }

    fn entry(name: &str, x: f32, y: f32, w: f32, h: f32, role: Role) -> Entry {
        Entry {
            id: egui::Id::unique(name),
            rect: egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h)),
            hidden: None,
            layer_id: egui::LayerId::background(),
            role,
            is_text_edit: false,
            has_menu: false,
        }
    }

    #[test]
    fn down_reaches_right_aligned_buttons_from_left_checkbox() {
        // Mirrors Settings: left checkbox -> left Delete button -> far-right Restore -> left Back up.
        let mut nav = FocusNav {
            prev: vec![
                entry("chk", 32.0, 100.0, 120.0, 24.0, Role::Landing),
                entry("delete", 32.0, 140.0, 140.0, 24.0, Role::Normal),
                entry("restore", 820.0, 200.0, 80.0, 24.0, Role::Normal),
                entry("backup", 32.0, 260.0, 100.0, 24.0, Role::Normal),
                entry("open", 148.0, 260.0, 100.0, 24.0, Role::Normal),
            ],
            ..FocusNav::default()
        };
        let mut cur = Some(egui::Id::unique("chk"));
        cur = nav.step(cur, NavDir::Down);
        assert_eq!(cur, Some(egui::Id::unique("delete")));
        cur = nav.step(cur, NavDir::Down);
        assert_eq!(cur, Some(egui::Id::unique("restore")));
        // Continuing Down remembers preferred_x on the left (~162), picking "backup" over "open"!
        cur = nav.step(cur, NavDir::Down);
        assert_eq!(cur, Some(egui::Id::unique("backup")));
        // Right moves to "open" in the same row.
        cur = nav.step(cur, NavDir::Right);
        assert_eq!(cur, Some(egui::Id::unique("open")));
        // Left moves back to "backup".
        cur = nav.step(cur, NavDir::Left);
        assert_eq!(cur, Some(egui::Id::unique("backup")));
    }

    #[test]
    fn landing_priority_picks_cancel_then_menu_then_update_then_play() {
        let entries = vec![
            entry("play", 700.0, 80.0, 80.0, 32.0, Role::Landing),
            entry("update", 700.0, 160.0, 80.0, 32.0, Role::UpdateOffer),
        ];
        assert_eq!(
            pick_landing(&entries, false),
            Some(egui::Id::unique("play"))
        );
        assert_eq!(
            pick_landing(&entries, true),
            Some(egui::Id::unique("update"))
        );

        let mut with_cancel = entries.clone();
        with_cancel.push(entry("cancel", 700.0, 40.0, 80.0, 24.0, Role::CancelJob));
        assert_eq!(
            pick_landing(&with_cancel, true),
            Some(egui::Id::unique("cancel"))
        );
    }

    #[test]
    fn a_page_never_opens_on_exit_but_the_player_can_go_there() {
        let mut nav = FocusNav {
            prev: vec![entry("exit", 700.0, 400.0, 60.0, 24.0, Role::Exit)],
            ..FocusNav::default()
        };
        assert_eq!(pick_landing(&nav.prev, false), None);
        let exit = Some(egui::Id::unique("exit"));
        assert_eq!(nav.step(None, NavDir::Down), exit);
        nav.prev
            .push(entry("all", 32.0, 60.0, 40.0, 24.0, Role::Normal));
        let all = Some(egui::Id::unique("all"));
        assert_eq!(pick_landing(&nav.prev, false), all);
        assert_eq!(nav.step(None, NavDir::Down), all);
    }

    /// Draws a page with `controls` in Couch Mode, and returns the control
    /// that has the focus then.
    fn draw(ctx: &egui::Context, nav: &mut FocusNav, controls: &[&Entry]) -> Option<egui::Id> {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            begin_frame(ui.ctx());
            for control in controls {
                let response = ui.interact(control.rect, control.id, egui::Sense::click());
                register(ui, &response, control.role, false);
            }
            nav.end_frame(ui.ctx(), true);
        });
        output.textures_delta.clear();
        ctx.memory(|m| m.focused())
    }

    #[test]
    fn a_page_that_loads_after_exit_had_the_focus_opens_on_its_own_control() {
        let exit = entry("exit", 700.0, 400.0, 60.0, 24.0, Role::Exit);
        let one = entry("one", 32.0, 60.0, 40.0, 24.0, Role::Landing);
        let (ctx, mut nav) = (egui::Context::default(), FocusNav::default());
        // The player can press Down while the page loads.
        for pressed in [false, true] {
            draw(&ctx, &mut nav, &[&one, &exit]);
            ctx.memory_mut(|m| m.request_focus(exit.id));
            assert_eq!(draw(&ctx, &mut nav, &[&one, &exit]), Some(exit.id));
            // Another tab opens, and only the footer is there yet.
            nav.want_landing = true;
            for _ in 0..3 {
                assert_eq!(draw(&ctx, &mut nav, &[&exit]), None);
            }
            let mut expected = one.id;
            if pressed {
                expected = nav.step(None, NavDir::Down).unwrap();
                assert_eq!(expected, exit.id);
                ctx.memory_mut(|m| m.request_focus(expected));
            }
            assert_eq!(draw(&ctx, &mut nav, &[&one, &exit]), Some(expected));
        }
    }

    #[test]
    fn a_list_that_scrolls_comes_before_the_controls_below_it() {
        for scrolled in [0.0, 200.0, 400.0] {
            let (ctx, mut nav) = (egui::Context::default(), FocusNav::default());
            let mut drawn = Vec::new();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                begin_frame(ui.ctx());
                drawn.clear();
                let mut button = |ui: &mut egui::Ui, words: String| {
                    let response = ui.button(words);
                    register(ui, &response, Role::Normal, false);
                    drawn.push(response.id);
                };
                button(ui, "header".into());
                egui::ScrollArea::vertical()
                    .max_height(60.0)
                    .vertical_scroll_offset(scrolled)
                    .show(ui, |ui| {
                        for row in 0..20 {
                            button(ui, format!("row {row}"));
                        }
                    });
                button(ui, "notice".into());
                button(ui, "exit".into());
                nav.end_frame(ui.ctx(), false);
            });
            output.textures_delta.clear();
            let ring: Vec<egui::Id> = nav.prev.iter().map(|entry| entry.id).collect();
            assert_eq!(ring, drawn, "{scrolled}");
        }
    }

    #[test]
    fn a_control_out_of_its_list_comes_before_the_controls_below_the_list() {
        let hidden = |name: &str, x: f32, y: f32, edge: f32| Entry {
            hidden: Some(edge),
            ..entry(name, x, y, 100.0, 24.0, Role::Normal)
        };
        let shown = |name: &str, y: f32| entry(name, 32.0, y, 100.0, 24.0, Role::Normal);
        let entries = [
            shown("exit", 560.0),
            // Without the list these would be beside the notice.
            hidden("row 9", 32.0, 520.0, 500.0),
            hidden("beside row 9", 200.0, 520.0, 500.0),
            hidden("row 8", 32.0, 490.0, 500.0),
            shown("notice", 520.0),
            shown("row 7", 460.0),
            hidden("row 1", 32.0, -300.0, 60.0),
            hidden("row 2", 32.0, 20.0, 60.0),
            shown("header", 20.0),
        ];
        let expected: [&[&str]; 8] = [
            &["header"],
            &["row 1"],
            &["row 2"],
            &["row 7"],
            &["row 8"],
            &["row 9", "beside row 9"],
            &["notice"],
            &["exit"],
        ];
        let expected = expected.map(|row| {
            let ids = row.iter().map(|name| egui::Id::unique(*name));
            ids.collect::<Vec<_>>()
        });
        let rows: Vec<Vec<egui::Id>> = (group_rows(&entries).into_iter())
            .map(|row| row.into_iter().map(|entry| entry.id).collect())
            .collect();
        assert_eq!(rows, expected);
    }
}
