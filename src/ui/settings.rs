//! The Settings tab: a list of pages on the left (General, Games, Mods,
//! Saves, Versions and AI) and the open page beside it.

use super::*;
use crate::kept::{Kept, Later};
use crate::service::{Answer, Query};
use serde_json::{json, Value};

/// The backups listed before "Show all".
const BACKUPS_SHOWN: usize = 5;

/// The pages of Settings, in the order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    General,
    Games,
    Mods,
    Saves,
    Versions,
    Ai,
}

impl Page {
    const ALL: [Page; 6] = [
        Page::General,
        Page::Games,
        Page::Mods,
        Page::Saves,
        Page::Versions,
        Page::Ai,
    ];

    fn name(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Games => "Games",
            Page::Mods => "Mods",
            Page::Saves => "Saves",
            Page::Versions => "Versions",
            Page::Ai => "AI",
        }
    }

    /// The page's name in the launcher's settings and in
    /// `KJK_LAUNCHER_PAGE`, such as `versions`.
    pub(super) fn key(self) -> String {
        self.name().to_ascii_lowercase()
    }

    fn from_key(key: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|page| page.key() == key)
    }

    /// The page Settings opens on: the one `KJK_LAUNCHER_PAGE` names, the
    /// Versions page for `KJK_LAUNCHER_TAB=versions`, or the page the player
    /// used last.
    pub(super) fn from_env(config: &Config) -> Page {
        let named = shot::page().or_else(|| shot::tab().filter(|tab| tab == "versions"));
        named
            .or_else(|| config.settings_page.clone())
            .and_then(|key| Page::from_key(&key))
            .unwrap_or(Page::General)
    }
}

