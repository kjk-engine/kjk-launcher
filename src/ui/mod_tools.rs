//! `Try` and `Pack` of Create. kjk does both in a process of its own, and the
//! launcher stays open. `crate::mod_answers` writes what the launcher says
//! afterwards.

use super::*;
use crate::command::{End, Running};
use crate::helper::Signal;
use crate::mod_answers::{self, Said};
use crate::my_mods::MyMod;
use std::path::Path;

/// How long kjk may pack one mod.
const PACK_LIMIT: Duration = Duration::from_secs(15 * 60);

/// What kjk does with one mod now.
pub(super) struct Work {
    folder: PathBuf,
    name: String,
    command: Running,
}

/// Writes what the launcher says after a command for the mod with this name
/// and this folder.
type After = fn(&End, &str, &Path) -> Option<Said>;

/// The commands that run. Each kind runs once at a time.
#[derive(Default)]
pub(super) struct Tools {
    /// The mod that the player tries in the game.
    trial: Option<Work>,
    pack: Option<Work>,
}

impl Tools {
    pub(super) fn trying(&self) -> bool {
        self.trial.is_some()
    }

    pub(super) fn packing(&self) -> bool {
        self.pack.is_some()
    }

    /// The word on the card of the mod in `folder` while kjk works on it.
    pub(super) fn word(&self, folder: &Path) -> Option<&'static str> {
        let on = |work: &Option<Work>| work.as_ref().is_some_and(|work| work.folder == folder);
        if on(&self.trial) {
            Some("Playing")
        } else if on(&self.pack) {
            Some("Packing")
        } else {
            None
        }
    }

    /// Stops the pack. A trial is a game that the player plays, so it goes
    /// on.
    pub(super) fn stop_pack(&self) {
        if let Some(work) = &self.pack {
            work.command.stop();
        }
    }

    /// The signal that the kjk which packs a mod now is gone.
    pub(super) fn pack_gone(&self) -> Option<Signal> {
        self.pack.as_ref().map(|work| work.command.gone())
    }

    /// The number of the command that runs the trial, once it started.
    pub(super) fn trial_number(&self) -> Option<u32> {
        self.trial.as_ref()?.command.number()
    }

    /// Stops the command of the trial, because it runs on without a game.
    pub(super) fn give_up_trial(&self) {
        if let Some(work) = &self.trial {
            work.command.give_up();
        }
    }
}

impl Work {
    fn new(one: &MyMod, command: Running) -> Work {
        Work {
            folder: one.folder.clone(),
            name: one.name().to_string(),
            command,
        }
    }
}

/// What the launcher says about the command in `work`, once it ended.
fn ended(work: &mut Option<Work>, after: After) -> Option<Option<Said>> {
    let end = work.as_ref()?.command.end()?;
    let work = work.take()?;
    Some(after(&end, &work.name, &work.folder))
}

impl Ready {
    /// Runs on every frame. Notices that a trial or a pack ended.
    pub(super) fn keep_tools(&mut self, ctx: &egui::Context) {
        let trial = ended(&mut self.create.tools.trial, mod_answers::after_trial);
        let pack = ended(&mut self.create.tools.pack, mod_answers::after_pack);
        if trial.is_some() {
            self.game_ended(ctx);
        }
        for said in [trial, pack].into_iter().flatten() {
            // Both can change what the cards show.
            self.create.due = true;
            if let Some(said) = said {
                self.notice = Some(Notice::Tool(said));
            }
        }
    }

    /// Starts the game with the mod. The launcher stays open.
    pub(super) fn try_mod(&mut self, ctx: &egui::Context, one: &MyMod) {
        let Some(version) = self.current().filter(|_| self.cannot_try(one).is_none()) else {
            return;
        };
        let env = launch::play_env(&self.config);
        let command = launch::mod_command(version, "try", &one.folder, &["--window"], &env);
        let way = self.make_way_for_a_game();
        self.clear_error();
        self.watch.again();
        let (paths, wake) = (self.paths.clone(), ctx.clone());
        let before = move || {
            way();
            launch::no_game_open(&paths)
        };
        let command = Running::start_game(command, before, move || wake.request_repaint());
        self.create.tools.trial = Some(Work::new(one, command));
    }

    pub(super) fn pack_mod(&mut self, ctx: &egui::Context, one: &MyMod) {
        let Some(version) = self.current().filter(|_| self.cannot_pack(one).is_none()) else {
            return;
        };
        let env = config::kjk_env();
        let command = launch::mod_command(version, "pack", &one.folder, &[], &env);
        self.clear_error();
        let wake = ctx.clone();
        let command = Running::start(command, Some(PACK_LIMIT), move || wake.request_repaint());
        self.create.tools.pack = Some(Work::new(one, command));
    }

    /// Why `Try` does not work for the mod now.
    pub(super) fn cannot_try(&self, one: &MyMod) -> Option<String> {
        if one.error().is_some() {
            return Some(UNREADABLE.into());
        }
        let game = one.game.as_deref().and_then(Game::from_key);
        let Some(game) = game.filter(|game| *game != Game::Ja) else {
            return Some("You can try only mods for KOTOR and KOTOR II here.".into());
        };
        if self.game_running() {
            Some("kjk is already running.".into())
        } else if self.job.is_some() {
            Some(WAIT.into())
        } else if self.game_there(game) == Some(false) {
            Some(format!("Choose the {} folder on Play first.", game.name()))
        } else {
            None
        }
    }

    /// Why `Pack` does not work for the mod now.
    pub(super) fn cannot_pack(&self, one: &MyMod) -> Option<String> {
        if one.error().is_some() {
            Some(UNREADABLE.into())
        } else if self.create.tools.packing() {
            Some("kjk is packing a mod.".into())
        } else {
            None
        }
    }
}

/// Why nothing starts while the launcher changes files.
pub(super) const WAIT: &str = "Wait until the launcher finished its work.";

/// Why the buttons of a folder that kjk cannot read do not work.
const UNREADABLE: &str = "kjk cannot read this mod.";
