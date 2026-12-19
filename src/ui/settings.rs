//! The Settings tab: a list of pages on the left (General, Games, Mods,
//! Saves, Versions and AI) and the open page beside it.

use super::*;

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
            scroll_area().id_salt(self.page.key()).show(ui, |ui| {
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
        for (value, label) in checks {
            changed |= widgets::checkbox(ui, value, label).changed();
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
            widgets::compact_button(ui, "Check for updates now")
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

    /// The mod service and the library folder.
    fn mods_page(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Mod service");
        self.service_line(ui);
        ui.add_space(theme::SPACE_6);
        widgets::section_label(ui, "Library folder");
        let Some(library) = self
            .paths
            .kjk_data
            .as_ref()
            .map(|kjk| kjk.join("mods").join("library"))
        else {
            widgets::muted(ui, "The launcher cannot find the kjk folder.");
            return;
        };
        let mut open = false;
        widgets::row(
            ui,
            |ui| {
                widgets::wrapped_mono(ui, &library.display().to_string(), theme::INK_MUTED);
                widgets::muted(ui, "kjk keeps the mods you add in this folder.");
            },
            |ui| {
                open = ui
                    .add_enabled_ui(library.is_dir(), |ui| widgets::compact_button(ui, "Open"))
                    .inner
                    .clicked();
            },
        );
        if open {
            launch::open_folder(&library);
        }
    }

    /// The save editor, the backups, and whether to back up before a new
    /// version starts.
    fn saves_page(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Save editor");
        let editor = self.current().and_then(Installed::editor).is_some();
        let mut open = false;
        widgets::hairline(ui);
        widgets::row(
            ui,
            |ui| {
                let words = if editor {
                    "Edit party, items and story flags in your saves."
                } else {
                    "The selected version of kjk has no save editor."
                };
                widgets::muted(ui, words);
            },
            |ui| {
                if editor {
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
        let backup = widgets::checkbox(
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
            widgets::list_line(ui, &starts, line, |ui| {
                let restore = ui.add_enabled_ui(idle, |ui| widgets::compact_button(ui, "Restore"));
                if restore.inner.clicked() {
                    self.confirm = Some(Confirm::Restore(path.clone()));
                }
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
            if widgets::compact_button(ui, "Open folder").clicked() {
                launch::open_folder(&self.paths.backups);
            }
        });
    }

    /// The "Folders" section: kjk's folder and the install folder.
    fn folders_section(&mut self, ui: &mut egui::Ui) {
        widgets::section_label(ui, "Folders");
        if let Some(dir) = self.paths.kjk_data.clone() {
            let idle = self.job.is_none();
            // KJK_HOME is the player's own choice of folder.
            let movable = idle && std::env::var_os("KJK_HOME").is_none();
            let default = config::default_kjk_folder().filter(|_| config::kjk_folder_moved());
            let (mut back, mut pick, mut typed) = (false, false, false);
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
                    (pick, typed) = folder_buttons(ui, "Move", movable);
                    if widgets::compact_button(ui, "Open").clicked() {
                        launch::open_folder(&dir);
                    }
                },
            );
            if pick {
                self.pick_kjk_folder();
            }
            if typed {
                self.type_folder(FolderFor::KjkFolder);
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
        widgets::section_label(ui, "Steam play time");
        widgets::muted(
            ui,
            "Steam can count the time you play kjk under KOTOR or KOTOR II. Open that game's Properties in Steam and paste this line into Launch options.",
        );
        let launcher = std::env::current_exe().unwrap_or_default();
        let line = crate::args::steam_line(&launcher);
        let mut copy = false;
        widgets::row(
            ui,
            |ui| widgets::wrapped_mono(ui, &line, theme::INK),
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