impl Ready {
    /// The title, the list of pages, and the open page, which scrolls by
    /// itself.
    pub(super) fn settings_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        widgets::page_title(ui, "Settings");
        let body = ui.available_rect_before_wrap();
        let nav =
            egui::Rect::from_min_size(body.min, egui::vec2(theme::SETTINGS_NAV, body.height()));
        ui.painter().vline(
            nav.right() - theme::HAIRLINE / 2.0,
            nav.y_range(),
            egui::Stroke::new(theme::HAIRLINE, theme::LINE),
        );
        let mut chosen = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(nav), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for page in Page::ALL {
                if widgets::nav_row(ui, page.name(), self.page == page).clicked() {
                    chosen = Some(page);
                }
            }
        });
        if let Some(page) = chosen {
            self.open_page(page);
        }
        let pane = egui::Rect::from_min_max(
            egui::pos2(nav.right() + theme::SPACE_6, body.top()),
            body.max,
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
            let scroll = self.pending_scroll_delta;
            scroll_area().id_salt(self.page.key()).show(ui, |ui| {
                nav::apply_scroll(ui, scroll);
                self.progress(ui);
                match self.page {
                    Page::General => self.general_page(ui, ctx),
                    Page::Games => self.games_page(ui),
                    Page::Mods => self.mods_page(ui),
                    Page::Saves => self.saves_page(ui),
                    Page::Versions => self.versions_page(ui, ctx),
                    Page::Ai => self.ai_page(ui),
                }
            });
        });
        ui.allocate_rect(body, egui::Sense::hover());
    }

    /// Updates, the new lighting, Startup, the folders, Steam play time and
    /// the launcher's own version.
    fn general_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut changed = false;
        widgets::section_label(ui, "Updates");
        let checks = [
            (
                &mut self.config.check_on_start,
                "Check for updates when the launcher opens",
            ),
            (&mut self.config.prereleases, "Show pre-releases"),
            (&mut self.config.pinned, "Never show update notices"),
        ];
        for (idx, (value, label)) in checks.into_iter().enumerate() {
            let resp = widgets::checkbox(ui, value, label);
            if idx == 0 {
                nav::register(ui, &resp, nav::Role::Landing, false);
            }
            changed |= resp.changed();
        }
        if let Some(skipped) = self.config.skipped.clone() {
            widgets::line(ui, |ui| {
                widgets::muted(
                    ui,
                    format!("You skipped version {}.", release_menu::number(&skipped)),
                );
                if widgets::compact_button(ui, "Undo").clicked() {
                    self.config.skipped = None;
                    changed = true;
                }
            });
        }
        ui.add_space(theme::SPACE_1);
        let check = ui.add_enabled_ui(self.checking.is_none(), |ui| {
            widgets::compact_button(ui, "Check for updates")
        });
        if check.inner.clicked() {
            self.not_now = false;
            self.check(ctx);
        }
        ui.add_space(theme::SPACE_6);

        self.lighting_section(ui, ctx);

        widgets::section_label(ui, "Startup");
        let startup = [
            (
                &mut self.config.skip_splash,
                "Skip the splash screen when kjk starts",
            ),
            (
                &mut self.config.keep_open_after_play,
                "Keep launcher open after Play",
            ),
        ];
        for (value, label) in startup {
            changed |= widgets::checkbox(ui, value, label).changed();
        }
        ui.add_space(theme::SPACE_6);
        self.interface_section(ui, ctx, &mut changed);
        if changed {
            self.not_now = false;
            self.save();
        }
        ui.add_space(theme::SPACE_6);

        self.folders_section(ui);
        ui.add_space(theme::SPACE_6);
        self.steam_section(ui);
        ui.add_space(theme::SPACE_6);
        widgets::muted(
            ui,
            format!(
                "This is launcher {}. It installs the releases of github.com/{}.",
                env!("CARGO_PKG_VERSION"),
                crate::config::REPO
            ),
        );
    }

    /// A row for each game, with its folder and its status.
    fn games_page(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Games");
        let report = match &self.games {
            Games::Known(_, report) => report.clone(),
            _ => None,
        };
        if self.game_rows_wait(ui, report.as_ref()) {
            return;
        }
        if let Some(report) = report {
            self.game_rows(ui, &report);
        }
    }

    /// The mod service, the library folder with Change, Keep downloads,
    /// and the way to the unused mods of the library. A kjk without the
    /// `folders` request shows only the library folder.
    fn mods_page(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Mod service");
        self.service_line(ui);
        ui.add_space(theme::SPACE_6);
        widgets::section_label(ui, "Library folder");
        let folders = self.mod_folders();
        let library = match &folders {
            Some(folders) => Some(folders.library.clone()),
            None => (self.paths.kjk_data.as_ref()).map(|kjk| kjk.join("mods").join("library")),
        };
        let Some(library) = library else {
            widgets::muted(ui, "The launcher cannot find the kjk folder.");
            return;
        };
        let moving = matches!(self.mods.folders.asked, Some(FolderChange::Move(_)));
        let changing = self.mods.folders.changing();
        let running = self.game_running();
        // The service looks at the folder outside this thread. Until it
        // answers, the folder counts as missing. Only for an older kjk, which
        // does not say it, the launcher looks by itself.
        let exists = (folders.as_ref())
            .and_then(|folders| folders.library_exists)
            .or_else(|| self.service.has("library_missing").then_some(false));
        let there = exists.unwrap_or_else(|| {
            let look = |library: &PathBuf| folders::is_there(library);
            let known = &mut self.looked.library;
            let there = known.on_visit(ui.ctx(), library.clone(), self.visit, look);
            there.is_some_and(|there| *there)
        });
        let missing = (folders.as_ref()).and_then(|folders| {
            let profiles = &self.service.view().profiles;
            missing_words(folders, profiles.iter().any(|profile| profile.mods > 0))
        });
        let (mut open, mut asked) = (false, None);
        let (typed, gamescope) = (self.types_paths(), self.gamescope);
        widgets::row(
            ui,
            |ui| {
                widgets::wrapped_mono(ui, &library.display().to_string(), theme::INK_MUTED);
                widgets::muted(ui, "kjk keeps the mods you add in this folder.");
            },
            |ui| {
                if !gamescope {
                    open = ui
                        .add_enabled_ui(there, |ui| widgets::compact_button(ui, "Open"))
                        .inner
                        .clicked();
                }
                if folders.is_some() {
                    let why = if running {
                        "kjk cannot move the library while the game runs."
                    } else {
                        "kjk is changing the folders now."
                    };
                    let shown = folder_buttons(ui, "Change", !changing && !running, typed);
                    shown.response.tip_disabled(why);
                    asked = shown.inner;
                }
            },
        );
        if let Some(progress) = self.service.progress_of(Query::Folders).filter(|_| moving) {
            let words = match progress.stage.as_str() {
                "check" => "kjk is checking the copies",
                _ => "kjk is copying the library",
            };
            widgets::muted(
                ui,
                format!(
                    "{words}. {} of {}.",
                    progress.done,
                    mod_view::count(progress.total as usize, "file")
                ),
            );
            widgets::progress(ui, progress.done as f32 / progress.total.max(1) as f32);
        } else if moving {
            widgets::muted(ui, "kjk is moving the library.");
        } else if let Some(words) = missing {
            widgets::status(ui, Status::Error, words);
        }
        if let Some((status, words)) = &self.mods.folders.result {
            widgets::status(ui, *status, words);
        }
        if open {
            launch::open_folder(&library);
        }
        if let Some(ask) = asked {
            self.ask_folder(ui.ctx(), PathFor::Library, ask);
        }
        let Some(folders) = folders else {
            return;
        };
        ui.add_space(theme::SPACE_6);
        widgets::section_label(ui, "Downloads");
        let mut keep = match self.mods.folders.asked {
            Some(FolderChange::Keep(keep)) => keep,
            _ => folders.keep_downloads,
        };
        let toggle = ui.add_enabled_ui(!changing, |ui| {
            widgets::checkbox(ui, &mut keep, "Keep downloads")
        });
        if toggle.inner.changed() {
            self.mods.folders.asked = Some(FolderChange::Keep(keep));
            self.mods.folders.result = None;
            let request = json!({ "op": "folders", "keep_downloads": keep });
            self.service.query(Query::Folders, request);
        }
        widgets::muted(
            ui,
            "When this is on, kjk puts a copy of each zip and 7z archive that you add into this folder.",
        );
        let downloads = folders.downloads.display().to_string();
        widgets::wrapped_mono(ui, &downloads, theme::INK_MUTED);
        ui.add_space(theme::SPACE_6);
        widgets::section_label(ui, "Unused mods");
        widgets::muted(
            ui,
            "The library keeps every mod that you added, including the mods that no profile uses.",
        );
        ui.add_space(theme::SPACE_1);
        if widgets::compact_button(ui, "Clean up unused library mods").clicked() {
            self.mods.library.unused = true;
            self.open_pane(panes::Pane::Library);
        }
    }

    /// The mods folders as the service says them: from its `state`
    /// messages, or from a `folders` request that the page sends once.
    /// `None` while the service cannot say them.
    fn mod_folders(&mut self) -> Option<mod_view::Folders> {
        if !self.service.is_ready() || !self.service.has("folders") {
            return None;
        }
        let view = self.service.view();
        let known = (view.live.as_ref().map(|live| live.folders.clone()))
            .or_else(|| self.mods.folders.read.clone());
        if known.is_none() && self.mods.folders.wants_read() {
            self.mods.folders.asked = Some(FolderChange::Read);
            self.service
                .query(Query::Folders, json!({ "op": "folders" }));
        }
        known
    }

    /// Asks kjk to move the library to `folder`. `without_files` moves it
    /// although the files of the profiles' mods are missing.
    pub(super) fn move_library_to(&mut self, folder: PathBuf, without_files: bool) {
        let mut request = json!({ "op": "folders", "library": folder });
        if without_files {
            request["without_old_files"] = json!(true);
        }
        self.mods.folders.asked = Some(FolderChange::Move(folder));
        self.mods.folders.result = None;
        self.service.query(Query::Folders, request);
    }

    /// Reads the service's answer about the mods folders. When kjk did not
    /// move the library because its files are missing, a question asks
    /// whether to go on without them.
    pub(super) fn folders_answer(&mut self) {
        let Some(answer) = self.service.take_answer(Query::Folders) else {
            return;
        };
        if let Some(to) = self.mods.folders.answered(answer) {
            let from = self.mod_folders().unwrap_or_default().library;
            self.confirm = Some(Confirm::MoveMissingLibrary { from, to });
        }
    }

    /// The save editor, the backups, and whether to back up before a new
    /// version starts.
    fn saves_page(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Save editor");
        let dir = self.current().map(|current| current.dir.clone());
        // Nothing shows until the launcher looked for it.
        let editor = dir.and_then(|dir| {
            let look = |dir: &PathBuf| {
                folders::not_while_drawing();
                install::editor_exe(dir).is_some()
            };
            let known = &mut self.looked.editor;
            known.on_visit(ui.ctx(), dir, self.visit, look).copied()
        });
        let mut open = false;
        let gamescope = self.gamescope;
        widgets::hairline(ui);
        widgets::row(
            ui,
            |ui| {
                let words = match editor {
                    Some(true) if gamescope => "The save editor has a window of its own, which Steam Deck Game Mode does not show. Open the editor in Desktop Mode.",
                    Some(true) => "Edit party, items and story flags in your saves.",
                    Some(false) => "The selected version of kjk has no save editor.",
                    None => "",
                };
                widgets::muted(ui, words);
            },
            |ui| {
                if editor == Some(true) && !gamescope {
                    open = widgets::compact_button(ui, "Open editor").clicked();
                }
            },
        );
        widgets::hairline(ui);
        if open {
            if let Err(e) = launch::save_editor(&self.paths, &self.config) {
                self.notice = Some(Notice::Error(e));
            }
        }
        ui.add_space(theme::SPACE_6);
        self.backups_section(ui);
        ui.add_space(theme::SPACE_4);
        let backup = widgets::switch(
            ui,
            &mut self.config.backup_before_new_version,
            "Back up the saves before a version starts for the first time",
        );
        if backup.changed() {
            self.save();
        }
    }

    /// The "Backups" section: a line per backup, newest first, the five
    /// newest unless all are shown, and the buttons to back up and to open
    /// the folder.
    fn backups_section(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Backups");
        widgets::muted(
            ui,
            "The launcher backs up the saves and the settings before a version starts for the first time.",
        );
        ui.add_space(theme::SPACE_2);
        let shown = if self.show_all_backups {
            self.backups.len()
        } else {
            BACKUPS_SHOWN
        };
        let words: Vec<(PathBuf, [String; 3])> = self
            .backups
            .iter()
            .take(shown)
            .map(|b| {
                let (when, why) = backup::describe(&b.name);
                (b.path.clone(), [when, why, size(b.size)])
            })
            .collect();
        let cells: Vec<Vec<widgets::Cell>> = words
            .iter()
            .map(|(_, line)| {
                line.iter()
                    .enumerate()
                    .map(|(column, words)| match column {
                        0 => widgets::Cell::new(words, Text::Body, theme::INK),
                        _ => widgets::Cell::new(words, Text::Body, theme::INK_MUTED),
                    })
                    .collect()
            })
            .collect();
        let starts = widgets::columns(ui, &cells);
        // Backups and restores wait while a job moves or installs files.
        let idle = self.job.is_none();
        for ((path, _), line) in words.iter().zip(&cells) {
            widgets::hairline(ui);
            ui.push_id(("backup", path), |ui| {
                widgets::list_line(ui, &starts, line, |ui| {
                    let restore =
                        ui.add_enabled_ui(idle, |ui| widgets::compact_button(ui, "Restore"));
                    if restore.inner.clicked() {
                        self.confirm = Some(Confirm::Restore(path.clone()));
                    }
                });
            });
        }
        if !words.is_empty() {
            widgets::hairline(ui);
        }
        if self.backups.len() > BACKUPS_SHOWN && !self.show_all_backups {
            ui.add_space(theme::SPACE_1);
            if widgets::text_button(ui, "Show all").clicked() {
                self.show_all_backups = true;
            }
        }
        ui.add_space(theme::SPACE_2);
        widgets::line(ui, |ui| {
            let back_up = ui.add_enabled_ui(idle, |ui| widgets::compact_button(ui, "Back up now"));
            if back_up.inner.clicked() {
                self.notice = Some(match backup::create(&self.paths, "manual") {
                    Ok(Some(_)) => Notice::Info("The saves and the settings are backed up.".into()),
                    Ok(None) => Notice::Info("kjk has no saves or settings yet.".into()),
                    Err(e) => Notice::Error(e),
                });
                self.backups = backup::list(&self.paths);
            }
            if !self.gamescope && widgets::compact_button(ui, "Open folder").clicked() {
                launch::open_folder(&self.paths.backups);
            }
        });
    }

    /// The "Controller and Couch Mode" section.
    fn interface_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, changed: &mut bool) {
        widgets::section_label(ui, "Controller and Couch Mode");
        widgets::muted(
            ui,
            "Couch Mode opens fullscreen with larger text and controller prompts for Steam Deck Game Mode, Steam Big Picture, or a living-room TV. Controllers always work in desktop windows too.",
        );
        ui.add_space(theme::SPACE_2);
        ui.horizontal_wrapped(|ui| {
            for mode in crate::couch::CouchMode::ALL {
                let selected = self.config.couch_mode == mode;
                if widgets::choice_button(ui, mode.label(), selected).clicked() && !selected {
                    self.config.couch_mode = mode;
                    *changed = true;
                    self.apply_couch_mode(ctx);
                }
            }
        });
        if self.cli_couch.is_some() || crate::couch::env_override().is_some() {
            widgets::muted(
                ui,
                "A command-line flag or KJK_LAUNCHER_COUCH is overriding Couch Mode for this run.",
            );
        }
        ui.add_space(theme::SPACE_2);
        let pad_status = if let Some((kind, name)) = &self.connected_pad {
            format!("Controller connected: {name} ({}).", kind.display_name())
        } else if let Some(kind) = self.shot.pad_kind() {
            format!("Emulated controller active ({}).", kind.display_name())
        } else {
            "No controller detected yet. Connect any Xbox, PlayStation, Nintendo or Steam Deck controller to navigate with it.".to_string()
        };
        widgets::muted(ui, pad_status);
    }

    /// The "Folders" section: kjk's folder and the install folder.
    fn folders_section(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Folders");
        if let Some(dir) = self.paths.kjk_data.clone() {
            let idle = self.job.is_none();
            // KJK_HOME is the player's own choice of folder.
            let movable = idle && std::env::var_os("KJK_HOME").is_none();
            let look = |_: &()| {
                folders::not_while_drawing();
                config::default_kjk_folder().filter(|_| config::kjk_folder_moved())
            };
            let known = &mut self.looked.default_folder;
            let default = known.on_visit(ui.ctx(), (), self.visit, look);
            let default = default.cloned().flatten();
            let (mut back, mut asked) = (false, None);
            let (typed, gamescope) = (self.types_paths(), self.gamescope);
            widgets::hairline(ui);
            widgets::row(
                ui,
                |ui| {
                    ui.label(widgets::text("kjk folder", Text::Heading, theme::INK));
                    widgets::wrapped_mono(ui, &dir.display().to_string(), theme::INK_MUTED);
                    widgets::muted(
                        ui,
                        "Saves, settings, logs, backups and installed versions are in this folder.",
                    );
                    if default.is_some() {
                        widgets::muted(
                            ui,
                            "kjk versions before 0.19.2 still write their logs in the default folder.",
                        );
                        ui.add_space(theme::SPACE_1);
                        back = ui
                            .add_enabled_ui(movable, |ui| {
                                widgets::compact_button(ui, "Use the default folder")
                            })
                            .inner
                            .clicked();
                    }
                },
                |ui| {
                    if !gamescope && widgets::compact_button(ui, "Open").clicked() {
                        launch::open_folder(&dir);
                    }
                    asked = folder_buttons(ui, "Move", movable, typed).inner;
                },
            );
            if let Some(ask) = asked {
                self.ask_folder(ui.ctx(), PathFor::KjkFolder, ask);
            }
            if let Some(default) = default.filter(|_| back) {
                self.confirm = Some(Confirm::MoveKjk(default));
            }
        }
        widgets::hairline(ui);
        self.install_folder(ui);
        widgets::hairline(ui);
    }

    /// The "Steam play time" section: the line for Steam's launch options.
    fn steam_section(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Steam and Steam Deck");
        widgets::muted(
            ui,
            "On Steam Deck or Steam Big Picture, add this launcher as a non-Steam game and keep Steam's default Gamepad controller layout. The launcher opens in Couch Mode with native controller controls and stays open in the background while kjk runs.",
        );
        ui.add_space(theme::SPACE_2);
        widgets::muted(
            ui,
            "Steam can also count the time you play kjk under KOTOR or KOTOR II. Open that game's Properties in Steam and paste this line into Launch options.",
        );
        let line = self.looked.steam_line.get((), |()| {
            let launcher = crate::this_launcher::path().or_else(|| std::env::current_exe().ok());
            crate::args::steam_line(&launcher.unwrap_or_default())
        });
        let mut copy = false;
        widgets::row(
            ui,
            |ui| widgets::wrapped_mono(ui, line, theme::INK),
            |ui| copy = widgets::compact_button(ui, "Copy").clicked(),
        );
        if copy {
            ui.ctx().copy_text(line.clone());
        }
        widgets::muted(
            ui,
            "Steam then starts kjk through this launcher when you press Play on that game.",
        );
    }
}

