//! The games that the window starts, and the one answer to the question
//! whether a game runs or starts now. Play, Play KOTOR and Try ask it.

use super::*;
use crate::helper::{self, Signal};
use std::process::Child;

/// How often the launcher looks at the programs of this computer while a
/// game is open that it cannot wait for.
const WATCH: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 5000 });

/// How long the command of a trial may run without its game. kjk checks the
/// mod before it opens the game, and reads the log after the game.
const LOST: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 3 * 60 });

/// How long a game waits for the helpers that make way for it.
const PATIENCE: Duration = Duration::from_secs(3);

/// What the window does once its game started.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    /// The window stays open.
    Stay,
    Close,
    /// The window hides until the game ends, because Steam counts the time
    /// while the launcher runs.
    Hide,
}

/// A game that starts on another thread.
pub(super) struct Starting {
    then: Then,
    started: mpsc::Receiver<Result<launch::Started, String>>,
}

/// What the launcher knows of games that it does not wait for: a trial from
/// before the launcher closed, or a game that another program started.
#[derive(Default)]
pub(super) struct Watch {
    /// The look at the programs that runs on another thread, and the number
    /// of the trial's command when the look is about that.
    look: Option<(Option<u32>, mpsc::Receiver<bool>)>,
    looked: Option<Instant>,
    /// Whether the last look found a game.
    open: bool,
    /// When the launcher last knew that the trial goes on.
    trial_seen: Option<Instant>,
    focused: bool,
}

impl Watch {
    /// Forgets the last look, and looks again on the next frame.
    pub(super) fn again(&mut self) {
        *self = Watch {
            focused: self.focused,
            ..Watch::default()
        };
    }

    /// Lets the launcher know of no game until it looks again, which it does
    /// when its window gets the focus.
    #[cfg(test)]
    pub(super) fn sees_nothing(&mut self) {
        *self = Watch {
            looked: Some(Instant::now()),
            focused: true,
            ..Watch::default()
        };
    }

    /// Whether the first look ended.
    #[cfg(test)]
    pub(super) fn looked(&self) -> bool {
        self.looked.is_some() && self.look.is_none()
    }

    /// Whether a look at the programs has to come now.
    fn due(&self, watching: bool, came_back: bool) -> bool {
        let old = |at: Instant| watching && at.elapsed() >= WATCH;
        self.look.is_none() && (came_back || self.looked.is_none_or(old))
    }
}

impl Ready {
    /// Whether a game runs or starts now: the game that Play started, a
    /// trial, or a game that the launcher found on this computer.
    pub(super) fn game_running(&self) -> bool {
        self.starting.is_some()
            || self.kjk_running
            || self.playing.is_some()
            || self.create.tools.trying()
            || self.watch.open
            || (self.service.is_ready() && self.service.view().running)
    }

