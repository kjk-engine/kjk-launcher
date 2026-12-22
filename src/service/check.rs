//! When the launcher asks the service for the full check (`check`). The
//! full check reads the game's own files, and only it finds conflicts
//! between the mods and the game. It can take some seconds, so the launcher
//! asks for it once for each profile and revision.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long after the last change the launcher asks for the full check, so
/// that a player who changes several mods in a row waits for one check.
pub const AFTER_CHANGE: Duration = Duration::from_secs(2);

/// What to do about the full check of the shown profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Nothing, because the check is current or was asked for already.
    Nothing,
    /// Ask for the check now.
    Ask,
    /// Look again after this time.
    Wait(Duration),
}

/// The checks that the launcher asked for.
#[derive(Debug, Default)]
pub struct Checks {
    /// The profile and the revision that Mods showed last, and when that
    /// revision first showed.
    shown: Option<(String, u64, Instant)>,
    /// The time at which the check of `shown` is due.
    due: Option<Instant>,
    /// Every profile and revision that the launcher asked a check for, and
    /// whether that check worked. A check that failed stays here too, so the
    /// launcher never repeats it.
    asked: HashMap<(String, u64), bool>,
    /// The check that has no answer yet.
    out: Option<(String, u64)>,
}

impl Checks {
    /// What to do while Mods shows `profile` at the revision `rev`.
    /// `needed` says whether its full check is missing or old. The check of
    /// a profile that Mods did not show before is due at once. After a
    /// change it is due [`AFTER_CHANGE`] later.
    pub fn next(&mut self, profile: &str, rev: u64, needed: bool, now: Instant) -> Next {
        let same_profile = (self.shown.as_ref()).is_some_and(|(shown, ..)| shown == profile);
        let same_rev = (self.shown.as_ref()).is_some_and(|(_, shown, _)| *shown == rev);
        if !(same_profile && same_rev) {
            self.shown = Some((profile.to_string(), rev, now));
            self.due = Some(if same_profile {
                now + AFTER_CHANGE
            } else {
                now
            });
        }
        if !needed || self.asked.contains_key(&(profile.to_string(), rev)) {
            return Next::Nothing;
        }
        match self.due {
            Some(due) if due > now => Next::Wait(due - now),
            _ => Next::Ask,
        }
    }

    /// Remembers that the launcher asked for the check of `profile` at the
    /// revision `rev`.
    pub fn asked(&mut self, profile: &str, rev: u64) {
        let check = (profile.to_string(), rev);
        self.asked.insert(check.clone(), false);
        self.out = Some(check);
    }

    /// Whether kjk checks `profile` now.
    pub fn running(&self, profile: &str) -> bool {
        (self.out.as_ref()).is_some_and(|(checked, _)| checked == profile)
    }

    /// The check that was out has its answer, and `worked` says whether the
    /// check ended.
    pub fn answered(&mut self, worked: bool) {
        if let Some(check) = self.out.take() {
            self.asked.insert(check, worked);
        }
    }

    /// The library moved, or kjk put missing files back into it. That makes
    /// no revision, but every full check is old after it, so each check that
    /// worked may run once more. A check that is still out may have read the
    /// files from before, so it counts as one that worked.
    pub fn library_changed(&mut self) {
        let out = self.out.take();
        (self.asked).retain(|check, worked| !*worked && Some(check) != out.as_ref());
    }

    /// The player chose the folder of a game. That makes no revision, but
    /// the game's own files are other files now, and mods that waited for
    /// Jedi Academy may be on again. So every check may run once more, also
    /// one that is still out, because it may have read the old folder.
    pub fn game_folder_changed(&mut self) {
        self.asked.clear();
        self.out = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_runs_again_only_after_a_new_library_or_a_new_game_folder() {
        // What happened, whether the check worked, or `None` when it has
        // no answer yet, and what to do then.
        let moved = Checks::library_changed as fn(&mut Checks);
        let found = Checks::game_folder_changed as fn(&mut Checks);
        let cases = [
            (moved, Some(true), Next::Ask),
            (moved, Some(false), Next::Nothing),
            (moved, None, Next::Ask),
            (found, Some(true), Next::Ask),
            (found, Some(false), Next::Ask),
            (found, None, Next::Ask),
        ];
        for (happened, worked, expected) in cases {
            let now = Instant::now();
            let mut checks = Checks::default();
            assert_eq!(checks.next("restored", 3, true, now), Next::Ask);
            checks.asked("restored", 3);
            assert!(checks.running("restored") && !checks.running("default"));
            if let Some(worked) = worked {
                checks.answered(worked);
                assert!(!checks.running("restored"), "{worked}");
            }
            let again = |checks: &mut Checks| checks.next("restored", 3, true, now);
            assert_eq!(again(&mut checks), Next::Nothing, "{worked:?}");
            happened(&mut checks);
            assert_eq!(again(&mut checks), expected, "{worked:?}");
        }
    }

    #[test]
    fn the_full_check_runs_once_for_each_profile_and_revision() {
        let start = Instant::now();
        let mut checks = Checks::default();
        // Each step is a time in milliseconds, the shown profile, its
        // revision, whether its check is missing or old, and what to do.
        let steps = [
            (0, "restored", 3, true, Next::Ask),
            // The check failed, so it is still missing, and nobody asks again.
            (100, "restored", 3, true, Next::Nothing),
            // Two changes in a row wait for two seconds after the second.
            (
                1000,
                "restored",
                4,
                true,
                Next::Wait(Duration::from_millis(2000)),
            ),
            (
                1500,
                "restored",
                5,
                true,
                Next::Wait(Duration::from_millis(2000)),
            ),
            (
                3000,
                "restored",
                5,
                true,
                Next::Wait(Duration::from_millis(500)),
            ),
            (3500, "restored", 5, true, Next::Ask),
            // Another profile is checked at once when it first shows.
            (3600, "default", 5, true, Next::Ask),
            (3700, "restored", 5, true, Next::Nothing),
            // A check that is current is not asked for.
            (9000, "restored", 6, false, Next::Nothing),
        ];
        for (at, profile, rev, needed, expected) in steps {
            let now = start + Duration::from_millis(at);
            let next = checks.next(profile, rev, needed, now);
            assert_eq!(next, expected, "{profile} at {at} ms");
            if next == Next::Ask {
                checks.asked(profile, rev);
            }
        }
    }
}
