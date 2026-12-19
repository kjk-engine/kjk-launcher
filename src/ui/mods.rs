//! The Mods tab, and the parts of Play that show mods. The Mods tab has
//! its header here (the game switch, the profile menu and the health
//! status) with the profile dialogs, and its states before the list comes.
//! The list is in `mods_list`. Play shows a line per game with its profile
//! and health, the pill of problems and warnings beside Play, the line
//! about kjk running, and the changes made while the launcher was closed.

use super::mods_list::{self, menu_item, menu_line, NOT_YET};
use super::*;
use crate::service::view::Profile;
use crate::service::{Edit, State, Unsupported};
use serde_json::json;
use std::collections::BTreeSet;
use std::time::Instant;

/// How wide the profile menu of a game line is.
const PROFILE_MENU: f32 = 260.0;

/// How long the launcher waits for a profile the player made to appear,
/// before it stops trying to make it the active one.
const ACTIVATE_WAIT: Duration = Duration::from_secs(10);

/// A dialog about the profiles of the game that Mods shows.
pub(super) enum ProfileDialog {
    /// A new profile with the game only, and its name so far.
    New(String),
    /// A copy of the profile `from`.
    Copy {
        from: String,
        name: String,
    },
    Rename {
        slug: String,
        name: String,
    },
    Delete {
        slug: String,
        name: String,
    },
}

/// What the player picked in the profile menu.
enum ProfileAction {
    Use(String),
    New,
    Copy,
    Rename,
    Lock(bool),
    Delete,
}

