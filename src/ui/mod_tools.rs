//! `Playtest` on Create. kjk starts the game in a process of its own, and the
//! launcher stays open. `crate::mod_answers` writes what the launcher says
//! afterwards.

use super::*;
use crate::command::Running;
use crate::mod_answers;
use crate::my_mods::{MyMod, Playtest};

/// The mod that the player tries in the game.
pub(super) struct Trial {
    /// The folder of the mod.
    pub(super) folder: PathBuf,
    name: String,
    pub(super) command: Running,
}

impl Ready {
    /// Runs on every frame. Notices that a trial ended.
    pub(super) fn take_trial_end(&mut self, ctx: &egui::Context) {
        let trial = &mut self.create.trial;
        let Some(end) = trial.as_ref().and_then(|trial| trial.command.end()) else {
            return;
        };
        let said =
            (trial.take()).and_then(|of| mod_answers::after_trial(&end, &of.name, &of.folder));
        self.game_ended(ctx);
        if let Some(said) = said {
            self.notice = Some(Notice::Failed(said));
        }
    }

    /// Starts the game with the mod, as the player chose in the window of
    /// `ui::playtest`. An older kjk has no such choices. The launcher stays
    /// open.
    pub(super) fn try_mod(&mut self, ctx: &egui::Context, one: &MyMod, how: Option<Playtest>) {
        let Some(version) = self.current().filter(|_| self.cannot_try(one).is_none()) else {
            return;
        };
        let env = launch::play_env(&self.config);
        let command = launch::try_command(version, &one.folder, how, &env);
        let way = self.make_way_for_a_game();
        self.clear_error();
        self.watch.again();
        let (paths, wake) = (self.paths.clone(), ctx.clone());
        let before = move || {
            way();
            launch::no_game_open(&paths)
        };
        let command = Running::start_game(command, before, move || wake.request_repaint());
        self.create.trial = Some(Trial {
            folder: one.folder.clone(),
            name: one.name().to_string(),
            command,
        });
    }

    /// Why `Playtest` does not work for the mod now.
    pub(super) fn cannot_try(&self, one: &MyMod) -> Option<String> {
        if one.error().is_some() {
            return Some(UNREADABLE.into());
        }
        let game = one.game.as_deref().and_then(Game::from_key);
        let Some(game) = game.filter(|game| *game != Game::Ja) else {
            return Some("You can playtest only mods for KOTOR and KOTOR II here.".into());
        };
        if self.game_running() {
            Some("kjk is already running.".into())
        } else if self.job.is_some() {
            Some(WAIT.into())
        } else if self.game_there(game) == Some(false) {
            Some(format!(
                "Choose the {} folder in Settings → Games first.",
                game.name()
            ))
        } else {
            None
        }
    }
}

/// Why nothing starts while the launcher changes files.
pub(super) const WAIT: &str = "Wait until the launcher finishes its current task.";

/// Why the buttons of a folder that kjk cannot read do not work.
const UNREADABLE: &str = "kjk cannot read this mod.";
