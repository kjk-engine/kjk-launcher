//! A right-click menu: where it opens, how it closes, and which control
//! gets the focus back. The rows of Mods and of Create have one.

use super::*;

/// The width of a right-click menu.
pub(super) const WIDTH: f32 = 220.0;

/// Where an open right-click menu is.
pub(super) struct MenuPlace {
    at: egui::Pos2,
    /// The control that opened the menu, when the player used the keyboard
    /// or a controller. The focus stays in the menu then, and this control
    /// gets it back when the menu closes.
    opener: Option<egui::Id>,
    /// The button above the menu, which also closes it.
    button: Option<egui::Rect>,
}

impl MenuPlace {
    /// The place of the pointer, or the lower left corner of the control
    /// `from` when the player used the keyboard or a controller.
    pub(super) fn of(from: &egui::Response) -> MenuPlace {
        let pointer = from.interact_pointer_pos();
        MenuPlace {
            at: pointer.unwrap_or(from.rect.left_bottom()),
            opener: pointer.is_none().then_some(from.id),
            button: None,
        }
    }

    /// The place under the button `from`. The menu ends where the button ends.
    pub(super) fn under(from: &egui::Response) -> MenuPlace {
        MenuPlace {
            at: from.rect.right_bottom() + egui::vec2(0.0, theme::SPACE_1),
            button: Some(from.rect),
            ..MenuPlace::of(from)
        }
    }

    /// Whether `other` is under the same button.
    pub(super) fn same_button(&self, other: &MenuPlace) -> bool {
        self.button.is_some() && self.button == other.button
    }

    /// The place `at`, for a menu that no control opened.
    pub(super) fn at(at: egui::Pos2) -> MenuPlace {
        MenuPlace {
            at,
            opener: None,
            button: None,
        }
    }

    /// Whether the player opened the menu with the keyboard or a controller.
    pub(super) fn by_key(&self) -> bool {
        self.opener.is_some()
    }

    /// Draws the menu with the items of `add`, which returns what the player
    /// picked. Returns that, and whether the menu stays open. A click outside
    /// the menu and its button closes it, and so does Escape.
    pub(super) fn show<T>(
        &self,
        ctx: &egui::Context,
        name: &str,
        add: impl FnOnce(&mut egui::Ui) -> Option<T>,
    ) -> (Option<T>, bool) {
        let mut picked = None;
        let corner = match self.button {
            Some(_) => egui::Align2::RIGHT_TOP,
            None => egui::Align2::LEFT_TOP,
        };
        let area = egui::Area::new(egui::Id::unique(name))
            .order(egui::Order::Foreground)
            .pivot(corner)
            .fixed_pos(self.at)
            .constrain_to(ctx.content_rect().shrink(theme::SPACE_2))
            .show(ctx, |ui| {
                widgets::raised_frame().show(ui, |ui| {
                    ui.set_width(WIDTH);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    picked = add(ui);
                });
            });
        let layer = area.response.layer_id;
        if self.by_key() {
            nav::keep_in_layer(ctx, layer);
        }
        let ours = |at: egui::Pos2| {
            let on_button = self.button.is_some_and(|button| button.contains(at));
            on_button || area.response.rect.contains(at)
        };
        let outside = ctx.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !ours(at))
        });
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let open = !(picked.is_some() || outside || escape);
        if open {
            nav::set_active_layer(ctx, layer);
        } else if let Some(opener) = self.opener {
            ctx.memory_mut(|m| m.request_focus(opener));
        }
        (picked, open)
    }
}

/// Where the menu of the control `from` opens, when the player right-clicked
/// the control, or pressed X on a controller while it had the focus. `asked`
/// is the control of that press. Call this after the control is in the focus
/// ring.
pub(super) fn opens(
    ui: &egui::Ui,
    from: &egui::Response,
    asked: Option<egui::Id>,
) -> Option<MenuPlace> {
    nav::offer_menu(ui, from);
    (from.secondary_clicked() || asked == Some(from.id)).then(|| MenuPlace::of(from))
}
