//! The window's side of a later start of the launcher: what it asks for, how
//! this window gets in front, and what kjk Studio reads to start the launcher.

use super::*;

/// How long the window tries to get in front. A minimized window needs some
/// time to come back.
const FRONT: Duration = Duration::from_millis(1000);
/// How long it waits between two tries.
const TRY: Duration = Duration::from_millis(100);

impl Ready {
    /// Lets later starts of the launcher reach this window.
    pub(super) fn listen(&mut self, ctx: &egui::Context, running: Option<Running>) {
        if let Some(running) = &running {
            let ctx = ctx.clone();
            running.wake_with(Box::new(move || ctx.request_repaint()));
        }
        self.running = running;
    }

    /// Runs on every frame, and also while no frame is drawn. A launcher that
    /// closes, or that waits hidden for the end of the game, takes no request.
    pub(super) fn keep_running(&mut self, ctx: &egui::Context) {
        if self.leaving {
            return;
        }
        let starts = self.running.as_ref().map(Running::take);
        for start in starts.into_iter().flatten() {
            self.started_again(ctx, start);
        }
        self.keep_to_front(ctx);
        let focused = is_focused(ctx);
        let before = std::mem::replace(&mut self.had_focus, focused);
        if focused && !before {
            self.stay_found();
        }
        self.note_launcher(ctx);
    }

    /// Does what a later start asked for. A start without options only brings
    /// the window to the front.
    fn started_again(&mut self, ctx: &egui::Context, start: Start) {
        if !start.pass.is_empty() {
            self.args = start.pass;
        }
        if start.couch.is_some() {
            self.cli_couch = start.couch;
            self.apply_couch_mode(ctx);
        }
        if let Some(mods) = start.mods {
            self.ask_for_mods(mods);
        }
        self.to_front = Some(Instant::now());
        self.bring_to_front(ctx);
    }

    /// Tries again until the window has the focus. A system can refuse that to
    /// a program that the player did not use last. The launcher then asks for
    /// attention, such as with a mark on its button in the task bar.
    fn keep_to_front(&mut self, ctx: &egui::Context) {
        let Some(since) = self.to_front else {
            return;
        };
        let tried = since.elapsed();
        if tried < TRY {
            ctx.request_repaint_after(TRY);
        } else if is_focused(ctx) {
            self.to_front = None;
        } else if tried < FRONT {
            self.bring_to_front(ctx);
        } else {
            self.to_front = None;
            let kind = egui::UserAttentionType::Informational;
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(kind));
        }
    }

    fn bring_to_front(&self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint_after(TRY);
    }

    /// Makes later starts find this window, in the launcher's present folder.
    pub(super) fn stay_found(&mut self) {
        if let Some(running) = &mut self.running {
            running.stay_in(&self.paths.root);
        }
    }

    /// Keeps the file in kjk's folder that says where this launcher and the
    /// selected kjk Studio are.
    fn note_launcher(&mut self, ctx: &egui::Context) {
        // Another thread can still look for kjk Studio.
        if self.running.is_none() || (self.current().is_some() && !self.studio.known()) {
            return;
        }
        let Some(kjk) = self.paths.kjk_data.clone() else {
            return;
        };
        let key = (
            kjk,
            self.paths.config_file.clone(),
            self.studio.program().map(PathBuf::from),
        );
        self.noted.get(ctx, key, |(kjk, settings, studio)| {
            if let Err(why) = crate::this_launcher::note(kjk, settings, studio.as_deref()) {
                crate::log::line(format!("launcher.json: {why}"));
            }
        });
    }
}

/// Whether the window has the focus. This is also right while no frame is
/// drawn.
fn is_focused(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.raw.focused)
}
