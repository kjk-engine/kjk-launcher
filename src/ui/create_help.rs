//! The end of the Create page: the links to the guides, and how to connect an
//! AI tool.

use super::*;
use crate::guides;

impl Ready {
    pub(super) fn create_help(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.add_space(theme::SPACE_4);
        // A browser cannot open in Steam Deck Game Mode.
        if !self.gamescope {
            widgets::hairline(ui);
            ui.add_space(theme::SPACE_3);
            self.guide_links(ui);
            ui.add_space(theme::SPACE_3);
        }
        self.ai_tools(ui, ctx);
    }

    /// The links to the guides for the selected version of kjk.
    fn guide_links(&self, ui: &mut egui::Ui) {
        let tag = self.current().map(|version| version.tag.clone());
        let tag = tag.unwrap_or_default();
        widgets::line(ui, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_4;
            widgets::section_label(ui, "Guides");
            for (words, page) in guides::GUIDES {
                widgets::link(ui, words, &guides::address(page, &tag));
            }
        });
    }

    /// The bar with the command that connects Claude Code. The AI page of
    /// Settings has the setup of the other AI tools.
    fn ai_tools(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let command = match &self.shim {
            Some(Ok(shim)) => Some(crate::shim::claude_code(shim)),
            _ => None,
        };
        let (mut copy, mut others) = (false, false);
        // The Tab key goes from one control to the next one in the order in
        // which the launcher draws them, so it draws them from the left.
        let (copies, opens) = ("Copy", "Other tools");
        widgets::bar(ui, |ui| {
            let gap = theme::SPACE_3;
            ui.spacing_mut().item_spacing.x = gap;
            ui.label(widgets::text("AI tools", Text::Label, theme::INK_BRIGHT));
            let room = ui.available_width() - gap - widgets::ghost_width(ui, opens);
            if let Some(command) = &command {
                let room = room - gap - widgets::compact_width(ui, copies);
                widgets::command_line(ui, command, room);
                let button = widgets::compact_button(ui, copies);
                widgets::describe(ui, &button, "The command for Claude Code");
                copy = button.clicked();
            } else {
                let words = widgets::width(ui, ai::NO_COMMAND, Text::Label);
                ui.add_space((room - words).max(0.0));
                widgets::section_label(ui, ai::NO_COMMAND);
            }
            others = widgets::ghost_button(ui, opens, None).clicked();
        });
        if let Some(command) = command.filter(|_| copy) {
            self.copy(ctx, command);
        }
        if others {
            self.open_page(settings::Page::Ai);
        }
    }
}
