//! The window that `Playtest` on Create opens. The player chooses where the
//! game starts and which mods are on. `ui::mod_tools` then starts the game.

use super::inspector::{radio, section_label};
use super::*;
use crate::my_mods::{MyMod, Playtest, Start};
use crate::service::names::quoted;

/// The open window: the folder of the mod, and what the player chose so far.
pub(super) struct Ask {
    folder: PathBuf,
    chosen: Playtest,
}

impl Ready {
    /// Opens the window for the mod, with the choices of its last playtest.
    /// An older kjk has no such choices, so the game starts at once.
    pub(super) fn ask_playtest(&mut self, ctx: &egui::Context, one: &MyMod) {
        let last = self.config.playtests.get(&one.id).copied();
        match one.playtest(last) {
            Some(chosen) => {
                self.create.playtest = Some(Ask {
                    folder: one.folder.clone(),
                    chosen,
                });
            }
            None => self.try_mod(ctx, one, None),
        }
    }

    /// The window, while it is open. It closes when the mod goes away.
    pub(super) fn playtest_dialog(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.create.playtest.take() else {
            return;
        };
        let mods = self.create.mods.clone().unwrap_or_default();
        let Some(one) = mods.iter().find(|one| one.folder == ask.folder) else {
            return;
        };
        let Playtest {
            mut start,
            mut alone,
        } = ask.chosen;
        let view = self.service.view();
        let active = one.game.as_deref().and_then(|game| view.active(game));
        let with = format!(
            "The mods that are on in {}, and this mod",
            active.map_or("your active profile".into(), |slug| {
                quoted(view.profile_name(slug).unwrap_or(slug))
            })
        );
        let cannot = self.cannot_try(one);
        let (mut play, mut cancel) = (false, false);
        let title = format!("Playtest {}", quoted(one.name()));
        let width = theme::DIALOG_WIDTH;
        let escape = dialogs::dialog_sized(ctx, "playtest", &title, width, |ui, first| {
            section_label(ui, "Start from");
            for (at, about) in STARTS {
                if one.can_start(at)
                    && radio(ui, at, at.name(), Some(about), start == at, false).clicked()
                {
                    start = at;
                }
            }
            section_label(ui, "Mods");
            for (only, name) in [
                (false, with.as_str()),
                (true, "Only this mod and the mods that it needs"),
            ] {
                if radio(ui, ("alone", only), name, None, alone == only, false).clicked() {
                    alone = only;
                }
            }
            ui.add_space(theme::SPACE_2);
            widgets::wrapped(ui, SAVES, Text::Label, theme::INK_MUTED);
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                let button = ui.add_enabled_ui(cannot.is_none(), |ui| {
                    dialogs::main_button(ui, "Start the game", first)
                });
                play = button.inner.clicked();
                if let Some(why) = &cannot {
                    button.inner.tip_disabled(why.as_str());
                }
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        let chosen = Playtest { start, alone };
        if play {
            self.config.playtests.insert(one.id.clone(), chosen);
            self.save();
            self.try_mod(ctx, one, Some(chosen));
        } else if !cancel && !escape {
            self.create.playtest = Some(Ask {
                folder: ask.folder,
                chosen,
            });
            return;
        }
        // The buttons of the row can stop working, so the row has the focus.
        ctx.memory_mut(|m| m.request_focus(create::mod_id(one)));
    }
}

/// The places where a playtest starts, each with a line about it.
const STARTS: [(Start, &str); 2] = [
    (
        Start::NewGame,
        "The main menu opens. Choose New Game there. You can also load a save that you made in an earlier playtest.",
    ),
    (
        Start::TestArea,
        "A small area with an enemy. When the mod has an item or a Force power, your character has it.",
    ),
];

const SAVES: &str =
    "Playtests have saves of their own. The saves of your real games stay as they are.";