/// What the pages of Settings looked for on the disk. They look once for
/// each visit, and not on each frame.
#[derive(Default)]
pub(super) struct Looked {
    /// Whether the library folder exists.
    pub(super) library: Later<(PathBuf, u64), bool>,
    /// Whether the selected version has a save editor.
    editor: Later<(PathBuf, u64), bool>,
    /// The instructions for AIs of the selected version.
    pub(super) skill: Later<(PathBuf, u64), Option<PathBuf>>,
    /// The default kjk folder, when the player moved kjk's folder.
    default_folder: Later<((), u64), Option<PathBuf>>,
    /// The line for Steam's launch options. It names the launcher's own
    /// program, which stays the same while the launcher runs.
    pub(super) steam_line: Kept<(), String>,
    /// The programs of the player's own builds that are gone.
    pub(super) own_gone: Later<(Vec<PathBuf>, u64), HashSet<PathBuf>>,
    /// The folder that is the wanted one of other folders, when a link in a
    /// name leads to it.
    pub(super) same: Later<(PathBuf, Vec<PathBuf>), Option<PathBuf>>,
}

/// What the Mods page of Settings knows about the mods folders.
#[derive(Default)]
pub(super) struct FoldersPage {
    /// The folders from the last answer to a `folders` request.
    read: Option<mod_view::Folders>,
    /// What the page asked the service, until it answers.
    asked: Option<FolderChange>,
    /// Whether the service could not say the folders. The page does not ask
    /// again until the service starts again.
    unknown: bool,
    /// The sentence about the last move, or about why kjk refused a change.
    result: Option<(Status, String)>,
    /// How many times the service had started when it said this.
    starts: usize,
}

