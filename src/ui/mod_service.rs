//! The window's side of the mod service: which version's service runs,
//! the kjk command for AI tools, the changes made while the launcher was
//! closed, and the game that Play started while the launcher stays open.

use super::*;
use crate::game_setup::{self, Part};

/// How often the launcher asks whether a game that started elsewhere still
/// runs, for a service without `state` messages, which does not say when
/// the game stops.
const RUNNING_CHECK: Duration = Duration::from_secs(5);

/// The notice after the launcher started a stopped service again.
const RESTARTED: &str = "The mod service stopped, and the launcher started it again.";

impl Ready {
    /// Runs on every frame: asks the selected version for its report, keeps
    /// the service of that version running, points the kjk command at it,
    /// and takes what the service said.
    pub(super) fn keep_service(&mut self, ctx: &egui::Context) {
        if let Some(current) = self.current().cloned() {
            self.ask_kjk(ctx, &current);
        }
        let target = self.service_target();
        self.service.want(target);
        self.service.show_game(Some(self.mods_game().key()));
        self.service.poll();
        self.point_shim();
        if let Some(wait) = self.service.check_shown(std::time::Instant::now()) {
            ctx.request_repaint_after(wait);
        }
        if self.service.take_restarted() {
            self.notice = Some(Notice::Warn(RESTARTED.into()));
        }
        self.mods.folders.follow(self.service.starts());
        // Once the service stopped for good, Mods says so in full.
        let stopped = *self.service.state() == mod_link::State::Stopped;
        if stopped && matches!(&self.notice, Some(Notice::Warn(words)) if words == RESTARTED) {
            self.notice = None;
        }
        if let Some(error) = self.service.take_errors().pop() {
            self.notice = Some(Notice::Error(error));
        }
        if self.service.take_conflict() {
            self.notice = Some(Notice::Warn(mod_link::CONFLICT.into()));
        }
        // Mods says that kjk runs above its list, so an edit there shows
        // no notice (section 9.4 of the plan).
        if self.service.take_applies_on_next_start() && self.tab != Tab::Mods {
            self.notice = Some(Notice::Info(
                "kjk is running. Your change applies the next time kjk starts.".into(),
            ));
        }
        self.part_switched();
        self.look_for_catch_up();
        self.activate_new_profile();
        self.offer_undo();
        let changes = self.service.take_changes();
        let answered = self.take_my_mods();
        self.keep_tools(ctx);
        self.keep_pictures(ctx, answered);
        self.keep_my_mods(ctx, !changes.is_empty());
        self.track_list(ctx, &changes);
        if !changes.is_empty() && self.catch_up_checked {
            for change in &changes {
                self.saw_change(change);
            }
            self.save();
        }
        self.run_steps();
        self.check_running(ctx);
        self.approval_answer();
        self.library_answers();
        self.folders_answer();
        self.profile_transfer_answers();
    }

    /// Says which mods a switch of Jedi Academy paused or brought back, for
    /// as long as the list shows what the player switched to. A player who
    /// turned the Override folder on or off has answered its card.
    fn part_switched(&mut self) {
        for switch in self.service.take_switches() {
            if Some(switch.part.as_str()) == Part::Override.key() {
                let profiles = &self.service.view().profiles;
                let profile = profiles.iter().find(|p| p.slug == switch.profile);
                if let Some(game) = profile.map(|profile| profile.game.clone()) {
                    self.answer_override(game);
                }
            }
            if let Some(words) = game_setup::switch_words(&switch) {
                self.notice = Some(Notice::Academy { words, switch });
            }
        }
        let (Some(Notice::Academy { switch, .. }), Some(listing)) =
            (&self.notice, &self.service.view().listing)
        else {
            return;
        };
        if listing.profile != switch.profile || game_setup::academy_on(listing) != switch.on {
            self.notice = None;
        }
    }

    /// Stops every kjk that works for the launcher before the launcher ends
    /// or hides, so that none stays behind.
    pub(super) fn leave(&mut self) {
        self.leaving = true;
        self.stop_helpers();
    }

    /// Stops the mod service and the commands that make a picture or a
    /// package, and waits until they stopped. The service starts again by
    /// itself when the launcher needs it.
    pub(super) fn stop_helpers(&mut self) {
        self.create.pictures.stop_now();
        self.create.tools.stop_now();
        self.service.shut_down();
    }

    /// The service the launcher wants: the one of the version selected for
    /// Play, once that version's report says whether it is new enough. No
    /// service runs while a job moves its files, or while the launcher ends.
    fn service_target(&mut self) -> Option<mod_link::Target> {
        if self.leaving || self.job.as_ref().is_some_and(|job| job.stops_service) {
            return None;
        }
        let current = self.current()?.clone();
        if let Games::Known(tag, report) = &self.games {
            if *tag == current.tag {
                self.service_for = Some((tag.clone(), report.is_some()));
            }
        }
        let (_, may_start) = self
            .service_for
            .as_ref()
            .filter(|(tag, _)| *tag == current.tag)?;
        Some(mod_link::Target {
            program: current.binary(),
            dir: current.dir.clone(),
            title: release_menu::title(&current.tag),
            may_start: *may_start,
        })
    }

    /// Points the kjk command for AI tools at the version selected for
    /// Play, when that version or kjk's folder changed.
    fn point_shim(&mut self) {
        let (Some(kjk), Some(program)) = (
            self.paths.kjk_data.clone(),
            self.current().map(Installed::binary),
        ) else {
            return;
        };
        let wanted = (kjk, program);
        if self.shim_for.as_ref() == Some(&wanted) {
            return;
        }
        self.shim = Some(crate::shim::point(&wanted.0, &wanted.1));
        self.shim_for = Some(wanted);
    }

