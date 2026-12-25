//! The Mods tab, and the parts of Play that show mods. The Mods tab has
//! its header here (the game switch, the profile menu and the health
//! status) with the profile dialogs, and its states before the list comes.
//! The list is in `mods_list`. Play shows a line per game with its profile
//! and health, the pill of problems and warnings beside Play, the line
//! about kjk running, and the changes made while the launcher was closed.

use super::ask::Held;
use super::games::Then;
use super::mods_list::{self, menu_item, menu_line};
use super::*;
use crate::activity;
use crate::mod_list;
use crate::service::names::quoted;
use crate::service::view::{count, joined, GameLine, Part, Profile};
use crate::service::{Edit, Query, State, Unsupported};
use serde_json::json;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

/// How wide the profile menu of a game line is.
const PROFILE_MENU: f32 = 260.0;

/// The room for the two buttons of the line about an open profile.
const OPENED_CONTROLS: f32 = 260.0;

/// How long the launcher waits for a profile the player made to appear,
/// before it stops trying to show it.
const MADE_WAIT: Duration = Duration::from_secs(10);

/// A profile that the player made with New profile or Copy profile.
pub(super) struct MadeProfile {
    game: Game,
    /// The slugs of the profiles that were there before.
    before: BTreeSet<String>,
    asked: Instant,
    /// Whether Mods only shows it, because the profile on screen was not the
    /// active one either. Otherwise it becomes the active one.
    only_shown: bool,
}

/// A dialog that asks for a name or a yes, about the profiles of the game
/// that Mods shows or about the groups of the shown profile.
pub(super) enum NameDialog {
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
    /// A new group for the mods `mods`, and its name so far.
    NewGroup {
        mods: Vec<String>,
        name: String,
    },
    RenameGroup {
        from: String,
        name: String,
    },
}

/// The most characters that kjk keeps of the name of a profile or a group.
const NAME_MAX: usize = 64;

/// The ending of the file that kjk exports a profile to.
pub(super) const PROFILE_FILE: &str = "kjkprofile";

/// The hover text of a menu item that needs an active profile that kjk can
/// read.
const NO_PROFILE: &str = "Choose a profile first.";

/// What the player picked in the profile menu.
enum ProfileAction {
    Use(String),
    New,
    Copy,
    Rename,
    Lock(bool),
    Delete,
    History,
    Export,
    Import,
}

/// Why a tab that needs the mod service cannot show the mods yet.
pub(super) enum NoService {
    /// No version of kjk is installed.
    NoKjk,
    Starting,
    /// The selected kjk is too old for the tab, or too new for the launcher.
    Unsupported(Unsupported),
    Refused(String),
    Stopped,
}

impl Ready {
    /// Why the mod service has nothing to show yet, or `None` once it does.
    pub(super) fn no_service(&self) -> Option<NoService> {
        if self.current().is_none() {
            return Some(NoService::NoKjk);
        }
        match self.service.state().clone() {
            State::Ready if self.service.view().loaded => None,
            State::Idle | State::Starting | State::Ready => Some(NoService::Starting),
            State::Unsupported(why) => Some(NoService::Unsupported(why)),
            State::Refused(why) => Some(NoService::Refused(why)),
            State::Stopped => Some(NoService::Stopped),
        }
    }