impl FoldersPage {
    /// Forgets what an earlier run of the service said, once the service
    /// started again. `starts` counts its starts.
    pub(super) fn follow(&mut self, starts: usize) {
        if self.starts != starts {
            self.starts = starts;
            self.read = None;
            self.unknown = false;
        }
    }

    /// Forgets the last move, because kjk uses another folder now.
    pub(super) fn forget_move(&mut self) {
        self.result = None;
    }

    /// Whether the page asks the service for the folders now.
    fn wants_read(&self) -> bool {
        self.read.is_none() && self.asked.is_none() && !self.unknown
    }

    /// Whether kjk is changing the folders now. No other change can start.
    fn changing(&self) -> bool {
        !matches!(self.asked, None | Some(FolderChange::Read))
    }

    /// Takes the service's answer to what the page asked. Answers the new
    /// library folder when kjk refused the move because the files of the
    /// mods are missing.
    fn answered(&mut self, answer: Answer) -> Option<PathBuf> {
        let asked = self.asked.take();
        match (answer, asked) {
            (Err(refusal), Some(FolderChange::Move(to))) if refusal.library_missing() => {
                return Some(to);
            }
            (Ok(value), asked) => {
                self.read = serde_json::from_value(value.clone()).ok();
                self.unknown = self.read.is_none();
                if matches!(asked, Some(FolderChange::Move(_))) {
                    self.result = Some((Status::Ok, moved_words(&value)));
                }
            }
            // The page asks again once the service runs again.
            (Err(refusal), Some(FolderChange::Read)) if refusal.stopped() => {}
            (Err(refusal), asked) => {
                self.unknown |= asked == Some(FolderChange::Read);
                self.result = Some((Status::Error, refusal.sentence()));
            }
        }
        None
    }
}

