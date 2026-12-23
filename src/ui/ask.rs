//! The questions before a change that the player may not mean: a change to
//! a locked profile, and an undo that takes back more than the player sees.

use super::activity_panel::log_line;
use super::mods_list::Local;
use super::*;
use crate::activity::{self, RestorePlan};
use crate::service::view::{and_list, count};
use crate::service::{Edit, Query, CONFLICT};
use serde_json::{json, Value};

/// How many changes the undo question lists before "And N more."
const LISTED: usize = 8;

/// Why a mod is not added when the active profile is another one than the
/// one that the launcher asked about.
pub(super) const SWITCHED: &str =
    "Another profile became active in the meantime, so kjk did not add the mod. Try again to add it to that profile.";

/// Why a mod is not added while kjk adds another one.
pub(super) const ADDING: &str = "kjk is adding another mod. Try again when it is done.";

/// A change that goes once the player said yes to every question about it.
pub(super) enum Held {
    /// An edit, and the same change in the list that the window shows.
    Edit(Edit, Local),
    /// The commands that delete a profile, and the notice that offers Undo
    /// afterwards.
    DeleteProfile(Vec<Value>, String),
    /// The next mods of the add sheet, for this profile of their game.
    Add(Option<String>),
    /// A mod for an active profile that Mods does not show.
    AddElsewhere {
        to: Elsewhere,
        profile: Option<String>,
        command: Value,
    },
    /// The patch of the open sheet.
    Patch,
    /// An undo, a redo or a restore.
    Revert(Revert),
}

/// The game whose active profile gets a mod from Library or from Create.
pub(super) struct Elsewhere {
    pub(super) game: String,
    /// The mod's name, when the notice about it offers Undo.
    pub(super) undo: Option<String>,
}

/// An undo, a redo or a restore. It goes only while the mods are still as
/// they were when the player pressed the button, because it would otherwise
/// take back another change.
pub(super) struct Revert {
    pub(super) command: Value,
    /// The newest revision when the player pressed the button.
    pub(super) rev: u64,
    /// The profiles whose changes from while the launcher was closed count
    /// as seen once this goes.
    pub(super) seen: Vec<String>,
}

/// The question before a change to locked profiles.
pub(super) struct LockedAsk {
    profiles: Vec<String>,
    held: Held,
}

/// The question before an undo that takes back changes which the player
/// does not see, or which someone else made.
pub(super) struct UndoAsk {
    title: String,
    intro: String,
    /// The changes that the player may not expect, newest first.
    lines: Vec<HistoryLine>,
    /// The words of the button that says yes.
    button: String,
    profiles: Vec<String>,
    revert: Revert,
}

impl Ready {
    /// Makes a change to `profiles`. When one of them is locked, the
    /// launcher asks first. Every change of a profile's mods goes through
    /// here: the list, the add sheet, Library, undo, redo and restore.
    pub(super) fn change(&mut self, profiles: &[String], held: Held) {
        let locked = (self.service.view()).locked_of(profiles, &self.mods.unlocked);
        if locked.is_empty() {
            self.go(held);
        } else {
            self.mods.locked = Some(LockedAsk {
                profiles: locked,
                held,
            });
        }
    }

    fn go(&mut self, held: Held) {
        match held {
            Held::Edit(edit, local) => {
                self.service.edit(edit, local);
                // The player's own edit never flashes.
                self.mods.seen = self.service.view().listing.clone();
            }
            Held::DeleteProfile(commands, done) => {
                self.mods.deleted = Some((done, self.service.view().rev));
                self.service.edit(Edit::Commands(commands), |_| {});
            }
            Held::Add(profile) => self.add_next(profile.as_deref()),
            Held::AddElsewhere {
                to,
                profile,
                command,
            } => {
                // The answer of the first add would name the wrong mod.
                if self.adding() {
                    self.notice = Some(Notice::Warn(ADDING.into()));
                    return;
                }
                if self.service.view().active(&to.game) != profile.as_deref() {
                    self.notice = Some(Notice::Warn(SWITCHED.into()));
                    return;
                }
                let target = add_sheet::profile_target(profile.as_deref(), &to.game);
                self.service.apply_query(Query::Add, target, vec![command]);
                self.mods.added_elsewhere = Some(to);
            }
            Held::Patch => self.make_patch(),
            Held::Revert(revert) => {
                if !self.service.can_undo() || self.service.view().rev != revert.rev {
                    self.notice = Some(Notice::Warn(CONFLICT.into()));
                    return;
                }
                self.mark_seen(&revert.seen);
                (self.service).edit(Edit::Commands(vec![revert.command]), |_| {});
            }
        }
    }