    /// Looks once per session, when the service first answered, for the
    /// changes that others made to the active profiles while the launcher
    /// was closed. The first time the launcher meets the service, it has
    /// seen nothing yet, and the present state counts as seen.
    fn look_for_catch_up(&mut self) {
        if self.catch_up_checked || !self.service.is_ready() || !self.service.view().loaded {
            return;
        }
        self.catch_up_checked = true;
        let view = self.service.view();
        let active = view.active_slugs();
        if !self.config.last_seen_rev.is_empty() {
            self.catch_up = mod_view::unseen(&view.history, &self.config.last_seen_rev, &active);
        }
        if self.catch_up.is_empty() {
            self.mark_seen(&active);
        }
    }

    /// Counts `profiles` as seen up to the newest revision. The changes from
    /// while the launcher was closed stay for the other profiles.
    pub(super) fn mark_seen(&mut self, profiles: &[String]) {
        if profiles.is_empty() {
            return;
        }
        let view = self.service.view();
        for slug in profiles {
            self.config.last_seen_rev.insert(slug.clone(), view.rev);
        }
        let active = view.active_slugs();
        self.catch_up = mod_view::unseen(&self.catch_up, &self.config.last_seen_rev, &active);
        self.save();
    }

    /// The slug of the profile that Mods shows.
    pub(super) fn shown_profile(&self) -> Option<String> {
        (self.service.view().listing.as_ref()).map(|listing| listing.profile.clone())
    }

    /// A change that arrived while the launcher was open counts as seen for
    /// its profiles, unless the player has not reviewed the earlier changes
    /// to that profile yet. A change that names no profile counts for every
    /// active profile.
    fn saw_change(&mut self, change: &mod_view::Change) {
        let profiles = if change.profiles.is_empty() {
            self.service.view().active_slugs()
        } else {
            change.profiles.clone()
        };
        for slug in profiles {
            if !self.catch_up_in(&slug).is_empty() {
                continue;
            }
            let seen = self.config.last_seen_rev.entry(slug).or_default();
            *seen = (*seen).max(change.rev);
        }
    }

    /// "Review changes" on Play: Mods opens with the changes marked. It
    /// opens the game on screen when that game's active profile has such
    /// changes, and else the other game.
    pub(super) fn review_from_play(&mut self) {
        let view = self.service.view();
        let shown = self.mods_game();
        let found = [shown, Game::K1, Game::Tsl].into_iter().find_map(|game| {
            let slug = view.active(game.key())?.to_string();
            (!self.catch_up_in(&slug).is_empty()).then_some((game, slug))
        });
        if let Some((game, slug)) = found {
            self.show_mods_of(game);
            self.review_in_activity(slug);
        }
    }

    /// Opens Mods with the mods of `game`, and remembers the game.
    pub(super) fn show_mods_of(&mut self, game: Game) {
        self.open_tab(Tab::Mods);
        self.config.mods_game = Some(game.key().to_string());
        self.save();
    }

    /// Whether kjk found the folder of `game`, or `None` when the selected
    /// kjk did not say so.
    pub(super) fn game_there(&self, game: Game) -> Option<bool> {
        let Games::Known(_, Some(report)) = &self.games else {
            return None;
        };
        let status = report.status(game)?;
        Some(matches!(status, GameStatus::Found { .. }))
    }

    /// Whether kjk runs: the game that Play or `Try` started, or a kjk that
    /// the service says runs.
    pub(super) fn game_running(&self) -> bool {
        self.kjk_running
            || self.playing.is_some()
            || self.create.tools.trying()
            || (self.service.is_ready() && self.service.view().running)
    }

    /// While a kjk that started elsewhere runs, asks the service every few
    /// seconds whether it still runs. A service with `state` messages says
    /// so by itself, so the launcher never asks it.
    fn check_running(&mut self, ctx: &egui::Context) {
        let elsewhere = self.playing.is_none() && self.service.view().running;
        if !elsewhere || !self.service.is_ready() || self.service.has("state") {
            self.running_checked = None;
            return;
        }
        let now = std::time::Instant::now();
        let due = self
            .running_checked
            .is_none_or(|at| now.duration_since(at) >= RUNNING_CHECK);
        if due {
            self.running_checked = Some(now);
            self.service.refresh();
        }
        ctx.request_repaint_after(RUNNING_CHECK);
    }

    /// Keeps the window open while the game that Play started runs, and
    /// asks the service again when it ends.
    pub(super) fn watch_game(&mut self, ctx: &egui::Context, mut child: std::process::Child) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            let _ = tx.send(());
            ctx.request_repaint();
        });
        self.playing = Some(rx);
    }

    /// Notices that the game Play started has ended.
    pub(super) fn poll_game(&mut self, ctx: &egui::Context) {
        let ended = self
            .playing
            .as_ref()
            .is_some_and(|rx| !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        if ended {
            self.playing = None;
            self.start_pad_poller(ctx);
            self.service.refresh();
        }
    }

    /// The Settings page `page`, opened, and remembered for next time.
    pub(super) fn open_page(&mut self, page: settings::Page) {
        self.open_tab(Tab::Settings);
        if self.page != page {
            self.page = page;
            self.config.settings_page = Some(page.key());
            self.save();
        }
    }
}