/// A `folders` request of the Settings page.
#[derive(Clone, Debug, PartialEq)]
enum FolderChange {
    Read,
    /// Moves the library to this folder.
    Move(PathBuf),
    /// Turns Keep downloads on or off.
    Keep(bool),
}

/// What the page says while kjk cannot find the library folder. `mods` is
/// whether a profile has mods. A player without mods who never moved the
/// library has no library folder yet, and then nothing is missing.
fn missing_words(folders: &mod_view::Folders, mods: bool) -> Option<&'static str> {
    if folders.library_exists != Some(false) {
        return None;
    }
    if mods {
        Some("kjk cannot find this folder, so the mods in your profiles are missing their files. If the folder is on another disk, connect the disk.")
    } else if folders.library != folders.default_library {
        Some("kjk cannot find this folder. If the folder is on another disk, connect the disk.")
    } else {
        None
    }
}

/// The sentences about a finished library move, from the `moved` field of
/// the service's answer.
fn moved_words(answer: &Value) -> String {
    let moved = &answer["moved"];
    if moved.is_null() {
        return "The library is already in that folder.".into();
    }
    let files = moved["files"].as_u64().unwrap_or(0);
    if files == 0 {
        return "kjk uses the new folder now. There were no files to move.".into();
    }
    let bytes = moved["bytes"].as_u64().unwrap_or(0);
    let mut words = format!(
        "kjk moved {} ({}) to the new folder.",
        mod_view::count(files as usize, "file"),
        size(bytes)
    );
    let left = moved["left_behind"].as_u64().unwrap_or(0);
    if left > 0 {
        let from = moved["from"].as_str().unwrap_or_default();
        words.push_str(&format!(
            " kjk could not delete {} in {from}. You can delete what is left there yourself.",
            mod_view::count(left as usize, "old file")
        ));
    }
    words
}

