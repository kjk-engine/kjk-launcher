//! The Create tab: the mods that the player and their AIs made, with a card
//! for each one.

use super::*;

/// The feature of a mod service that lists the player's own mods.
const MY_MODS: &str = "my_mods";

impl Ready {
    /// The Create tab, which scrolls as a whole. Until the mod service
    /// answers, it shows the same state of the service as Mods.
    pub(super) fn create_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let delta = if self.keys_taken() {
            0.0
        } else {
            self.pending_scroll_delta
        };
        play::scrolling(ui, "create_page_scroll", delta, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(
                    theme::SPACE_8 as i8,
                    theme::SPACE_4 as i8,
                ))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.no_service() {
                        Some(why) => self.service_panel(ui, ctx, why),
                        None if self.service.has(MY_MODS) => self.create_page(ui),
                        None => self.create_needs_newer_kjk(ui, ctx),
                    }
                });
        });
    }

    /// The selected kjk has a mod service, which cannot list the player's
    /// own mods yet.
    fn create_needs_newer_kjk(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let line = format!(
            "Create needs kjk {} or newer. You selected {}.",
            mod_link::SERVICE_SINCE,
            self.selected_title()
        );
        self.other_kjk(ui, ctx, "Create needs a newer kjk", vec![line], true);
    }

    /// The page while the service answers. A row for another tool goes above
    /// the mods.
    fn create_page(&mut self, ui: &mut egui::Ui) {
        self.my_mods_section(ui);
    }

    /// The player's own mods, under one header row.
    fn my_mods_section(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "My mods");
    }
}