    /// What Mods and Create show in place of the mods while there are none
    /// to show: why, and what the player can do about it.
    pub(super) fn service_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, why: NoService) {
        match why {
            NoService::NoKjk => self.mods_without_kjk(ui, ctx),
            NoService::Starting => widgets::muted(ui, "Starting mod service…"),
            NoService::Unsupported(why) => self.mods_unsupported(ui, ctx, why),
            NoService::Refused(why) => widgets::panel(ui, |ui| {
                ui.label(widgets::text(
                    "The mod service refused the launcher",
                    Text::Heading,
                    theme::INK,
                ));
                widgets::muted(ui, why);
            }),
            NoService::Stopped => self.mods_stopped(ui),
        }
    }

    /// The Mods tab. Until the service answers, it shows the state of the
    /// mod service, with `SPACE_4` around it.
    pub(super) fn mods_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        match self.no_service() {
            Some(why) => mods_list::margin(ui, |ui| self.service_panel(ui, ctx, why)),
            None => self.mods_view(ui),
        }
    }

    /// The Mods header, `MODS_HEADER` high: the game switch, a divider, the
    /// profile menu and the health status on the left, and Activity, Play
    /// KOTOR and the Add menu on the right. The profile menu is always
    /// there, because a game without an active profile needs it most.
    pub(super) fn mods_header(&mut self, ui: &mut egui::Ui) {
        let game = self.mods_game();
        let view = self.service.view();
        let line = view.shown_line(game.key()).unwrap_or_default();
        let profiles: Vec<Profile> = view.profiles_of(game.key()).cloned().collect();
        let listing = view.listing.as_ref();
        let health = listing.map(|l| l.health.clone()).or(line.health.clone());
        let locked = listing.is_some_and(|l| l.locked);
        let checking = self.service.checking();
        let (mut chosen, mut action, mut alert, mut play) = (None, None, false, false);
        mods_list::strip(ui, theme::MODS_HEADER, |ui, _| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_3;
            chosen = widgets::segmented(
                ui,
                Some(game),
                &[(Game::K1, Game::K1.name()), (Game::Tsl, Game::Tsl.name())],
            );
            divider(ui);
            let button = profile_button(ui, line.profile_words(), locked);
            let open = std::mem::take(&mut self.mods.profile_menu);
            let command = if button.clicked() {
                Some(egui::SetOpenCommand::Toggle)
            } else {
                open.then_some(egui::SetOpenCommand::Bool(true))
            };
            let can_export_import = self.service.has("profile_export_import");
            widgets::menu(
                &button,
                |menu| menu.open_memory(command).width(PROFILE_MENU),
                |ui| {
                    action = profile_menu(ui, &profiles, &line, locked, can_export_import);
                },
            );
            if let Some(health) = &health {
                alert = health_status(ui, &health.parts()).clicked();
            }
            if checking {
                ui.label(widgets::text("Checking", Text::Label, theme::INK_FAINT))
                    .tip("kjk checks the mods against the game's own files.");
            }
            // These buttons keep their ids when the words before them come
            // or go. Otherwise an open menu closes and a click is lost.
            let buttons = ui.scope_id().with("header buttons");
            widgets::at_end_as(ui, buttons, egui::Align::Center, |ui| {
                self.activity_button(ui);
                play = self.play_game_button(ui, game);
                self.add_menu(ui);
            });
        });
        if play {
            self.play_from_mods(ui.ctx(), game);
        }
        if let Some(game) = chosen {
            self.show_mods_of(game);
        }
        if alert {
            self.mods.alert_open = !self.mods.alert_open;
        }
        let active = line.active.unwrap_or_default();
        let name = line.name.unwrap_or_default();
        match action {
            Some(ProfileAction::Use(slug)) => self.use_profile(game, slug),
            Some(ProfileAction::New) => self.mods.dialog = Some(NameDialog::New(String::new())),
            Some(ProfileAction::Copy) => {
                let name = copy_name(&name);
                self.mods.dialog = Some(NameDialog::Copy { from: active, name });
            }
            Some(ProfileAction::Rename) => {
                self.mods.dialog = Some(NameDialog::Rename { slug: active, name });
            }
            Some(ProfileAction::Delete) => {
                self.mods.dialog = Some(NameDialog::Delete { slug: active, name });
            }
            Some(ProfileAction::History) => self.open_pane(panes::Pane::History),
            Some(ProfileAction::Export) => self.choose_path(ui.ctx(), PathFor::Export(active)),
            Some(ProfileAction::Import) => self.choose_path(ui.ctx(), PathFor::Import(game)),
            Some(ProfileAction::Lock(on)) => {
                let command = json!({ "cmd": "lock", "on": on });
                self.service
                    .edit(Edit::Commands(vec![command]), move |l| l.locked = on);
            }
            None => {}
        }
    }

    /// The open dialog of the Mods tab.
    pub(super) fn mods_dialogs(&mut self, ctx: &egui::Context) {
        self.delete_dialog(ctx);
        self.sheet_window(ctx);
        self.patch_window(ctx);
        self.name_dialog(ctx);
        self.undo_dialog(ctx);
        self.locked_dialog(ctx);
    }

    /// The dialog that asks for a name or a yes, about a profile or a
    /// group.
    fn name_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.mods.dialog else {
            return;
        };
        let (title, button, note) = match dialog {
            NameDialog::New(_) => (
                "New profile",
                "Make profile",
                "The new profile starts with the game only.",
            ),
            NameDialog::Copy { .. } => (
                "Copy profile",
                "Copy profile",
                "The copy starts with the same mods in the same order.",
            ),
            NameDialog::Rename { .. } => ("Rename profile", "Rename", ""),
            NameDialog::Delete { .. } => ("Delete profile", "Delete profile", ""),
            NameDialog::NewGroup { .. } => (
                "New group",
                "Make group",
                "The mods move into the new group. They keep their places in the load order.",
            ),
            NameDialog::RenameGroup { .. } => ("Rename group", "Rename", ""),
        };
        let (mut submit, mut cancel) = (false, false);
        let escape = dialogs::dialog(ctx, title, |ui, first| {
            let ready = match dialog {
                NameDialog::Delete { name, .. } => {
                    let words = format!(
                        "Delete the profile {}? Its mods stay in the library, and Undo brings the profile back.",
                        quoted(name)
                    );
                    widgets::wrapped(ui, words, Text::Body, theme::INK_MUTED);
                    true
                }
                NameDialog::New(name)
                | NameDialog::Copy { name, .. }
                | NameDialog::Rename { name, .. }
                | NameDialog::NewGroup { name, .. }
                | NameDialog::RenameGroup { name, .. } => {
                    let field = egui::TextEdit::singleline(name)
                        .char_limit(NAME_MAX)
                        .desired_width(f32::INFINITY);
                    let field = widgets::add_text_edit(ui, field);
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
                let delete = matches!(dialog, NameDialog::Delete { .. });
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

    /// Sends the answer of a profile dialog to the service. `show_made` takes
    /// care of a new profile and of a copy. A deleted profile can come back
    /// with Undo.
    fn profile_change(&mut self, dialog: NameDialog) {
        let game = self.mods_game();
        let view = self.service.view();
        let before: BTreeSet<String> = view.profiles.iter().map(|p| p.slug.clone()).collect();
        let active = view.game(game.key()).and_then(|line| line.active.clone());
        let only_shown = view.opened.is_some();
        let command = match dialog {
            NameDialog::NewGroup { mods, name } => {
                let name = name.trim().to_string();
                let commands = vec![
                    json!({ "cmd": "group_new", "name": name }),
                    json!({ "cmd": "group_add", "name": name, "mods": mods }),
                ];
                self.edit_commands(commands, move |l| mod_list::put_in_group(l, &name, &mods));
                return;
            }
            NameDialog::RenameGroup { from, name } => {
                let to = name.trim().to_string();
                let command = json!({ "cmd": "group_rename", "name": from, "to": to });
                self.edit_commands(vec![command], move |l| {
                    mod_list::rename_group(l, &from, &to)
                });
                return;
            }
            NameDialog::New(name) => {
                json!({ "cmd": "profile_new", "name": name.trim(), "game": game.key() })
            }
            NameDialog::Copy { from, name } => {
                json!({ "cmd": "profile_copy", "from": from, "name": name.trim() })
            }
            NameDialog::Rename { slug, name } => {
                let command = json!({ "cmd": "profile_rename", "slug": slug, "name": name.trim() });
                let edit = Edit::Commands(vec![command]);
                self.change(&[slug], Held::Edit(edit, Box::new(|_| {})));
                return;
            }
            NameDialog::Delete { slug, name } => {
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
                let done = format!("Deleted the profile {}.", quoted(&name));
                self.change(&[slug], Held::DeleteProfile(commands, done));
                return;
            }
        };
        self.service.edit(Edit::Commands(vec![command]), |_| {});
        self.mods.made = Some(MadeProfile {
            game,
            before,
            asked: Instant::now(),
            only_shown,
        });
    }

    /// The `Play KOTOR` (or `Play KOTOR II`) button in the Mods header. It
    /// is disabled while kjk runs, while a job runs, when no kjk version is
    /// installed, when the game folder is missing, or when the active profile
    /// cannot start.
    fn play_game_button(&self, ui: &mut egui::Ui, game: Game) -> bool {
        let running = self.game_running();
        let report = match &self.games {
            Games::Known(_, Some(report)) => Some(report),
            _ => None,
        };
        let blocked = kjk_report::blocked_by(report).is_some();
        let view = self.service.view();
        let line = view.game(game.key());
        // The list is about another profile than the one that the game uses.
        let opened = view.opened.is_some();
        let health = match &view.listing {
            Some(listing) if !opened => Some(&listing.health),
            _ => line
                .and_then(|line| line.health.as_ref())
                .filter(|_| opened),
        };
        let cant_start = health.is_some_and(|health| health.cant_start());
        let enabled =
            !running && self.job.is_none() && self.current().is_some() && !blocked && !cant_start;
        let label = if running {
            "Running".to_string()
        } else {
            format!("Play {}", game.name())
        };
        let hover = if running {
            "kjk is already running.".to_string()
        } else if cant_start {
            "kjk cannot find the game files for this game.".to_string()
        } else if blocked {
            "Choose the missing game folder in Settings → Games first.".to_string()
        } else if self.current().is_none() {
            "Install kjk first.".to_string()
        } else if self.service.has("play_game") {
            let with = match line.filter(|line| opened && line.active.is_some()) {
                Some(line) => format!(" with the profile {}", quoted(line.profile_words())),
                None => String::new(),
            };
            format!("Starts {}{with} and keeps the launcher open.", game.name())
        } else {
            "Starts kjk and keeps the launcher open. Choose the game in kjk's menu.".to_string()
        };
        ui.add_enabled_ui(enabled, |ui| widgets::compact_button(ui, &label))
            .inner
            .tip(&hover)
            .tip_disabled(&hover)
            .clicked()
    }

    /// Makes `slug` the active profile of `game`, which Mods shows. When Mods
    /// shows another profile than the active one, it goes on until the service
    /// made `slug` the active one.
    fn use_profile(&mut self, game: Game, slug: String) {
        if self.service.view().active(game.key()) == Some(&slug) {
            self.mods.opened = None;
        } else {
            self.service.use_profile(&slug);
            self.mods.using = Some(slug);
        }
    }

    /// Shows the Mods tab as a start of the launcher asked. The service can
    /// still be on its way, so the profile waits for its list of profiles.
    pub(super) fn ask_for_mods(&mut self, mods: ShowMods) {
        let named = mods.game.as_deref().and_then(Game::from_key);
        let game = named.filter(|game| *game != Game::Ja);
        self.show_mods_of(game.unwrap_or(self.mods_game()));
        // Nothing covers the list.
        self.mods.pane = None;
        self.mods.side_over = false;
        self.mods.asked = mods.profile.is_some().then_some((mods, false));
    }

    /// Opens the profile that a start of the launcher asked for. A profile that
    /// does not exist, or that is of another game than the start named, leaves
    /// the active one. Mods stops showing a profile that is gone or that became
    /// the active one. It also stops when the player made another one active.
    pub(super) fn keep_opened_profile(&mut self) {
        let view = self.service.view();
        if !self.service.is_ready() || !view.loaded {
            return;
        }
        let profile = |slug: &str| view.profiles.iter().find(|one| one.slug == slug);
        if let Some((game, slug)) = &self.mods.opened {
            let active = view.active(game.key());
            let picked = active.is_some() && active == self.mods.using.as_deref();
            if profile(slug).is_none() || active == Some(slug) || picked {
                self.mods.opened = None;
            }
        }
        if !self.service.editing() && !self.service.refreshing() {
            self.mods.using = None;
        }
        // The player can go somewhere else before the service answers.
        let here = self.tab == Tab::Mods;
        let Some((mods, again)) = self.mods.asked.take().filter(|_| here) else {
            return;
        };
        let found = (mods.profile.as_deref()).and_then(profile).filter(|one| {
            let game = mods.game.as_deref();
            game.is_none_or(|game| game == one.game)
        });
        if let Some(found) = found {
            let slug = found.slug.clone();
            if let Some(game) = Game::from_key(&found.game) {
                self.show_mods_of(game);
                self.mods.opened = Some((game, slug));
                self.keep_opened_profile();
            }
        } else if !again || self.service.refreshing() {
            // The profile can be newer than the last answer.
            if !again {
                self.service.refresh();
            }
            self.mods.asked = Some((mods, true));
        }
    }

    /// The line under the header while Mods shows another profile than the
    /// active one of its game. It names both, and goes to either of them.
    pub(super) fn opened_line(&mut self, ui: &mut egui::Ui) {
        let game = self.mods_game();
        let view = self.service.view();
        let Some((_, slug)) = &view.opened else {
            return;
        };
        let shown = quoted(view.profile_name(slug).unwrap_or(slug));
        let plays = match view.game(game.key()).filter(|line| line.active.is_some()) {
            Some(line) => format!(
                "The active profile for {} is {}.",
                game.name(),
                quoted(line.profile_words())
            ),
            None => format!("{} has no active profile.", game.name()),
        };
        let words = format!("You are looking at the profile {shown}. {plays}");
        let back = view.active(game.key()).is_some();
        let slug = slug.clone();
        let (mut use_it, mut leave) = (false, false);
        mods_list::slot(ui, |ui| {
            mods_list::bordered(ui, theme::SURFACE, theme::LINE, |ui| {
                mods_list::bar_line(ui, |ui| {
                    widgets::dot(ui, theme::INK_MUTED);
                    let label = widgets::text(&words, Text::Label, theme::INK);
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - OPENED_CONTROLS).max(0.0));
                        ui.add(egui::Label::new(label).truncate());
                    });
                    widgets::at_end(ui, egui::Align::Center, |ui| {
                        leave = back && widgets::text_button(ui, "Show active profile").clicked();
                        ui.add_space(theme::SPACE_2);
                        use_it = widgets::text_button(ui, "Set as active").clicked();
                    });
                });
            });
        });
        if use_it {
            self.use_profile(game, slug);
        } else if leave {
            self.mods.opened = None;
        }
    }

    /// Exports the profile `slug` to the `.kjkprofile` file `path`.
    pub(super) fn export_profile(&mut self, slug: &str, path: &Path) {
        self.service.query(
            Query::ProfileExport,
            json!({ "op": "profile_export", "profile": slug, "path": path }),
        );
    }

    /// Imports the `.kjkprofile` file `path` as a new profile for `game`.
    pub(super) fn import_profile(&mut self, game: Game, path: &Path) {
        self.service.apply_query(
            Query::ProfileImport,
            json!({ "game": game.key() }),
            vec![json!({ "cmd": "profile_import", "path": path })],
        );
    }

    /// Reads the answers of profile export and import requests.
    pub(super) fn profile_transfer_answers(&mut self) {
        let notices = [
            (
                Query::ProfileExport,
                profile_export_notice as fn(&serde_json::Value) -> String,
            ),
            (Query::ProfileImport, profile_import_notice),
        ];
        for (query, words) in notices {
            if let Some(answer) = self.service.take_answer(query) {
                self.notice = Some(match answer {
                    Ok(value) => Notice::Info(words(&value)),
                    Err(refusal) => Notice::Error(refusal.sentence()),
                });
            }
        }
    }

    /// Starts kjk from the Mods tab and always keeps the launcher open. A
    /// kjk that can start one game by itself starts `game`.
    fn play_from_mods(&mut self, ctx: &egui::Context, game: Game) {
        let direct = self.service.has("play_game").then_some(game);
        let args = game_args(&self.args, direct);
        self.start_game(ctx, args, Then::Stay);
    }

    /// Offers Undo for a deleted profile, once the service deleted it and
    /// while no other change is newer.
    pub(super) fn offer_undo(&mut self) {
        if let Some(Notice::Undo { made, .. }) = &self.notice {
            if self.service.view().rev > *made {
                self.notice = None;
            }
        }
        if self.service.editing() || !self.service.view().history_current() {
            return;
        }
        if let Some((words, before)) = self.mods.deleted.take() {
            let history = &self.service.view().history;
            if let Some(made) = activity::only_change_after(history, before) {
                self.notice = Some(Notice::Undo { words, made });
            }
        }
    }

    /// Shows the profile the player made, once the service lists it. It becomes
    /// the active one, unless Mods showed another one than the active one.
    pub(super) fn show_made(&mut self) {
        let Some(made) = &self.mods.made else {
            return;
        };
        if made.asked.elapsed() > MADE_WAIT {
            self.mods.made = None;
            return;
        }
        if self.service.editing() {
            return;
        }
        let game = made.game;
        let slug = (self.service.view().profiles_of(game.key()))
            .find(|p| !made.before.contains(&p.slug))
            .map(|p| p.slug.clone());
        let Some(slug) = slug else {
            return;
        };
        let only_shown = made.only_shown;
        self.mods.made = None;
        if only_shown {
            self.mods.opened = Some((game, slug));
        } else {
            self.mods.opened = None;
            self.service.use_profile(&slug);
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

    /// The version whose mod service the launcher wants, such as
    /// "kjk 0.25.0".
    pub(super) fn selected_title(&self) -> String {
        let target = self.service.target();
        target
            .map(|target| target.title.clone())
            .unwrap_or_default()
    }

    /// The selected kjk has no mod service, or one that this launcher
    /// cannot talk to.
    fn mods_unsupported(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, why: Unsupported) {
        let selected = self.selected_title();
        let newest_protocol = mod_link::PROTOCOLS.iter().max().copied().unwrap_or(0);
        let (title, lines): (&str, Vec<String>) = match why {
            Unsupported::NoService => (
                "The mod manager needs a newer kjk",
                vec![format!(
                    "The mod manager needs kjk {} or newer. You selected {selected}.",
                    mod_link::SERVICE_SINCE
                )],
            ),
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
        // Another kjk does not help a launcher that is too old.
        let old_kjk = !matches!(why, Unsupported::Protocol(p) if p > newest_protocol);
        self.other_kjk(ui, ctx, title, lines, old_kjk);
    }

    /// Says that the selected kjk cannot show this page, with the buttons
    /// that change the version. With `offer`, one of them switches to the
    /// newest kjk that has the mod manager.
    pub(super) fn other_kjk(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        title: &str,
        lines: Vec<String>,
        offer: bool,
    ) {
        // No second install starts during a job.
        let has = |tag: &str| self.installed.iter().any(|i| i.tag == tag);
        let newest = github::newest_since(
            &self.releases,
            self.config.prereleases,
            mod_link::SERVICE_SINCE,
        )
        .filter(|release| self.config.current.as_deref() != Some(&release.tag_name))
        .filter(|release| offer && (self.job.is_none() || has(&release.tag_name)))
        .cloned();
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
                versions = widgets::secondary_button(ui, "Show all versions").clicked();
            });
        });
        if let Some(release) = newest.filter(|_| switch) {
            if has(&release.tag_name) {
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

    /// What the launcher says about kjk running. When the service says which
    /// game kjk plays, it names the game and its profile, as section 6.8 of
    /// the plan asks. `game` is the game that Mods shows, and `None` takes the
    /// first game that kjk plays. The next start does not use the edits of a
    /// profile that is not the active one, so nothing is said about them then.
    pub(super) fn running_words(&self, game: Option<Game>) -> String {
        let view = self.service.view();
        let playing = (view.playing.iter())
            .filter_map(|line| Some((Game::from_key(&line.game)?, line.name.as_deref())))
            .find(|(played, _)| game.is_none_or(|game| game == *played));
        let (runs, next) = match playing {
            Some((game, name)) => {
                let with = name.map(|name| format!(" with {name}")).unwrap_or_default();
                let runs = format!("{} is running{with}.", game.name());
                (runs, format!("next time {} starts", game.name()))
            }
            None => (
                "kjk is running.".to_string(),
                "the next time kjk starts".to_string(),
            ),
        };
        if game.is_some() && view.opened.is_some() {
            return runs;
        }
        format!("{runs} Your edits apply {next}.")
    }

    /// The changes that others made while the launcher was closed, on an
    /// `AI_WASH` card on Play. Review changes opens Mods with the changes
    /// marked in the Activity panel, and Undo takes them back.
    pub(super) fn catch_up_card(&mut self, ui: &mut egui::Ui) {
        if self.catch_up.is_empty() {
            return;
        }
        let sentence = mod_view::catch_up_sentence(&self.catch_up);
        let undo = format!("Undo {}", count(self.catch_up.len(), "change"));
        let can_undo = self.service.can_undo();
        let (mut review, mut take_back) = (false, false);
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
                    widgets::at_end(ui, egui::Align::Center, |ui| {
                        review = widgets::compact_button(ui, "Review changes").clicked();
                        take_back = ui
                            .add_enabled_ui(can_undo, |ui| widgets::compact_button(ui, &undo))
                            .inner
                            .clicked();
                    });
                });
            });
        ui.add_space(theme::SPACE_4);
        if review {
            self.review_from_play();
        } else if take_back {
            self.undo_catch_up(self.service.view().active_slugs());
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
        self.catch_up_card(ui);
        widgets::section_label(ui, "Mods");
        ui.add_space(theme::SPACE_2);
        if installed.is_empty() {
            widgets::muted(
                ui,
                "Choose a game folder in Settings → Games to manage its mods.",
            );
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
    /// and its health. The menu checks the active profile, and ends with an
    /// item that opens Mods.
    fn game_line(&mut self, ui: &mut egui::Ui, game: Game) {
        let view = self.service.view();
        let line = view.game(game.key()).cloned().unwrap_or_default();
        let profiles: Vec<mod_view::Profile> = view.profiles_of(game.key()).cloned().collect();
        let mut picked = None;
        let mut manage = false;
        let size = egui::vec2(ui.available_width(), theme::GAME_LINE);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_3;
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(theme::GAME_NAME, theme::GAME_LINE),
                egui::Sense::hover(),
            );
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                game.name(),
                theme::font(Text::Label),
                theme::INK_FAINT,
            );
            if profiles.len() >= 2 {
                let pill = widgets::pill(ui, line.profile_words(), None, true);
                widgets::menu(
                    &pill,
                    |menu| menu.width(PROFILE_MENU),
                    |ui| {
                        widgets::section_label(ui, &format!("{} profiles", game.name()));
                        for profile in &profiles {
                            let row = menu_item(ui, &profile.name, "", profile.active, true);
                            if row.clicked() && !profile.active {
                                picked = Some(profile.slug.clone());
                            }
                        }
                        menu_line(ui);
                        manage = menu_item(ui, "Manage mods", "", false, true).clicked();
                    },
                );
            }
            match &line.health {
                Some(health) => widgets::health(ui, &health.parts()),
                None if line.damaged() => {
                    widgets::status(ui, Status::Error, "kjk cannot read this profile");
                }
                None => widgets::status(ui, Status::Muted, line.profile_words()),
            }
        });
        if let Some(slug) = picked {
            self.service.use_profile(&slug);
        }
        if manage {
            self.show_mods_of(game);
        }
    }

    /// The parts of the pill beside Play that names the problems, the
    /// warnings and the paused mods of the active profiles, in the words and
    /// colors of the games' lines, and each game's health for the tooltip.
    /// `None` when there are none.
    pub(super) fn issues(&self) -> Option<(Vec<Part>, String)> {
        if !self.service.is_ready() {
            return None;
        }
        let view = self.service.view();
        let parts = view.counts().parts();
        if parts.is_empty() {
            return None;
        }
        let lines: Vec<String> = [Game::K1, Game::Tsl]
            .into_iter()
            .filter_map(|game| {
                let health = view.game(game.key())?.health.as_ref()?;
                Some(format!("{}: {}", game.name(), health.words()))
            })
            .collect();
        Some((parts, lines.join("\n")))
    }

    /// Opens Mods with an active profile that the pill beside Play counts, of
    /// the game that Mods shows when that one has problems or warnings.
    pub(super) fn show_issues(&mut self) {
        let view = self.service.view();
        let counts = |game: &Game| {
            let health = view.game(game.key())?.health.as_ref()?;
            (!health.counts().parts().is_empty()).then_some(*game)
        };
        if let Some(game) = self.games_from_mods().iter().find_map(counts) {
            self.show_mods_of(game);
        }
    }

    /// The games that have mods, from the one that Mods shows.
    pub(super) fn games_from_mods(&self) -> [Game; 2] {
        match self.mods_game() {
            Game::Tsl => [Game::Tsl, Game::K1],
            _ => [Game::K1, Game::Tsl],
        }
    }
}