#[cfg(test)]
mod tests {
    use super::{missing_words, moved_words, FolderChange, FoldersPage};
    use crate::service::{view::Folders, Refusal, STOPPED};
    use serde_json::json;

    #[test]
    fn the_page_asks_for_the_folders_only_once_when_the_read_fails() {
        let cases = [
            (
                Err(Refusal::new("IO", "kjk cannot read folders.json.")),
                false,
            ),
            (Ok(json!("no folders")), false),
            (
                Err(Refusal::new(STOPPED, "The mod service is not running.")),
                true,
            ),
        ];
        for (answer, asks_again) in cases {
            let case = format!("{answer:?}");
            let mut page = FoldersPage::default();
            assert!(page.wants_read(), "{case}");
            page.asked = Some(FolderChange::Read);
            assert!(!page.wants_read(), "{case}");
            page.answered(answer);
            assert_eq!(page.wants_read(), asks_again, "{case}");
            page.follow(1);
            assert!(page.wants_read(), "{case}");
        }
    }

    #[test]
    fn a_folder_change_is_out_only_until_its_answer() {
        for (asked, changing) in [
            (FolderChange::Read, false),
            (FolderChange::Move("/new".into()), true),
            (FolderChange::Keep(true), true),
        ] {
            let case = format!("{asked:?}");
            let mut page = FoldersPage {
                asked: Some(asked),
                ..FoldersPage::default()
            };
            assert_eq!(page.changing(), changing, "{case}");
            page.answered(Err(Refusal::new("BUSY", "kjk runs now")));
            assert!(!page.changing(), "{case}");
        }
    }