    /// The question before a change to a locked profile. It names the
    /// profile. Once the player agrees, the launcher does not ask again for
    /// that profile until the launcher restarts.
    pub(super) fn locked_dialog(&mut self, ctx: &egui::Context) {
        let Some(ask) = &self.mods.locked else {
            return;
        };
        let view = self.service.view();
        let names: Vec<String> = (ask.profiles.iter())
            .map(|slug| view.profile_in_words(slug))
            .collect();
        let (title, words) = locked_words(&names);
        let (mut change, mut cancel) = (false, false);
        let escape = dialogs::dialog(ctx, title, |ui, first| {
            widgets::wrapped(ui, words, Text::Body, theme::INK_MUTED);
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                change = dialogs::main_button(ui, "Change it", first).clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.mods.locked = None;
        } else if change {
            if let Some(ask) = self.mods.locked.take() {
                self.mods.unlocked.extend(ask.profiles);
                self.go(ask.held);
            }
        }
    }

    /// Whether an add waits for the answer of the service. The service leaves
    /// out a second add then.
    pub(super) fn adding(&self) -> bool {
        self.service.asking(Query::Add)
    }

    /// Does what the button Undo of a notice and the undo and redo keys asked
    /// for, one after the other, once the service answered the change before.
    pub(super) fn run_steps(&mut self) {
        if !self.service.is_ready() {
            self.mods.steps.clear();
            self.mods.undo_made = None;
        }
        if !self.service.can_undo() || self.mods.dialog_open() {
            return;
        }
        if let Some(made) = self.mods.undo_made.take() {
            self.undo_made(made);
            return;
        }
        match self.mods.steps.pop_front() {
            Some(true) => self.undo_newest(),
            Some(false) => self.redo_newest(),
            None => {}
        }
    }

    /// Takes back the change of a notice with Undo. The change made the
    /// revision `made`.
    fn undo_made(&mut self, made: u64) {
        let view = self.service.view();
        if view.rev != made {
            self.notice = Some(Notice::Warn(CONFLICT.into()));
            return;
        }
        let line = view.history.iter().find(|line| line.rev == made).cloned();
        let profiles = self.changed_profiles(line.as_slice());
        let revert = Revert {
            command: json!({ "cmd": "undo" }),
            rev: made,
            seen: Vec::new(),
        };
        self.notice = None;
        self.change(&profiles, Held::Revert(revert));
    }

    /// Takes back the newest change that undo can take back. When that
    /// change is not in the profile on screen, the launcher asks first.
    pub(super) fn undo_newest(&mut self) {
        let rev = activity::next_undo(&self.service.view().history);
        self.step(rev, "undo", "Undo a change to another profile?");
    }

    /// Applies the change again that the newest undo took back.
    pub(super) fn redo_newest(&mut self) {
        let rev = activity::next_redo(&self.service.view().history);
        self.step(rev, "redo", "Redo a change to another profile?");
    }

    /// An undo or a redo (`cmd`) of the revision `rev`.
    fn step(&mut self, rev: Option<u64>, cmd: &str, title: &str) {
        let view = self.service.view();
        let Some(line) = rev.and_then(|rev| view.history.iter().find(|line| line.rev == rev))
        else {
            let words = format!("There is nothing to {cmd}.");
            self.notice = Some(Notice::Info(words));
            return;
        };
        let lines = vec![line.clone()];
        let shown = self.shown_profile();
        let seen = (shown.as_deref()).is_some_and(|slug| line.only_in(slug));
        let here = (shown.as_deref()).is_some_and(|slug| line.touches(slug));
        let revert = Revert {
            command: json!({ "cmd": cmd }),
            rev: view.rev,
            seen: Vec::new(),
        };
        let profiles = self.changed_profiles(&lines);
        if seen {
            self.change(&profiles, Held::Revert(revert));
            return;
        }
        let place = if here {
            "This change is also in another profile than the one that you see."
        } else {
            "This change is in another profile than the one that you see."
        };
        let effect = match cmd {
            "undo" => "Undo takes it back there:",
            _ => "Redo applies it again there:",
        };
        self.mods.undo_ask = Some(UndoAsk {
            title: title.into(),
            intro: format!("{place} {effect}"),
            button: match cmd {
                "undo" => "Undo the change".into(),
                _ => "Redo the change".into(),
            },
            lines,
            profiles,
            revert,
        });
    }

    /// Takes back the revisions `revs` in one new revision, by putting the
    /// profiles back as they were before the oldest of them. The launcher
    /// asks first when that changes more than `profiles`. The changes
    /// from while the launcher was closed count as seen in the profiles
    /// `seen` once the undo goes. Returns false when all of `revs` are
    /// taken back already.
    pub(super) fn undo_revisions(
        &mut self,
        revs: &[u64],
        title: &str,
        profiles: &[String],
        seen: Vec<String>,
    ) -> bool {
        let plan = activity::undo_plan(&self.service.view().history, revs, profiles);
        let any = plan.is_some();
        if let Some(plan) = plan {
            let button = format!("Undo {}", count(plan.all.len(), "change"));
            self.restore(plan, &format!("{title}?"), button, seen);
        }
        any
    }

    /// Puts the profiles of both games back as they were at `plan.to`. The
    /// launcher asks first when that takes back a change that the player
    /// may not expect.
    pub(super) fn restore(
        &mut self,
        plan: RestorePlan,
        title: &str,
        button: String,
        seen: Vec<String>,
    ) {
        let revert = Revert {
            command: json!({ "cmd": "restore", "rev": plan.to }),
            rev: self.service.view().rev,
            seen,
        };
        let profiles = self.changed_profiles(&plan.all);
        if plan.others.is_empty() {
            self.change(&profiles, Held::Revert(revert));
            return;
        }
        let intro = format!(
            "kjk puts the profiles of both games back as they were at revision {}. That also takes back {} that you may not expect:",
            plan.to,
            count(plan.others.len(), "change")
        );
        self.mods.undo_ask = Some(UndoAsk {
            title: title.into(),
            intro,
            button,
            lines: plan.others,
            profiles,
            revert,
        });
    }

    /// The profiles that `lines` changed. A change of a service that does
    /// not name profiles counts for the active profile of both games.
    fn changed_profiles(&self, lines: &[HistoryLine]) -> Vec<String> {
        if lines.iter().any(|line| line.profiles.is_none()) {
            return self.service.view().active_slugs();
        }
        activity::touched_profiles(lines)
    }

    /// The question before an undo that takes back other changes too. It
    /// lists these changes with their profiles.
    pub(super) fn undo_dialog(&mut self, ctx: &egui::Context) {
        let Some(ask) = &self.mods.undo_ask else {
            return;
        };
        let view = self.service.view();
        let (mut yes, mut cancel) = (false, false);
        let escape = dialogs::dialog(ctx, &ask.title, |ui, first| {
            widgets::wrapped(ui, ask.intro.as_str(), Text::Body, theme::INK);
            for line in ask.lines.iter().take(LISTED) {
                let slugs = line.profiles.clone().unwrap_or_default();
                let names: Vec<String> = (slugs.iter())
                    .map(|slug| view.profile_in_words(slug))
                    .collect();
                log_line(ui, line, &names);
            }
            if ask.lines.len() > LISTED {
                widgets::muted(ui, format!("And {} more.", ask.lines.len() - LISTED));
            }
            ui.add_space(theme::SPACE_4);
            ui.horizontal(|ui| {
                yes = dialogs::main_button(ui, &ask.button, first).clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.mods.undo_ask = None;
        } else if yes {
            if let Some(ask) = self.mods.undo_ask.take() {
                self.change(&ask.profiles, Held::Revert(ask.revert));
            }
        }
    }
}

/// The title and the sentence of the question about the locked profiles
/// `names`, which are in quotes already.
fn locked_words(names: &[String]) -> (&'static str, String) {
    match names {
        [one] => (
            "Change a locked profile?",
            format!("The profile {one} is locked for a playthrough. Changing its mods can change how the saves of that playthrough load."),
        ),
        _ => (
            "Change locked profiles?",
            format!("The profiles {} are locked for playthroughs. Changing their mods can change how the saves of those playthroughs load.", and_list(names)),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::locked_words;

    #[test]
    fn the_locked_question_names_every_locked_profile() {
        let one = locked_words(&["\"Light side\"".into()]);
        assert_eq!(one.0, "Change a locked profile?");
        assert!(
            one.1.starts_with("The profile \"Light side\" is locked"),
            "{}",
            one.1
        );
        let two = locked_words(&["\"Default\" (KOTOR)".into(), "\"TSLRCM\"".into()]);
        assert_eq!(two.0, "Change locked profiles?");
        assert!(
            (two.1).starts_with("The profiles \"Default\" (KOTOR) and \"TSLRCM\" are locked"),
            "{}",
            two.1
        );
    }
}
