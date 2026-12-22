//! The Play page: the selected version, Play, the update notice, the
//! "Setup" rows for the games, and the selected version's
//! release notes.

use super::*;

impl Ready {
    /// When all is ready and the Setup list is closed, the release notes
    /// fill the rest of the page and scroll inside their panel. Otherwise
    /// the whole page scrolls.
    pub(super) fn play_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(current) = self.current().cloned() else {
            let delta = self.pending_scroll_delta;
            scrolling(ui, "play_empty_scroll", delta, |ui| {
                self.progress(ui);
                self.nothing_installed(ui, ctx);
            });
            return;
        };
        let report = match &self.games {
            Games::Known(_, report) => report.clone(),
            _ => None,
        };
        let ready = report.as_ref().is_some_and(kjk_report::all_ready);
        if ready && !self.show_details {
            self.play_top(ui, ctx, &current, report.as_ref());
            self.release_notes(ui, &current, true);
        } else {
            let delta = if self.was_version_menu_open {
                0.0
            } else {
                self.pending_scroll_delta
            };
            scrolling(ui, "play_page_scroll", delta, |ui| {
                self.play_top(ui, ctx, &current, report.as_ref());
                self.release_notes(ui, &current, false);
            });
        }
    }

    /// The version, Play, the update notice, the games' mods and the Setup
    /// section.
    fn play_top(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        current: &Installed,
        report: Option<&Report>,
    ) {
        self.progress(ui);
        let blocked = kjk_report::blocked_by(report);

        // The buttons are laid out first, so a long version name gets only
        // the room they leave and never runs under them.
        let running = self.game_running();
        let can_play = blocked.is_none() && self.job.is_none() && !running;
        let focus = self.focus_start && can_play && !self.nav.prefer_update;
        let issues = self.issues();
        let (_, (play, issues)) = egui::Sides::new().shrink_left().show(
            ui,
            |ui| self.version_menu(ui, ctx, &current.tag),
            |ui| {
                // Play closes or hides the launcher, which would stop a
                // download or a move half way, so it waits for the job to end.
                let label = if running { "Running" } else { "Play" };
                let play = ui
                    .add_enabled_ui(can_play, |ui| widgets::primary_button(ui, label))
                    .inner;
                nav::register(ui, &play, nav::Role::Landing, false);
                if focus {
                    play.request_focus();
                }
                // A click on the pill of problems and warnings opens Mods.
                let issues = issues.is_some_and(|(parts, health)| {
                    widgets::health_pill(ui, &parts)
                        .on_hover_text(health)
                        .clicked()
                });
                if let Some(game) = blocked {
                    ui.label(widgets::text(
                        format!("Choose the {} folder to play.", game.name()),
                        Text::Body,
                        theme::INK_MUTED,
                    ));
                }
                (play.clicked(), issues)
            },
        );
        if issues {
            self.open_tab(Tab::Mods);
        }
        if play {
            self.play(ctx);
        }
        if !self.config.launched.contains(&current.tag) && self.config.backup_before_new_version {
            ui.label(widgets::text(
                "This version has not started before. Your saves are backed up when it starts.",
                Text::Body,
                theme::INK_MUTED,
            ));
        }
        ui.add_space(theme::SPACE_6);
        self.running_line(ui);

        if let Some(offer) = self.offer().filter(|_| !self.not_now) {
            self.offer_box(ui, ctx, offer);
            ui.add_space(theme::SPACE_6);
        }

        let ja_missing = report.is_some_and(|report| report.optional_and_missing(Game::Ja));
        if ja_missing && !self.config.ja_notice_dismissed {
            self.ja_missing_box(ui, ctx);
            ui.add_space(theme::SPACE_6);
        }

        if self.mods_section(ui) {
            ui.add_space(theme::SPACE_6);
        }
        self.before_you_play(ui, report);
    }

    /// Starts the selected version. The window closes, unless the player
    /// keeps it open after Play. When Steam started the launcher, the
    /// window hides until kjk exits.
    fn play(&mut self, ctx: &egui::Context) {
        let stay_alive = self.from_steam || crate::couch::under_steam();
        // The thread that reads the controllers ends before kjk starts, so
        // that kjk is the only program that uses them.
        self.stop_pad_poller();
        match launch::play(&self.paths, &mut self.config, &self.args) {
            Ok(started) if stay_alive => {
                // Steam counts the time while the launcher runs: it
                // stays, hidden, until kjk exits. The thread below ends the
                // launcher at once, so the mod service stops now. Wayland
                // cannot hide a window, so the window is also minimized and
                // Play says that kjk runs.
                self.leave();
                self.kjk_running = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                let mut child = started.child;
                std::thread::spawn(move || {
                    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
                    std::process::exit(code);
                });
            }
            Ok(started) if self.config.keep_open_after_play => {
                self.watch_game(ctx, started.child);
            }
            Ok(_) => {
                self.leave();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Err(e) => {
                self.start_pad_poller(ctx);
                self.notice = Some(Notice::Error(e));
            }
        }
    }

    /// "What is new in 0.19.0" and the selected version's release notes on
    /// a panel. With `fill` the panel takes the height that is left and
    /// scrolls inside itself.
    fn release_notes(&mut self, ui: &mut egui::Ui, current: &Installed, fill: bool) {
        ui.add_space(theme::SPACE_6);
        if let Some(program) = &current.program {
            self.own_build(ui, program);
            return;
        }
        // A long tag wraps here rather than widening the page.
        ui.add(
            egui::Label::new(widgets::text(
                format!("What is new in {}", release_menu::number(&current.tag)),
                Text::Label,
                theme::INK_FAINT,
            ))
            .wrap_mode(egui::TextWrapMode::Wrap),
        );
        ui.add_space(theme::SPACE_2);
        let notes = self
            .releases
            .iter()
            .find(|r| r.tag_name == current.tag)
            .and_then(|r| r.body.as_deref())
            .map(crate::notes::lines)
            .filter(|lines| !lines.is_empty());
        let Some(lines) = notes else {
            widgets::muted(ui, "The release notes for this version are not available.");
            return;
        };
        let height = (ui.available_height() - 2.0 * theme::SPACE_4).max(80.0);
        let delta = if self.version_menu_open {
            0.0
        } else {
            self.pending_scroll_delta
        };
        widgets::panel(ui, |ui| {
            if fill {
                egui::ScrollArea::vertical()
                    .id_salt("play_notes_scroll")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        nav::apply_scroll(ui, delta);
                        note_lines(ui, &lines);
                    });
            } else {
                note_lines(ui, &lines);
            }
        });
    }

    /// In place of the release notes, for a build the player added: where
    /// its program is.
    fn own_build(&mut self, ui: &mut egui::Ui, program: &std::path::Path) {
        widgets::section_label(ui, "Your build");
        ui.add_space(theme::SPACE_2);
        widgets::panel(ui, |ui| {
            widgets::muted(
                ui,
                "You added this build yourself, so it has no release notes. \
                 Play starts this program:",
            );
            ui.add_space(theme::SPACE_2);
            widgets::wrapped_mono(ui, &program.display().to_string(), theme::INK);
            if !self.gamescope {
                ui.add_space(theme::SPACE_3);
                if widgets::compact_button(ui, "Open its folder").clicked() {
                    launch::open_folder(&crate::own::folder_of(program));
                }
            }
        });
    }

    /// Asks the selected version for its report on a background thread,
    /// unless it was asked already.
    pub(super) fn ask_kjk(&mut self, ctx: &egui::Context, current: &Installed) {
        let fresh = match &self.games {
            Games::Stale => false,
            Games::Asking(tag) | Games::Known(tag, ..) => *tag == current.tag,
        };
        if fresh {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let kjk = current.binary();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(kjk_report::ask(&kjk));
            ctx.request_repaint();
        });
        self.asking = Some(rx);
        self.games = Games::Asking(current.tag.clone());
    }

    /// The "Setup" section: a row for each game.
    pub(super) fn before_you_play(&mut self, ui: &mut egui::Ui, report: Option<&Report>) {
        widgets::section_label(ui, "Setup");
        ui.add_space(theme::SPACE_2);
        if self.game_rows_wait(ui, report) {
            return;
        }
        let Some(report) = report else { return };
        let can_collapse = kjk_report::all_ready(report);
        if can_collapse && !self.show_details {
            let label = if report.optional_and_missing(Game::Ja) {
                "Ready to play (Classic KOTOR)"
            } else {
                "Ready to play"
            };
            ui.horizontal(|ui| {
                widgets::status(ui, Status::Ok, label);
                if widgets::text_button(ui, "Show details").clicked() {
                    self.show_details = true;
                }
            });
            return;
        }
        if can_collapse && widgets::text_button(ui, "Hide details").clicked() {
            self.show_details = false;
        }
        self.game_rows(ui, report);
    }

    /// While the launcher asks kjk where the games are, or when this
    /// version cannot say, one sentence says so. Returns whether it did.
    pub(super) fn game_rows_wait(&mut self, ui: &mut egui::Ui, report: Option<&Report>) -> bool {
        let words = if matches!(self.games, Games::Asking(_) | Games::Stale) {
            "The launcher is asking kjk where the games are."
        } else if report.is_none() {
            "This version of kjk cannot report its game folders. It finds them itself when it starts."
        } else {
            return false;
        };
        ui.label(widgets::text(words, Text::Body, theme::INK_MUTED));
        true
    }

    /// A row for each game, between hairlines.
    pub(super) fn game_rows(&mut self, ui: &mut egui::Ui, report: &Report) {
        for game in Game::ALL {
            widgets::hairline(ui);
            let status = report.status(game).cloned().unwrap_or(GameStatus::Missing);
            ui.push_id(("game", game.key()), |ui| {
                self.game_row(ui, game, &status, report.is_optional(game));
            });
        }
        widgets::hairline(ui);
    }

    /// One game's row: its name, its folder or why kjk needs it, its status
    /// and a button to choose the folder.
    pub(super) fn game_row(
        &mut self,
        ui: &mut egui::Ui,
        game: Game,
        status: &GameStatus,
        optional: bool,
    ) {
        let found = matches!(status, GameStatus::Found { .. });
        let label = if found {
            "Change folder"
        } else {
            "Choose folder"
        };
        let checking = self.folder_check.as_ref().map(|check| check.game);
        let (mut pick, mut typed) = (false, false);
        let couch = self.couch;
        widgets::row(
            ui,
            |ui| {
                ui.label(widgets::text(game.name(), Text::Heading, theme::INK));
                match status {
                    GameStatus::Found { path, .. } | GameStatus::Refused { path, .. } => {
                        widgets::wrapped_mono(ui, &path.display().to_string(), theme::INK_MUTED);
                    }
                    GameStatus::Missing => widgets::muted(ui, game.needed_for(optional)),
                }
                let why = match status {
                    GameStatus::Refused { why, .. } => Some(why.clone()),
                    _ => None,
                };
                if let Some(why) = self.folder_problems.get(game.key()).cloned().or(why) {
                    widgets::muted(ui, why);
                }
            },
            |ui| {
                (pick, typed) = folder_buttons(ui, label, checking.is_none(), couch);
                ui.add_space(theme::SPACE_4);
                if checking == Some(game) {
                    ui.label(widgets::text("Checking", Text::Label, theme::INK_MUTED));
                } else {
                    let (dot, word) = kjk_report::status_word(status, optional);
                    widgets::status(ui, dot, word);
                }
            },
        );
        if pick {
            self.choose_game_folder(ui.ctx(), game);
        }
        if typed {
            self.type_folder(FolderFor::Game(game));
        }
    }

    /// Asks for a game's folder.
    pub(super) fn choose_game_folder(&mut self, ctx: &egui::Context, game: Game) {
        if let Some(folder) = self.ask_folder(FolderFor::Game(game)) {
            self.game_folder_chosen(ctx, game, folder);
        }
    }

    /// kjk checks `folder` on a background thread, and the folder is saved
    /// in kjk's settings only when kjk finds the game there.
    pub(super) fn game_folder_chosen(&mut self, ctx: &egui::Context, game: Game, folder: PathBuf) {
        let Some(current) = self.current().cloned() else {
            return;
        };
        self.clear_error();
        let kjk = current.binary();
        let settings = self.paths.settings();
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let checked = match kjk_report::check(&kjk, game, &folder) {
                Some(GameStatus::Found { .. }) => FolderChecked::Found(
                    settings
                        .ok_or_else(|| {
                            "The launcher could not find kjk's settings file.".to_string()
                        })
                        .and_then(|file| kjk_settings::set_install(&file, game, &folder)),
                ),
                Some(GameStatus::Refused { why, .. }) => FolderChecked::Refused(why),
                _ => FolderChecked::CannotCheck,
            };
            let _ = tx.send(checked);
            ctx.request_repaint();
        });
        self.folder_check = Some(FolderCheck { game, done: rx });
    }

    /// Takes the answer of a folder check, when it has come.
    pub(super) fn poll_folder_check(&mut self) {
        let Some(check) = &self.folder_check else {
            return;
        };
        let Ok(checked) = check.done.try_recv() else {
            return;
        };
        let game = check.game;
        self.folder_check = None;
        match checked {
            FolderChecked::Found(saved) => {
                self.folder_problems.remove(game.key());
                self.notice = Some(match saved {
                    Ok(()) => Notice::Info(format!("The {} folder is saved.", game.name())),
                    Err(e) => Notice::Error(e),
                });
                self.games = Games::Stale;
                self.service.game_folder_changed();
            }
            FolderChecked::Refused(why) => {
                // Setup on Play has a line for the reason, and Mods has not.
                if self.tab == Tab::Mods {
                    self.notice = Some(Notice::Error(format!(
                        "kjk does not find {} in that folder (\"{why}\").",
                        game.name()
                    )));
                }
                self.folder_problems.insert(game.key(), why);
            }
            FolderChecked::CannotCheck => {
                self.notice = Some(Notice::Error(
                    "This version of kjk cannot check a folder.".to_string(),
                ));
            }
        }
    }

    /// The Play page before any version is installed.
    pub(super) fn nothing_installed(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(widgets::text(
            "kjk is not installed yet",
            Text::Display,
            theme::INK,
        ));
        ui.label(widgets::text(
            "kjk needs your own copies of KOTOR and KOTOR II. From kjk 0.26 on, Jedi Academy is optional and adds real-time combat. kjk finds the games the first time it starts.",
            Text::Body,
            theme::INK_MUTED,
        ));
        ui.add_space(theme::SPACE_4);
        let newest = github::newest(&github::installable(
            &self.releases,
            self.config.prereleases,
        ))
        .cloned();
        match newest {
            // While a version installs, the progress line above says so.
            Some(_) if self.job.is_some() => {}
            Some(release) => {
                ui.horizontal(|ui| {
                    let label = format!("Install {}", release_menu::title(&release.tag_name));
                    let install = widgets::primary_button(ui, &label);
                    nav::register(ui, &install, nav::Role::Landing, false);
                    if self.focus_start {
                        install.request_focus();
                    }
                    if install.clicked() {
                        self.start_install(ctx, release, true);
                    }
                    if widgets::secondary_button(ui, "Show all versions").clicked() {
                        self.open_page(settings::Page::Versions);
                    }
                });
            }
            None => {
                let words = if self.checking.is_some() {
                    "The launcher is looking for releases."
                } else {
                    "No release was found for this computer."
                };
                ui.label(widgets::text(words, Text::Body, theme::INK_MUTED));
            }
        }
    }

    /// The selected version as a title that opens the menu of releases and
    /// pre-releases.
    pub(super) fn version_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, current: &str) {
        let button = widgets::version_title(ui, &release_menu::title(current));
        let menu = release_menu::menu(
            &self.releases,
            &self.installed,
            &self.own,
            Some(current),
            self.config.prereleases,
        );
        let mut picked = None;
        let mut show_all = false;
        let mut add = false;
        let busy = self.job.is_some();
        let toggle_requested = std::mem::take(&mut self.toggle_version_menu);
        let close_requested = std::mem::take(&mut self.close_version_menu);
        // A click, Enter/Space while focused, or Y on a controller toggles the menu;
        // B closes it immediately on the same frame without focus flicker.
        let open = close_requested
            .then_some(egui::SetOpenCommand::Bool(false))
            .or_else(|| {
                std::mem::take(&mut self.open_menu).then_some(egui::SetOpenCommand::Bool(true))
            })
            .or((button.clicked() || toggle_requested).then_some(egui::SetOpenCommand::Toggle));
        let was_open = self.was_version_menu_open;
        let menu_scroll_delta = self.pending_scroll_delta;
        let shown = widgets::menu(&button)
            .open_memory(open)
            .width(theme::MENU_WIDTH)
            .show(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical()
                    .id_salt("version_menu_scroll")
                    .max_height(theme::MENU_HEIGHT)
                    .show(ui, |ui| {
                        nav::apply_scroll(ui, menu_scroll_delta);
                        for (label, rows) in [
                            ("Your builds", &menu.own),
                            ("Releases", &menu.releases),
                            ("Pre-releases", &menu.prereleases),
                        ] {
                            if rows.is_empty() {
                                continue;
                            }
                            widgets::section_label(ui, label);
                            for row in rows {
                                let state = match (row.state, row.newest) {
                                    (release_menu::State::Selected, _) => "Selected",
                                    // Your own builds were never installed.
                                    (release_menu::State::Installed, _)
                                        if crate::own::is_own(&row.tag) =>
                                    {
                                        ""
                                    }
                                    (release_menu::State::Installed, _) => "Installed",
                                    (release_menu::State::NotInstalled, true) => {
                                        "Newest. Not installed"
                                    }
                                    (release_menu::State::NotInstalled, false) => "Not installed",
                                };
                                // A second install cannot start during a job.
                                let enabled =
                                    !busy || row.state != release_menu::State::NotInstalled;
                                let resp = ui
                                    .push_id(("vmenu", &row.tag), |ui| {
                                        ui.add_enabled_ui(enabled, |ui| {
                                            widgets::menu_row(
                                                ui,
                                                release_menu::shown_tag(&row.tag),
                                                Text::Mono,
                                                state,
                                            )
                                        })
                                        .inner
                                    })
                                    .inner;
                                if row.state == release_menu::State::Selected {
                                    nav::register(ui, &resp, nav::Role::SelectedMenuRow, false);
                                    if !was_open {
                                        resp.request_focus();
                                    }
                                }
                                if resp.clicked() {
                                    picked = Some(row.clone());
                                    ui.close();
                                }
                            }
                            ui.add_space(theme::SPACE_2);
                        }
                    });
                widgets::hairline(ui);
                if widgets::menu_row(ui, "Add your own build", Text::Body, "").clicked() {
                    add = true;
                    ui.close();
                }
                if widgets::menu_row(ui, "Show all versions", Text::Body, "").clicked() {
                    show_all = true;
                    ui.close();
                }
            });
        if let Some(inner) = shown {
            self.version_menu_open = true;
            // Trap focus and clicks inside the popup so hidden offer-box
            // buttons behind it cannot be focused or activated blindly.
            ctx.memory_mut(|m| m.set_modal_layer(inner.response.layer_id));
            nav::set_active_layer(ctx, inner.response.layer_id);
        } else if was_open && !show_all && !add {
            self.nav.return_focus = Some(button.id);
        }
        if show_all {
            self.open_page(settings::Page::Versions);
        }
        if add {
            self.add_build();
        }
        match picked {
            Some(row) if row.state == release_menu::State::NotInstalled => {
                if let Some(release) = self.releases.iter().find(|r| r.tag_name == row.tag) {
                    self.start_install(ctx, release.clone(), true);
                }
            }
            Some(row) if row.state == release_menu::State::Installed => self.choose(row.tag),
            _ => {}
        }
    }

    /// The notice of a newer version.
    pub(super) fn offer_box(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, offer: Release) {
        let version = release_menu::title(&offer.tag_name);
        widgets::panel(ui, |ui| {
            ui.label(widgets::text(
                format!("{version} is available."),
                Text::Heading,
                theme::INK,
            ));
            ui.label(widgets::text(
                "Your saves are backed up before the new version starts for the first time.",
                Text::Body,
                theme::INK_MUTED,
            ));
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                if !self.gamescope
                    && !offer.html_url.is_empty()
                    && widgets::secondary_button(ui, "Release notes").clicked()
                {
                    ctx.open_url(egui::OpenUrl::new_tab(&offer.html_url));
                }
                if widgets::secondary_button(ui, "Skip this version").clicked() {
                    self.config.skipped = Some(offer.tag_name.clone());
                    self.save();
                }
                let update = ui
                    .add_enabled_ui(self.job.is_none(), |ui| {
                        widgets::secondary_button(ui, "Update")
                    })
                    .inner;
                nav::register(ui, &update, nav::Role::UpdateOffer, false);
                if self.focus_start && self.nav.prefer_update && self.job.is_none() {
                    update.request_focus();
                }
                if update.clicked() {
                    self.start_install(ctx, offer.clone(), true);
                }
            });
        });
    }

    /// The notice that kjk did not find Jedi Academy, shown when the
    /// selected kjk version can play without it. Without this notice, a
    /// player whose Jedi Academy is in a folder kjk does not look in would
    /// play Classic KOTOR without knowing why real-time combat is missing.
    fn ja_missing_box(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let checking = self.folder_check.is_some();
        let problem = self.folder_problems.get(Game::Ja.key()).cloned();
        widgets::panel(ui, |ui| {
            widgets::status(ui, Status::Warn, "Jedi Academy not found");
            ui.add_space(theme::SPACE_2);
            ui.label(widgets::text(
                "kjk needs Jedi Academy for real-time combat. Without it, kjk plays in Classic KOTOR mode. If Jedi Academy is installed, choose its folder.",
                Text::Body,
                theme::INK_MUTED,
            ));
            if let Some(problem) = problem {
                ui.label(widgets::text(problem, Text::Body, theme::ERROR));
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                let choose = ui
                    .add_enabled_ui(!checking, |ui| {
                        widgets::secondary_button(ui, "Choose folder")
                    })
                    .inner;
                if choose.clicked() {
                    self.choose_game_folder(ctx, Game::Ja);
                }
                if widgets::secondary_button(ui, "Dismiss").clicked() {
                    self.config.ja_notice_dismissed = true;
                    self.save();
                }
                if checking {
                    ui.label(widgets::text("Checking", Text::Label, theme::INK_MUTED));
                }
            });
        });
    }
}

/// The whole page in a scroll area, applying right-stick `scroll_delta`.
fn scrolling(ui: &mut egui::Ui, salt: &str, scroll_delta: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            nav::apply_scroll(ui, scroll_delta);
            add(ui);
        });
}

/// Release notes: headings in the heading style, the rest in the body style.
fn note_lines(ui: &mut egui::Ui, lines: &[crate::notes::Line]) {
    use crate::notes::Line;
    for line in lines {
        match line {
            Line::Heading(words) => {
                ui.label(widgets::text(words, Text::Heading, theme::INK));
            }
            Line::Bullet(words) => {
                ui.label(widgets::text(
                    format!("•  {words}"),
                    Text::Body,
                    theme::INK_MUTED,
                ));
            }
            Line::Text(words) => {
                ui.label(widgets::text(words, Text::Body, theme::INK_MUTED));
            }
            Line::Gap => ui.add_space(theme::SPACE_2),
        }
    }
}