    #[test]
    fn only_a_move_without_its_files_asks_to_go_on() {
        let to = || FolderChange::Move("/new".into());
        for (asked, code, asks) in [
            (to(), "LIBRARY_MISSING", true),
            (to(), "BUSY", false),
            (FolderChange::Keep(true), "LIBRARY_MISSING", false),
        ] {
            let case = format!("{asked:?} {code}");
            let mut page = FoldersPage {
                asked: Some(asked),
                ..FoldersPage::default()
            };
            let folder = page.answered(Err(Refusal::new(code, "kjk did not do it")));
            assert_eq!(folder, asks.then(|| "/new".into()), "{case}");
            // The question says it, or the line below the folder does.
            assert_eq!(page.result.is_none(), asks, "{case}");
        }
    }

    #[test]
    fn the_page_says_when_the_library_folder_is_missing() {
        let mods = "kjk cannot find this folder, so the mods in your profiles are missing their files. If the folder is on another disk, connect the disk.";
        let folder =
            "kjk cannot find this folder. If the folder is on another disk, connect the disk.";
        for (library, exists, has_mods, expected) in [
            ("/disk", Some(false), true, Some(mods)),
            ("/kjk", Some(false), true, Some(mods)),
            ("/disk", Some(false), false, Some(folder)),
            // A player who never added a mod.
            ("/kjk", Some(false), false, None),
            ("/disk", Some(true), true, None),
            // An older kjk does not say it.
            ("/disk", None, true, None),
        ] {
            let folders = Folders {
                library: library.into(),
                library_exists: exists,
                default_library: "/kjk".into(),
                ..Folders::default()
            };
            assert_eq!(
                missing_words(&folders, has_mods),
                expected,
                "{library} {exists:?} {has_mods}"
            );
        }
    }

    #[test]
    fn a_library_move_says_what_moved_and_what_stayed() {
        let cases = [
            (
                json!({ "files": 42, "bytes": 183_500_800, "left_behind": 0, "from": "/old" }),
                "kjk moved 42 files (184 MB) to the new folder.",
            ),
            (
                json!({ "files": 1, "bytes": 2_000, "left_behind": 1, "from": "/old" }),
                "kjk moved 1 file (2 KB) to the new folder. kjk could not delete 1 old file in /old. You can delete what is left there yourself.",
            ),
            (
                json!({ "files": 0, "bytes": 0, "left_behind": 0, "from": "/old" }),
                "kjk uses the new folder now. There were no files to move.",
            ),
            (json!(null), "The library is already in that folder."),
        ];
        for (moved, expected) in cases {
            assert_eq!(moved_words(&json!({ "moved": moved })), expected);
        }
    }
}