impl Ready {
    /// The Mods tab. Until the service answers, it shows the state of the
    /// mod service, with `SPACE_4` around it.
    pub(super) fn mods_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.current().is_none() {
            mods_list::margin(ui, |ui| self.mods_without_kjk(ui, ctx));
            return;
        }
        match self.service.state().clone() {
            State::Ready if self.service.view().loaded => self.mods_view(ui),
            State::Idle | State::Starting | State::Ready => {
                mods_list::margin(ui, |ui| widgets::muted(ui, "Starting mod service…"));
            }
            State::Unsupported(why) => {
                mods_list::margin(ui, |ui| self.mods_unsupported(ui, ctx, why));
            }
            State::Refused(why) => mods_list::margin(ui, |ui| {
                widgets::panel(ui, |ui| {
                    ui.label(widgets::text(
                        "The mod service refused the launcher",
                        Text::Heading,
                        theme::INK,
                    ));
                    widgets::muted(ui, why);
                });
            }),
            State::Stopped => mods_list::margin(ui, |ui| self.mods_stopped(ui)),
        }
    }

    /// The Mods header, `MODS_HEADER` high: the game switch, a divider, the
    /// profile menu and the health status on the left, and `Add mod` on the
    /// right. Below `MODS_NARROW` the health status shows only its dot and
    /// its counts.
    pub(super) fn mods_header(&mut self, ui: &mut egui::Ui) {
        let narrow = ui.ctx().content_rect().width() < theme::MODS_NARROW;
        let game = self.mods_game();
        let view = self.service.view();
        let line = view.game(game.key()).cloned().unwrap_or_default();
        let profiles: Vec<Profile> = view.profiles_of(game.key()).cloned().collect();
        let listing = view.listing.as_ref();
        let health = listing.map(|l| l.health.clone()).or(line.health.clone());
        let locked = listing.is_some_and(|l| l.locked);
        let (mut chosen, mut action, mut alert) = (None, None, false);
        mods_list::strip(ui, theme::MODS_HEADER, |ui, _| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_3;
            chosen = widgets::segmented(
                ui,
                Some(game),
                &[(Game::K1, Game::K1.name()), (Game::Tsl, Game::Tsl.name())],
            );
            divider(ui);
            if let Some(name) = &line.name {
                let button = profile_button(ui, name, locked);
                let open = std::mem::take(&mut self.mods.profile_menu);
                let command = if button.clicked() {
                    Some(egui::SetOpenCommand::Toggle)
                } else {
                    open.then_some(egui::SetOpenCommand::Bool(true))
                };
                egui::Popup::from_response(&button)
                    .open_memory(command)
                    .frame(widgets::raised_frame())
                    .width(PROFILE_MENU)
                    .align(egui::RectAlign::BOTTOM_START)
                    .show(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        action = profile_menu(ui, &profiles, locked);
                    });
            }
            if let Some(health) = &health {
                alert = health_status(ui, health, narrow).clicked();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(false, |ui| widgets::primary_button(ui, "Add mod"))
                    .response
                    .on_disabled_hover_text(NOT_YET);
            });
        });
        if let Some(game) = chosen {
            self.config.mods_game = Some(game.key().to_string());
            self.mods.selection.clear();
            self.mods.alert_open = false;
            self.save();
        }
        if alert {
            self.mods.alert_open = !self.mods.alert_open;
        }
        let active = line.active.unwrap_or_default();
        let name = line.name.unwrap_or_default();
        match action {
            Some(ProfileAction::Use(slug)) => self.service.use_profile(&slug),
            Some(ProfileAction::New) => self.mods.dialog = Some(ProfileDialog::New(String::new())),
            Some(ProfileAction::Copy) => {
                let name = format!("{name} copy");
                self.mods.dialog = Some(ProfileDialog::Copy { from: active, name });
            }
            Some(ProfileAction::Rename) => {
                self.mods.dialog = Some(ProfileDialog::Rename { slug: active, name });
            }
            Some(ProfileAction::Delete) => {
                self.mods.dialog = Some(ProfileDialog::Delete { slug: active, name });
            }
            Some(ProfileAction::Lock(on)) => {
                let command = json!({ "cmd": "lock", "on": on });
                self.service
                    .edit(Edit::Commands(vec![command]), move |l| l.locked = on);
            }
            None => {}
        }
    }

    /// The open profile dialog, and the question before an edit of a
    /// locked profile.
    pub(super) fn mods_dialogs(&mut self, ctx: &egui::Context) {
        self.locked_dialog(ctx);
        let Some(dialog) = &mut self.mods.dialog else {
            return;
        };
        let (title, button, note) = match dialog {
            ProfileDialog::New(_) => (
                "New profile",
                "Make profile",
                "The new profile starts with the game only.",
            ),
            ProfileDialog::Copy { .. } => (
                "Copy profile",
                "Copy profile",
                "The copy starts with the same mods in the same order.",
            ),
            ProfileDialog::Rename { .. } => ("Rename profile", "Rename", ""),
            ProfileDialog::Delete { .. } => ("Delete profile", "Delete profile", ""),
        };
        let (mut submit, mut cancel) = (false, false);
        let escape = dialogs::dialog(ctx, title, |ui, first| {
            let ready = match dialog {
                ProfileDialog::Delete { name, .. } => {
                    let words = format!(
                        "Delete the profile {name}? Its mods stay in the library, and Undo brings the profile back."
                    );
                    ui.add(
                        egui::Label::new(widgets::text(words, Text::Body, theme::INK_MUTED)).wrap(),
                    );
                    true
                }
                ProfileDialog::New(name)
                | ProfileDialog::Copy { name, .. }
                | ProfileDialog::Rename { name, .. } => {
                    let field = egui::TextEdit::singleline(name).desired_width(f32::INFINITY);
                    let field = widgets::add(ui, field);
                    if first {
                        field.request_focus();
                    }
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if !note.is_empty() {
                        widgets::muted(ui, note);
                    }
                    !name.trim().is_empty()
                }
            };
            submit &= ready;
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                let delete = matches!(dialog, ProfileDialog::Delete { .. });
                let main = ui.add_enabled_ui(ready, |ui| {
                    dialogs::main_button(ui, button, first && delete)
                });
                submit |= main.inner.clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.mods.dialog = None;
        } else if submit {
            if let Some(dialog) = self.mods.dialog.take() {
                self.profile_change(dialog);
            }
        }
    }

    /// Sends the answer of a profile dialog to the service. A new profile
    /// or a copy becomes the active one once the service lists it. A
    /// deleted profile can come back with Undo.
    fn profile_change(&mut self, dialog: ProfileDialog) {
        let game = self.mods_game();
        let view = self.service.view();
        let before: BTreeSet<String> = view.profiles.iter().map(|p| p.slug.clone()).collect();
        let active = view.game(game.key()).and_then(|line| line.active.clone());
        let mut made = false;
        let mut undo = None;
        let commands = match dialog {
            ProfileDialog::New(name) => {
                made = true;
                vec![json!({ "cmd": "profile_new", "name": name.trim(), "game": game.key() })]
            }
            ProfileDialog::Copy { from, name } => {
                made = true;
                vec![json!({ "cmd": "profile_copy", "from": from, "name": name.trim() })]
            }
            ProfileDialog::Rename { slug, name } => {
                vec![json!({ "cmd": "profile_rename", "slug": slug, "name": name.trim() })]
            }
            ProfileDialog::Delete { slug, name } => {
                // kjk does not delete the active profile, so another one of
                // the game becomes active first, in the same revision.
                let other = (view.profiles_of(game.key()))
                    .find(|p| p.slug != slug)
                    .map(|p| p.slug.clone());
                let mut commands = Vec::new();
                if active.as_deref() == Some(slug.as_str()) {
                    if let Some(other) = other {
                        commands.push(json!({ "cmd": "profile_use", "slug": other }));
                    }
                }
                commands.push(json!({ "cmd": "profile_delete", "slug": slug }));
                undo = Some(format!("Deleted the profile {name}."));
                commands
            }
        };
        self.service.edit(Edit::Commands(commands), |_| {});
        if made {
            self.mods.activate = Some((game.key().to_string(), before, Instant::now()));
        }
        if let Some(words) = undo {
            self.notice = Some(Notice::Undo(words));
        }
    }

    /// Makes the profile the player made the active one, once the service
    /// lists it.
    pub(super) fn activate_new_profile(&mut self) {
        let Some((game, before, asked)) = &self.mods.activate else {
            return;
        };
        if asked.elapsed() > ACTIVATE_WAIT {
            self.mods.activate = None;
            return;
        }
        if self.service.editing() {
            return;
        }
        let made = (self.service.view().profiles_of(game))
            .find(|p| !before.contains(&p.slug))
            .map(|p| p.slug.clone());
        if let Some(slug) = made {
            self.mods.activate = None;
            self.service.use_profile(&slug);
        }
    }

    /// Asks before an edit of a locked profile. Once the player agrees, the
    /// launcher does not ask again for that profile until it restarts.
    fn locked_dialog(&mut self, ctx: &egui::Context) {
        if self.mods.locked_edit.is_none() {
            return;
        }
        let listing = self.service.view().listing.as_ref();
        let name = listing.map(|l| l.name.clone()).unwrap_or_default();
        let slug = listing.map(|l| l.profile.clone()).unwrap_or_default();
        let (mut change, mut cancel) = (false, false);
        let escape = dialogs::dialog(ctx, "Change a locked profile?", |ui, first| {
            let words = format!(
                "{name} is locked for a playthrough. Changing its mods can change how the saves of that playthrough load."
            );
            ui.add(egui::Label::new(widgets::text(words, Text::Body, theme::INK_MUTED)).wrap());
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                change = dialogs::main_button(ui, "Change it", first).clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.mods.locked_edit = None;
        } else if change {
            if let Some((edit, local)) = self.mods.locked_edit.take() {
                self.mods.unlocked = Some(slug);
                self.edit_mods(edit, local);
            }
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

    /// The line on Play while kjk runs. Edits wait for its next start.
    pub(super) fn running_line(&mut self, ui: &mut egui::Ui) {
        if !self.game_running() {
            return;
        }
        let words = self.running_words(None);
        widgets::panel(ui, |ui| {
            ui.horizontal(|ui| {
                widgets::dot(ui, theme::OK);
                ui.label(widgets::text(words, Text::Label, theme::INK));
            });
        });
        ui.add_space(theme::SPACE_4);
    }

    /// The sentence about kjk running. When the service says which game kjk
    /// plays, it names the game and its profile, as section 6.8 of the plan
    /// asks. `game` picks the game to name, and `None` takes the first game
    /// that kjk plays.
    pub(super) fn running_words(&self, game: Option<Game>) -> String {
        let playing = (self.service.view().playing.iter())
            .filter_map(|line| Some((Game::from_key(&line.game)?, line.name.as_deref())))
            .find(|(played, _)| game.is_none_or(|game| game == *played));
        match playing {
            Some((game, Some(name))) => format!(
                "{} is running with {name}. Your edits apply next time {} starts.",
                game.name(),
                game.name()
            ),
            Some((game, None)) => format!(
                "{} is running. Your edits apply next time {} starts.",
                game.name(),
                game.name()
            ),
            None => "kjk is running. Your edits apply the next time kjk starts.".to_string(),
        }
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
        self.catch_up_card(ui, true);
        widgets::section_label(ui, "Mods");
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

/// The profile menu: the game's profiles with their mod counts, the active
/// one checked, then what the player can do with the active profile.
fn profile_menu(ui: &mut egui::Ui, profiles: &[Profile], locked: bool) -> Option<ProfileAction> {
    let mut picked = None;
    for profile in profiles {
        let count = profile.mods.to_string();
        if menu_item(ui, &profile.name, &count, profile.active, true).clicked() && !profile.active {
            picked = Some(ProfileAction::Use(profile.slug.clone()));
        }
    }
    menu_line(ui);
    let lock = if locked {
        "Unlock profile"
    } else {
        "Lock profile"
    };
    let items = [
        ("New profile", ProfileAction::New, true),
        ("Copy profile", ProfileAction::Copy, true),
        ("Rename profile", ProfileAction::Rename, true),
        (lock, ProfileAction::Lock(!locked), true),
        ("Delete profile", ProfileAction::Delete, profiles.len() > 1),
    ];
    for (words, action, enabled) in items {
        let item = menu_item(ui, words, "", false, enabled);
        let item = if enabled {
            item
        } else {
            item.on_hover_text("A game keeps at least one profile.")
        };
        if item.clicked() {
            picked = Some(action);
        }
    }
    picked
}

/// The profile button of the Mods header: the profile's name in the
/// heading style in `INK_BRIGHT`, a lock sign when it is locked, and a
/// chevron. It is `PILL` high, with `SURFACE` under the pointer.
fn profile_button(ui: &mut egui::Ui, name: &str, locked: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        name.to_string(),
        theme::font(Text::Heading),
        theme::INK_BRIGHT,
    );
    let lock = if locked {
        theme::SIGN + theme::SPACE_2
    } else {
        0.0
    };
    let width = galley.size().x + lock + theme::SPACE_1 + theme::SIGN + 2.0 * theme::SPACE_2;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, theme::PILL), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(
            rect,
            egui::CornerRadius::same(theme::RADIUS_MD),
            theme::SURFACE,
        );
    }
    let mut x = rect.left() + theme::SPACE_2;
    let middle = rect.center().y;
    if locked {
        widgets::paint_lock(
            painter,
            egui::pos2(x + theme::SIGN / 2.0, middle),
            theme::INK_MUTED,
        );
        x += lock;
    }
    let width = galley.size().x;
    painter.galley(
        egui::pos2(x, middle - galley.size().y / 2.0),
        galley,
        theme::INK_BRIGHT,
    );
    let chevron = egui::pos2(x + width + theme::SPACE_1 + theme::SIGN / 2.0, middle);
    widgets::paint_menu_chevron(painter, chevron, theme::INK_FAINT);
    let response = if locked {
        response.on_hover_text("This profile is locked for a playthrough.")
    } else {
        response
    };
    widgets::focus_outline(ui, &response);
    response
}

/// The health status of the Mods header, such as "Ready · 2 warnings". A
/// click opens or closes the alert card. When `narrow`, only the dot and
/// the counts show.
fn health_status(ui: &mut egui::Ui, health: &mod_view::Health, narrow: bool) -> egui::Response {
    let status = if health.cant_start() {
        Status::Error
    } else {
        Status::Ok
    };
    let issues = health.problems + health.warnings > 0;
    // A narrow window shows only the counts. A line without counts, such
    // as "Ready", stays whole, so that the dot never stands alone.
    let line = if narrow {
        health
            .line
            .split_once(" · ")
            .map_or(health.line.as_str(), |(_, counts)| counts)
    } else {
        health.line.as_str()
    };
    let shown = ui
        .scope(|ui| widgets::health(ui, status, line, issues))
        .response;
    let response = ui
        .interact(
            shown.rect,
            ui.scope_id().with("health status"),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if narrow {
        response.on_hover_text(&health.line)
    } else {
        response
    };
    widgets::focus_outline(ui, &response);
    response
}

/// A 1 by 16 `LINE` divider between the game switch and the profile.
fn divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(theme::HAIRLINE, theme::SPACE_4),
        egui::Sense::hover(),
    );
    ui.painter().rect_filled(rect, 0.0, theme::LINE);
}
