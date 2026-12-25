//! The AI page of Settings: what AIs may do with the mods, and how to
//! connect an AI tool to kjk through the kjk command.

use super::*;
use crate::service::view::Mode;

/// What Off and Pause AI do. kjk refuses everything else then.
const ONLY_READS: &str = "With Off, and while AI is paused, an AI can only read and check your mods. It cannot change, make, build, try or pack a mod, or make pictures of one.";

/// The switch is in the window of kjk Studio, so the launcher only names it.
const IN_STUDIO: &str = "An AI with access can also work in kjk Studio, but only while the switch \"AI access\" in kjk Studio is on.";

impl Ready {
    pub(super) fn ai_page(&mut self, ui: &mut egui::Ui) {
        self.ai_access(ui);
        ui.add_space(theme::SPACE_6);
        self.ai_setup(ui);
        ui.add_space(theme::SPACE_6);
        widgets::section_label(ui, "Limits");
        widgets::muted(
            ui,
            "Only you can delete mod files from the library, change game folders, change the AI access mode, turn Pause AI off, and approve or reject an AI's waiting changes.",
        );
        widgets::muted(
            ui,
            "These limits prevent accidents. They are not a sandbox. An AI that can run any command on your computer can still change your files directly.",
        );
    }

    /// Allow, Ask first or Off, the sentence of the chosen mode, and Pause
    /// AI. The service changes them as the player.
    fn ai_access(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "AI access");
        let ready = self.service.is_ready();
        let access = self.service.view().access.filter(|_| ready);
        let options: Vec<(Mode, &str)> = Mode::ALL.iter().map(|m| (*m, m.label())).collect();
        let mut paused = access.is_some_and(|a| a.paused);
        let (mode, pause) = ui
            .add_enabled_ui(access.is_some(), |ui| {
                let mode = widgets::segmented(ui, access.map(|a| a.mode), &options);
                if let Some(access) = access {
                    ui.label(widgets::text(
                        access.sentence(),
                        Text::Label,
                        theme::INK_FAINT,
                    ));
                }
                ui.add_space(theme::SPACE_2);
                let pause = widgets::switch(ui, &mut paused, "Pause AI").changed();
                (mode, pause)
            })
            .inner;
        widgets::muted(ui, ONLY_READS);
        widgets::muted(ui, IN_STUDIO);
        if access.is_none() {
            widgets::muted(
                ui,
                "These settings need kjk's mod manager. Open Mods to see why it is not available.",
            );
        }
        if let Some(mode) = mode {
            self.service.set_mode(mode);
        }
        if pause {
            self.service.set_paused(paused);
        }
    }

    /// The setup of each kind of AI tool, each with the kjk command's path.
    fn ai_setup(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Connect an AI");
        let shim = match &self.shim {
            Some(Ok(shim)) => shim.clone(),
            Some(Err(why)) => {
                widgets::muted(ui, NO_COMMAND);
                widgets::wrapped_mono(ui, why, theme::ERROR);
                return;
            }
            None => {
                widgets::muted(ui, "Select a version of kjk to connect an AI.");
                return;
            }
        };
        widgets::muted(
            ui,
            "Every setup runs kjk through this command. The launcher points it at the version of kjk you select for Play.",
        );
        let dir = self.current().map(|current| current.dir.clone());
        let skill = dir.and_then(|dir| {
            let look = |dir: &PathBuf| crate::shim::skill(dir);
            let known = &mut self.looked.skill;
            known.on_visit(ui.ctx(), dir, self.visit, look).cloned()
        });
        let mut copied = None;
        copy_row(ui, &shim.display().to_string(), &mut copied);
        ui.add_space(theme::SPACE_4);

        tool(ui, "Claude Code", "Run this line in a terminal.");
        copy_row(ui, &crate::shim::claude_code(&shim), &mut copied);
        ui.add_space(theme::SPACE_4);

        tool(
            ui,
            "Claude Desktop and other MCP apps",
            "Add this entry to the app's configuration file for MCP servers.",
        );
        copy_row(ui, &crate::shim::mcp_json(&shim), &mut copied);
        ui.add_space(theme::SPACE_4);

        tool(
            ui,
            "Terminal coding tools such as Codex or Cursor",
            "Tell the tool to run the kjk command above, and to read these instructions first.",
        );
        match &skill {
            Some(Some(skill)) => copy_row(ui, &skill.display().to_string(), &mut copied),
            Some(None) => widgets::muted(ui, "This version of kjk has no instructions for AIs."),
            // The launcher still looks for them.
            None => {}
        }
        let skill = skill.flatten();
        ui.add_space(theme::SPACE_4);

        tool(
            ui,
            "Chat AIs without tools",
            "Paste the instructions into the chat, so the AI can tell you which commands to run.",
        );
        let copy = ui
            .add_enabled_ui(skill.is_some(), |ui| {
                widgets::compact_button(ui, "Copy instructions")
            })
            .inner
            .clicked();
        if let Some(skill) = skill.filter(|_| copy) {
            match std::fs::read_to_string(&skill) {
                Ok(instructions) => copied = Some(instructions),
                Err(_) => {
                    let words = format!("The launcher could not read {}.", skill.display());
                    self.notice = Some(Notice::Error(words));
                }
            }
        }
        ui.add_space(theme::SPACE_4);
        widgets::muted(
            ui,
            "An AI tool that is already running keeps the version of kjk it started with. Restart the tool after you select another version.",
        );
        if let Some(text) = copied {
            self.copy(ui.ctx(), text);
        }
    }

    /// Puts `text` on the clipboard.
    pub(super) fn copy(&mut self, ctx: &egui::Context, text: String) {
        ctx.copy_text(text);
        self.notice = Some(Notice::Info("Copied.".into()));
    }
}

/// The words for the player when no AI tool can start kjk.
pub(super) const NO_COMMAND: &str = "The launcher could not write the kjk command for AI tools.";

/// The name of a kind of AI tool, and what to do with the line below it.
fn tool(ui: &mut egui::Ui, name: &str, what: &str) {
    ui.label(widgets::text(name, Text::Heading, theme::INK));
    widgets::muted(ui, what);
}

/// A command, a path or a configuration entry in mono, with Copy at the
/// right. A press puts the text in `copied`.
fn copy_row(ui: &mut egui::Ui, text: &str, copied: &mut Option<String>) {
    widgets::row(
        ui,
        |ui| {
            for line in text.lines() {
                widgets::wrapped_mono(ui, line, theme::INK);
            }
        },
        |ui| {
            if widgets::compact_button(ui, "Copy").clicked() {
                *copied = Some(text.to_string());
            }
        },
    );
}