/// The arguments for kjk: the launcher's own `args`, and the game that kjk
/// starts at once.
fn game_args(args: &[String], game: Option<Game>) -> Vec<String> {
    let game = game.map(|game| ["--game".to_string(), game.key().to_string()]);
    args.iter()
        .cloned()
        .chain(game.into_iter().flatten())
        .collect()
}

/// The profile menu: the game's profiles with their mod counts, then what the
/// player can do with the profile that Mods shows, which is in `shown`. That
/// one has the check mark, and the active one has the word `Active`. The
/// items for one profile are disabled when Mods shows none, or one that kjk
/// cannot read.
fn profile_menu(
    ui: &mut egui::Ui,
    profiles: &[Profile],
    shown: &GameLine,
    locked: bool,
    can_export_import: bool,
) -> Option<ProfileAction> {
    let mut picked = None;
    for profile in profiles {
        let mut about = profile.mods.to_string();
        if profile.active {
            about.push_str(" · Active");
        }
        let checked = shown.active.as_ref() == Some(&profile.slug);
        if menu_item(ui, &profile.name, &about, checked, true).clicked() {
            picked = Some(ProfileAction::Use(profile.slug.clone()));
        }
    }
    menu_line(ui);
    let lock = if locked {
        "Unlock profile"
    } else {
        "Lock profile"
    };
    let needs_one = match shown.name {
        Some(_) => None,
        None => Some(NO_PROFILE),
    };
    let last = match profiles {
        [_] => Some("A game keeps at least one profile."),
        _ => None,
    };
    let mut items = vec![
        ("Profile history", ProfileAction::History, needs_one),
        ("New profile…", ProfileAction::New, None),
        ("Copy profile…", ProfileAction::Copy, needs_one),
        ("Rename profile…", ProfileAction::Rename, needs_one),
    ];
    if can_export_import {
        items.push(("Export profile…", ProfileAction::Export, needs_one));
        items.push(("Import profile…", ProfileAction::Import, None));
    }
    items.push((lock, ProfileAction::Lock(!locked), needs_one));
    items.push(("Delete profile", ProfileAction::Delete, needs_one.or(last)));
    for (words, action, why_not) in items {
        let mut item = menu_item(ui, words, "", false, why_not.is_none());
        if let Some(why) = why_not {
            item = item.tip(why);
        }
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
    let galley = widgets::galley(ui, name, Text::Heading, theme::INK_BRIGHT);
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
    widgets::name(&response, name);
    let response = if locked {
        response.tip("This profile is locked for a playthrough.")
    } else {
        response
    };
    widgets::focus_outline(ui, &response);
    response
}

/// The health status of the Mods header, such as "Ready · 2 warnings". A
/// click opens or closes the alert card.
fn health_status(ui: &mut egui::Ui, parts: &[Part]) -> egui::Response {
    let shown = ui.scope(|ui| widgets::health(ui, parts)).response;
    let response = ui
        .interact(
            shown.rect,
            ui.scope_id().with("health status"),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    widgets::focus_outline(ui, &response);
    widgets::name(&response, &joined(parts));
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

/// The notice shown after `profile_export` succeeds.
fn profile_export_notice(value: &serde_json::Value) -> String {
    let mods = value["mods"].as_u64().unwrap_or(0) as usize;
    let local = value["local_mods"].as_u64().unwrap_or(0) as usize;
    if local > 0 {
        format!(
            "Exported the profile with {}. The library does not have {} of them.",
            count(mods, "mod"),
            local
        )
    } else {
        format!("Exported the profile with {}.", count(mods, "mod"))
    }
}

/// The notice shown after `apply` runs `profile_import`. Per-command output
/// lives in `results[0]`.
fn profile_import_notice(value: &serde_json::Value) -> String {
    let item = value
        .get("results")
        .and_then(|results| results.get(0))
        .unwrap_or(value);
    let name = (item["name"].as_str()).map_or("the profile".to_string(), quoted);
    let matched = item["matched"].as_array().map_or(0, Vec::len);
    let missing = item["missing"].as_array().map_or(0, Vec::len);
    if missing > 0 {
        format!(
            "Imported {name} with {}. The library does not have {}, so kjk pauses {}.",
            count(matched, "mod"),
            count(missing, "other mod"),
            if missing == 1 { "it" } else { "them" }
        )
    } else {
        format!("Imported {name} with {}.", count(matched, "mod"))
    }
}

/// Whether the name of `path` ends in `.kjkprofile`.
pub(super) fn is_profile_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|end| end.eq_ignore_ascii_case(PROFILE_FILE))
}

/// The file that kjk exports a profile to, when the player chose `chosen`.
/// kjk writes only files that end in `.kjkprofile`, so a name without that
/// ending gets it. The launcher replaces a file only when the player already
/// agreed to that. The system's dialog asks about the exact name that the
/// player chose. Nothing asks about a name with an added ending, or about a
/// `typed` path.
pub(super) fn export_path(chosen: PathBuf, typed: bool) -> Result<PathBuf, String> {
    let ends = is_profile_file(&chosen);
    let mut name = chosen.file_name().unwrap_or_default().to_os_string();
    if !ends {
        name.push(format!(".{PROFILE_FILE}"));
    }
    let path = chosen.with_file_name(&name);
    let agreed = ends && !typed;
    if path.exists() && !agreed {
        let next = if typed {
            "Type another name."
        } else {
            "Export the profile again and choose another name."
        };
        let name = quoted(&name.to_string_lossy());
        return Err(format!("The file {name} already exists. {next}"));
    }
    Ok(path)
}

/// The name that Copy profile suggests for a copy of the profile `name`.
fn copy_name(name: &str) -> String {
    const COPY: &str = " copy";
    let kept: String = name.chars().take(NAME_MAX - COPY.len()).collect();
    format!("{}{COPY}", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exported_profile_always_gets_the_ending_of_a_profile_file() {
        let dir = std::env::temp_dir().join(format!("kjk-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("taken.kjkprofile"), "").unwrap();
        let taken = Some("taken.kjkprofile");
        let same = |name| (Some(name), Some(name));
        // Each name, with the file after the system's dialog and the file
        // after the player typed the path.
        let cases = [
            ("main", same("main.kjkprofile")),
            ("main.kjkprofile", same("main.kjkprofile")),
            ("main.KJKPROFILE", same("main.KJKPROFILE")),
            ("main 1.2", same("main 1.2.kjkprofile")),
            ("main.txt", same("main.txt.kjkprofile")),
            // Only the system's dialog asked about this file.
            ("taken.kjkprofile", (taken, None)),
            ("taken", (None, None)),
        ];
        for (chosen, (picked, typed)) in cases {
            for (is_typed, expected) in [(false, picked), (true, typed)] {
                let path = export_path(dir.join(chosen), is_typed).ok();
                let expected = expected.map(|name| dir.join(name));
                assert_eq!(path, expected, "{chosen}, typed: {is_typed}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_name_of_a_copy_is_never_longer_than_kjk_allows() {
        assert_eq!(copy_name("Restored"), "Restored copy");
        let long = copy_name(&"ä".repeat(NAME_MAX));
        assert_eq!(long.chars().count(), NAME_MAX);
        assert!(long.ends_with("ä copy"));
    }

    #[test]
    fn profile_transfer_notices_read_real_reply_shapes() {
        assert_eq!(
            profile_export_notice(&json!({ "mods": 2, "local_mods": 0 })),
            "Exported the profile with 2 mods."
        );
        assert_eq!(
            profile_export_notice(&json!({ "mods": 3, "local_mods": 1 })),
            "Exported the profile with 3 mods. The library does not have 1 of them."
        );
        let matched_only = json!({
            "rev": 4,
            "changed": true,
            "results": [{
                "name": "Restored",
                "matched": [{ "layer": "k1cp" }],
                "missing": []
            }]
        });
        assert_eq!(
            profile_import_notice(&matched_only),
            "Imported \"Restored\" with 1 mod."
        );
        let with_missing = json!({
            "rev": 5,
            "changed": true,
            "results": [{
                "name": "Shared",
                "matched": [{ "layer": "a" }, { "layer": "b" }],
                "missing": [{ "layer": "c", "local": true, "id": null, "version": null, "library": null }],
                "untrusted_metadata": { "untrusted": true, "name": "Shared" }
            }]
        });
        assert_eq!(
            profile_import_notice(&with_missing),
            "Imported \"Shared\" with 2 mods. The library does not have 1 other mod, so kjk pauses it."
        );
    }

    #[test]
    fn only_play_on_mods_names_the_game_for_kjk() {
        let args = vec!["--mute".to_string()];
        let cases: [(Option<Game>, &[&str]); 3] = [
            (None, &["--mute"]),
            (Some(Game::K1), &["--mute", "--game", "k1"]),
            (Some(Game::Tsl), &["--mute", "--game", "tsl"]),
        ];
        for (game, expected) in cases {
            assert_eq!(game_args(&args, game), expected, "{game:?}");
        }
    }
}