    /// Starts the selected version with `args` on another thread, unless a
    /// game runs or starts already.
    pub(super) fn start_game(&mut self, ctx: &egui::Context, args: Vec<String>, then: Then) {
        if self.game_running() || self.job.is_some() || self.leaving {
            return;
        }
        let way = self.make_way_for_a_game();
        self.clear_error();
        let (paths, config) = (self.paths.clone(), self.config.clone());
        let (tx, started) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            way();
            let _ = tx.send(launch::begin(&paths, &config, &args));
            ctx.request_repaint();
        });
        self.starting = Some(Starting { then, started });
    }

    /// Lets everything end that must not run beside a game: the thread that
    /// reads the controllers, so that kjk is the only program that uses them,
    /// and the kjk that makes a picture. What this returns waits until both
    /// are gone, so it runs on the thread that starts the game.
    pub(super) fn make_way_for_a_game(&mut self) -> impl FnOnce() + Send + 'static {
        self.scroll_velocity = 0.0;
        self.pending_pad_actions.clear();
        let controllers = self.pad_poller.take();
        self.create.pictures.stop();
        let picture: Vec<Signal> = self.create.pictures.gone().into_iter().collect();
        move || {
            drop(controllers);
            helper::wait_for_all(&picture, PATIENCE);
        }
    }

    /// Runs on every frame. Notices that a game started or ended, and looks
    /// for games that the launcher cannot wait for.
    pub(super) fn keep_games(&mut self, ctx: &egui::Context) {
        self.take_started(ctx);
        let ended = (self.playing.as_ref())
            .is_some_and(|end| !matches!(end.try_recv(), Err(mpsc::TryRecvError::Empty)));
        if ended {
            self.playing = None;
            self.game_ended(ctx);
        }
        self.keep_watch(ctx);
    }

    /// The controllers are the launcher's again, and the mod service has to
    /// say whether kjk still runs.
    pub(super) fn game_ended(&mut self, ctx: &egui::Context) {
        self.start_pad_poller(ctx);
        self.service.refresh();
        self.watch.again();
    }

    fn take_started(&mut self, ctx: &egui::Context) {
        let started = match self.starting.as_ref().map(|start| start.started.try_recv()) {
            None | Some(Err(mpsc::TryRecvError::Empty)) => return,
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                Err("The launcher could not start kjk.".to_string())
            }
            Some(Ok(started)) => started,
        };
        let then = self.starting.take().map_or(Then::Stay, |start| start.then);
        let started = match started {
            Ok(started) => started,
            Err(why) => {
                self.start_pad_poller(ctx);
                self.watch.again();
                self.watch.open = why == launch::ALREADY_OPEN;
                self.notice = Some(if self.watch.open {
                    Notice::Warn(why)
                } else {
                    Notice::Error(why)
                });
                return;
            }
        };
        if launch::note_start(&mut self.config, &started.tag) {
            self.save();
        }
        match then {
            Then::Stay => self.watch_game(ctx, started.child),
            Then::Close => {
                // The window can draw some more frames before it closes.
                self.watch_game(ctx, started.child);
                self.leave();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Then::Hide => self.hide_until_the_end(ctx, started.child),
        }
    }

    /// Whether Steam counts the time while the launcher runs, so that it has
    /// to stay until the game ends.
    pub(super) fn stays_for_steam(&self) -> bool {
        self.from_steam || couch::under_steam()
    }

    /// Hides the window, and ends the launcher together with `child`. Steam
    /// counts the time while the launcher runs. Wayland cannot hide a
    /// window, so the window is also minimized and Play says that kjk runs.
    pub(super) fn hide_until_the_end(&mut self, ctx: &egui::Context, mut child: Child) {
        self.leave();
        self.kjk_running = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        std::thread::spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
            helper::end_all();
            std::process::exit(code);
        });
    }

    /// Waits on another thread for the end of the game that Play started.
    fn watch_game(&mut self, ctx: &egui::Context, mut child: Child) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            let _ = tx.send(());
            ctx.request_repaint();
        });
        self.playing = Some(rx);
    }

    /// Looks at the programs of this computer when the launcher opens, when
    /// its window gets the focus back, and every few seconds while a game is
    /// open that the launcher cannot wait for.
    fn keep_watch(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|input| input.focused);
        let before = std::mem::replace(&mut self.watch.focused, focused);
        let came_back = focused && !before;
        self.take_look();
        if self.starting.is_some() || self.playing.is_some() || self.kjk_running {
            return;
        }
        let trying = self.create.tools.trying();
        if trying {
            self.keep_trial();
        }
        let watching = trying || self.watch.open;
        if self.watch.due(watching, came_back) {
            let trial = self.create.tools.trial_number();
            if trying && trial.is_none() {
                // The command waits before its start.
                self.watch.trial_seen = Some(Instant::now());
            } else {
                self.look(ctx, trial);
            }
            self.watch.looked = Some(Instant::now());
        }
        if watching {
            ctx.request_repaint_after(WATCH);
        }
    }

    fn look(&mut self, ctx: &egui::Context, trial: Option<u32>) {
        let paths = self.paths.clone();
        let before = self.watch.open;
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let found = match trial {
                Some(number) => launch::has_child(number),
                None => launch::game_open(&paths),
            };
            let _ = tx.send(found);
            if trial.is_none() && found != before {
                ctx.request_repaint();
            }
        });
        self.watch.look = Some((trial, rx));
    }

    fn take_look(&mut self) {
        let Some((trial, found)) = &self.watch.look else {
            return;
        };
        let (trial, found) = match found.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => (*trial, false),
            Ok(found) => (*trial, found),
        };
        self.watch.look = None;
        if trial.is_none() {
            self.watch.open = found;
        } else if found {
            self.watch.trial_seen = Some(Instant::now());
        }
    }

    /// Stops the command of a trial whose game is gone, so that it does not
    /// keep Play from working.
    fn keep_trial(&mut self) {
        let seen = *self.watch.trial_seen.get_or_insert_with(Instant::now);
        if seen.elapsed() > LOST {
            self.create.tools.give_up_trial();
        }
    }
}
