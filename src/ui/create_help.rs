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
        widgets::bar(ui, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_3;
            ui.label(widgets::text("AI tools", Text::Label, theme::INK_BRIGHT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                others = widgets::ghost_button(ui, "Other tools", None).clicked();
                match &command {
                    Some(command) => {
                        let button = widgets::compact_button(ui, "Copy");
                        widgets::describe(ui, &button, "The command for Claude Code");
                        copy = button.clicked();
                        widgets::command_line(ui, command);
                    }
                    None => widgets::section_label(ui, ai::NO_COMMAND),
                }
            });
        });
        if let Some(command) = command.filter(|_| copy) {
            self.copy(ctx, command);
        }
        if others {
            self.open_page(settings::Page::Ai);
        }
    }
}
