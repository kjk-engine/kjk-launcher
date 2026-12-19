//! The Mods tab, and the parts of Play that show mods: a line per game with
//! its profile and health, the pill of problems and warnings beside Play,
//! the line about kjk running, and the changes made while the launcher was
//! closed.

use super::*;
use crate::service::{State, Unsupported};

/// The newest changes the Mods tab lists.
const RECENT: usize = 8;

/// How wide the revision number of a change is.
const REV_WIDTH: f32 = 40.0;

/// How wide the profile menu of a game line is.
const PROFILE_MENU: f32 = 260.0;

impl Ready {
    /// The Mods tab. Until the mod list comes, it shows the state of the
    /// mod service, the games' profiles and the newest changes.
    pub(super) fn mods_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        widgets::page_title(ui, "Mods");
        if self.current().is_none() {
            self.mods_without_kjk(ui, ctx);
            return;
        }
        match self.service.state().clone() {
            State::Ready if self.service.view().loaded => self.mods_ready(ui),
            State::Idle | State::Starting | State::Ready => {
                widgets::muted(ui, "Starting mod service…");
            }
            State::Unsupported(why) => self.mods_unsupported(ui, ctx, why),
            State::Refused(why) => {
                widgets::panel(ui, |ui| {
                    ui.label(widgets::text(
                        "The mod service refused the launcher",
                        Text::Heading,
                        theme::INK,
                    ));
                    widgets::muted(ui, why);
                });
            }
            State::Stopped => self.mods_stopped(ui),
        }
    }

    /// No version of kjk is installed: one calm panel with Install kjk.
    fn mods_without_kjk(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let newest = github::newest(&github::installable(
            &self.releases,
            self.config.prereleases,
        ))
        .cloned();
        widgets::panel(ui, |ui| {
            ui.label(widgets::text(
                "kjk is not installed yet",
                Text::Heading,
                theme::INK,
            ));
            widgets::muted(ui, "Install kjk to add and manage mods.");
            ui.add_space(theme::SPACE_3);
            if let Some(release) = newest.filter(|_| self.job.is_none()) {
                if widgets::primary_button(ui, "Install kjk").clicked() {
                    self.start_install(ctx, release, true);
                }
            }
        });
    }

    /// The selected kjk has no mod service, or one that this launcher
    /// cannot talk to.
    fn mods_unsupported(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, why: Unsupported) {
        let selected = self
            .service
            .target()
            .map(|target| target.title.clone())
            .unwrap_or_default();
        let newest_protocol = mod_link::PROTOCOLS.iter().max().copied().unwrap_or(0);
        let (title, lines): (&str, Vec<String>) = match why {
            Unsupported::NoService => match mod_link::SERVICE_SINCE {
                Some(since) => (
                    "The mod manager needs a newer kjk",
                    vec![format!(
                        "The mod manager needs kjk {since} or newer. You selected {selected}."
                    )],
                ),
                None => (
                    "The mod manager needs a newer kjk",
                    vec![
                        format!("You selected {selected}. This version has no mod service."),
                        "No release of kjk has the mod manager yet.".into(),
                    ],
                ),
            },
            Unsupported::Protocol(protocol) if protocol > newest_protocol => (
                "The launcher needs an update",
                vec![
                    format!("The mod service of {selected} is newer than this launcher."),
                    "Update the launcher to manage mods with this version.".into(),
                ],
            ),
            Unsupported::Protocol(_) => (
                "The mod manager needs a newer kjk",
                vec![format!(
                    "The mod service of {selected} is too old for this launcher."
                )],
            ),
        };
        let newest = mod_link::SERVICE_SINCE
            .and_then(|_| {
                github::newest(&github::installable(
                    &self.releases,
                    self.config.prereleases,
                ))
                .cloned()
            })
            .filter(|release| self.config.current.as_deref() != Some(&release.tag_name));
        let (mut switch, mut versions) = (false, false);
        widgets::panel(ui, |ui| {
            ui.label(widgets::text(title, Text::Heading, theme::INK));
            for line in lines {
                widgets::muted(ui, line);
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                if let Some(release) = &newest {
                    let label = format!("Switch to {}", release_menu::title(&release.tag_name));
                    switch = widgets::secondary_button(ui, &label).clicked();
                }
                versions = widgets::secondary_button(ui, "Show versions").clicked();
            });
        });
        if let Some(release) = newest.filter(|_| switch) {
            if self.installed.iter().any(|i| i.tag == release.tag_name) {
                self.choose(release.tag_name.clone());
            } else {
                self.start_install(ctx, release, true);
            }
        }
        if versions {
            self.open_page(settings::Page::Versions);
        }
    }

    /// The service stopped too often: what is safe, how to go on, Restart
    /// and Copy report.
    fn mods_stopped(&mut self, ui: &mut egui::Ui) {
        let (mut restart, mut copy) = (false, false);
        widgets::panel(ui, |ui| {
            ui.label(widgets::text(
                "The mod service stopped. Your mods and profiles are safe.",
                Text::Heading,
                theme::INK,
            ));
            widgets::muted(ui, "Restart the service to keep editing.");
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                restart = widgets::primary_button(ui, "Restart mod service").clicked();
                copy = widgets::secondary_button(ui, "Copy report").clicked();
            });
        });
        if restart {
            self.service.restart();
        }
        if copy {
            ui.ctx().copy_text(self.service.report());
            self.notice = Some(Notice::Info("The report is copied.".into()));
        }
    }

    /// The service answers: the line about kjk running, the changes made
    /// while the launcher was closed, the games, and the newest changes.
    fn mods_ready(&mut self, ui: &mut egui::Ui) {
        self.running_line(ui);
        self.catch_up_card(ui, false);
        self.mods_section(ui);
        ui.add_space(theme::SPACE_6);
        self.recent_changes(ui);
        ui.add_space(theme::SPACE_6);
        self.service_line(ui);
    }

    /// The newest changes, newest first: the revision, who made it, and the
    /// service's summary. An AI's name is in the AI colour.
    fn recent_changes(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Recent changes");
        let history = &self.service.view().history;
        if history.is_empty() {
            widgets::muted(ui, "Nobody has changed the mods yet.");
            return;
        }
        for line in history.iter().take(RECENT) {
            widgets::hairline(ui);
            widgets::line(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(REV_WIDTH, theme::COMPACT),
                    egui::Sense::hover(),
                );
                widgets::paint_centred(
                    ui,
                    &line.rev.to_string(),
                    Text::Mono,
                    theme::INK_FAINT,
                    rect.left(),
                    rect.center().y,
                );
                let color = if line.ai { theme::AI } else { theme::INK };
                ui.label(widgets::text(&line.actor, Text::Label, color));
                ui.add(
                    egui::Label::new(widgets::text(line.summary(), Text::Body, theme::INK_MUTED))
                        .truncate(),
                );
            });
        }
        widgets::hairline(ui);
    }

    /// One line on the state of the mod service, with Restart when it
    /// stopped.
    pub(super) fn service_line(&mut self, ui: &mut egui::Ui) {
        let title = self
            .service
            .target()
            .map(|target| target.title.clone())
            .unwrap_or_else(|| "kjk".into());
        let (status, words) = match self.service.state() {
            State::Ready => (
                Status::Ok,
                format!("The mod service of {title} is running."),
            ),
            State::Idle | State::Starting => (Status::Muted, "Starting mod service…".into()),
            State::Unsupported(_) => (
                Status::Muted,
                format!("{title} has no mod service that this launcher can use."),
            ),
            State::Refused(why) => (Status::Error, why.clone()),
            State::Stopped => (Status::Error, "The mod service stopped.".into()),
        };
        let stopped = *self.service.state() == State::Stopped;
        widgets::line(ui, |ui| {
            widgets::status(ui, status, &words);
            if stopped && widgets::compact_button(ui, "Restart mod service").clicked() {
                self.service.restart();
            }
        });
    }

    /// "kjk is running": edits wait for its next start.
    pub(super) fn running_line(&mut self, ui: &mut egui::Ui) {
        if !self.game_running() {
            return;
        }
        widgets::panel(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::dot(ui, theme::OK);
                ui.label(widgets::text(
                    "kjk is running. Your edits apply the next time kjk starts.",
                    Text::Label,
                    theme::INK,
                ));
            });
        });
        ui.add_space(theme::SPACE_4);
    }

    /// The changes that others made while the launcher was closed, on an
    /// `AI_WASH` card. On Play the card offers Review changes, which opens
    /// Mods. On Mods it offers Dismiss.
    pub(super) fn catch_up_card(&mut self, ui: &mut egui::Ui, on_play: bool) {
        if self.catch_up.is_empty() {
            return;
        }
        let sentence = mod_view::catch_up_sentence(&self.catch_up);
        let mut pressed = false;
        egui::Frame::new()
            .fill(theme::AI_WASH)
            .corner_radius(egui::CornerRadius::same(theme::RADIUS_LG))
            .inner_margin(egui::Margin::symmetric(
                theme::SPACE_4 as i8,
                theme::SPACE_3 as i8,
            ))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                widgets::line(ui, |ui| {
                    widgets::dot(ui, theme::AI);
                    ui.label(widgets::text(&sentence, Text::Label, theme::INK_BRIGHT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if on_play { "Review changes" } else { "Dismiss" };
                        pressed = widgets::compact_button(ui, label).clicked();
                    });
                });
            });
        ui.add_space(theme::SPACE_4);
        if pressed {
            self.review_changes();
        }
    }

    /// The "Mods" section: a line for each installed game with its active
    /// profile and its health. Returns whether it showed anything, which
    /// it does only while the service answers.
    pub(super) fn mods_section(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.service.is_ready() || !self.service.view().loaded {
            return false;
        }
        let report = match &self.games {
            Games::Known(_, Some(report)) => Some(report.clone()),
            _ => None,
        };
        let installed: Vec<Game> = [Game::K1, Game::Tsl]
            .into_iter()
            .filter(|game| {
                report.as_ref().is_none_or(|report| {
                    !matches!(report.status(*game), None | Some(GameStatus::Missing))
                })
            })
            .collect();
        // Play names the section after the mods. The Mods tab has that name
        // in its title already.
        let label = if self.tab == Tab::Play {
            self.catch_up_card(ui, true);
            "Mods"
        } else {
            "Games"
        };
        widgets::section_label(ui, label);
        ui.add_space(theme::SPACE_2);
        if installed.is_empty() {
            widgets::muted(ui, "Choose a game folder in Setup to manage its mods.");
            return true;
        }
        // The lines touch, as rows of a list do.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for game in installed {
                widgets::hairline(ui);
                self.game_line(ui, game);
            }
            widgets::hairline(ui);
        });
        true
    }

    /// One game's line, `GAME_LINE` high: its name, its profile as a pill
    /// that opens the profile menu when the game has two profiles or more,
    /// and its health.
    fn game_line(&mut self, ui: &mut egui::Ui, game: Game) {
        let view = self.service.view();
        let line = view.game(game.key()).cloned().unwrap_or_default();
        let profiles: Vec<mod_view::Profile> = view.profiles_of(game.key()).cloned().collect();
        let mut picked = None;
        let size = egui::vec2(ui.available_width(), theme::GAME_LINE);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_3;
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(theme::GAME_NAME, theme::GAME_LINE),
                egui::Sense::hover(),
            );
            widgets::paint_centred(
                ui,
                game.name(),
                Text::Label,
                theme::INK_FAINT,
                rect.left(),
                rect.center().y,
            );
            if profiles.len() >= 2 {
                let name = line.name.clone().unwrap_or_default();
                let pill = widgets::pill(ui, &name, None, true);
                egui::Popup::from_toggle_button_response(&pill)
                    .frame(widgets::raised_frame())
                    .width(PROFILE_MENU)
                    .align(egui::RectAlign::BOTTOM_START)
                    .show(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        widgets::section_label(ui, &format!("{} profiles", game.name()));
                        for profile in &profiles {
                            let state = if profile.active { "Active" } else { "" };
                            let row = widgets::menu_row(ui, &profile.name, Text::Body, state);
                            if row.clicked() && !profile.active {
                                picked = Some(profile.slug.clone());
                            }
                        }
                    });
            }
            match &line.health {
                Some(health) => {
                    let status = if health.cant_start() {
                        Status::Error
                    } else {
                        Status::Ok
                    };
                    let issues = health.problems + health.warnings > 0;
                    widgets::health(ui, status, &health.line, issues);
                }
                None => widgets::status(ui, Status::Muted, "No profile"),
            }
        });
        if let Some(slug) = picked {
            self.service.use_profile(&slug);
        }
    }

    /// The words of the pill beside Play that names the problems and
    /// warnings of the active profiles, its dot colour, and each game's
    /// health for the tooltip. `None` when there are none.
    pub(super) fn issues(&self) -> Option<(String, egui::Color32, String)> {
        if !self.service.is_ready() {
            return None;
        }
        let view = self.service.view();
        let issues = view.issues();
        let words = issues.words()?;
        let color = if issues.problems > 0 {
            theme::ERROR
        } else {
            theme::WARN
        };
        let lines: Vec<String> = [Game::K1, Game::Tsl]
            .into_iter()
            .filter_map(|game| {
                let health = view.game(game.key())?.health.as_ref()?;
                Some(format!("{}: {}", game.name(), health.line))
            })
            .collect();
        Some((words, color, lines.join("\n")))
    }
}
