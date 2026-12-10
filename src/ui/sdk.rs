//! The "Level editor" section of the Settings page: whether the selected
//! version has KJK-SDK's level editor, and the buttons to install it, remove
//! it and open the projects folder. The download runs as a job, like an
//! install of a version. The Play page's level editor button is here too.

use super::*;
use crate::sdk::{self as level, Offer};

/// What the Play page's level editor button does.
#[derive(Clone, Copy)]
pub(super) enum LevelEditor {
    Open,
    Install,
}

impl LevelEditor {
    pub(super) fn label(self) -> &'static str {
        match self {
            LevelEditor::Open => "Open the level editor",
            LevelEditor::Install => "Install the level editor",
        }
    }
}

impl Ready {
    /// The "Level editor" section, for the selected version.
    pub(super) fn sdk_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(current) = self.current().cloned() else {
            return;
        };
        widgets::section_label(ui, "Level editor");
        widgets::muted(
            ui,
            "The level editor changes an area of KOTOR or KOTOR II, or makes a new map from the games' rooms. It is an optional download for modders. It is a preview. Some of its tools are unfinished.",
        );
        let offer = level::offer(&current, &self.releases, self.config.prereleases);
        let (words, status) = self.sdk_words(&current, &offer);
        let idle = self.job.is_none();
        let (mut install, mut remove) = (false, false);
        widgets::hairline(ui);
        widgets::row(
            ui,
            |ui| {
                let title = release_menu::title(&current.tag);
                ui.label(widgets::text(title, Text::Heading, theme::INK));
                widgets::muted(ui, words);
                if matches!(offer, Offer::Download(..)) {
                    ui.add_space(theme::SPACE_2);
                    install = ui
                        .add_enabled_ui(idle, |ui| {
                            widgets::compact_button(ui, LevelEditor::Install.label())
                        })
                        .inner
                        .clicked();
                }
            },
            |ui| {
                if matches!(offer, Offer::Installed) {
                    remove = ui
                        .add_enabled_ui(idle, |ui| widgets::compact_button(ui, "Remove"))
                        .inner
                        .clicked();
                    ui.add_space(theme::SPACE_4);
                }
                if let Some((dot, word)) = status {
                    widgets::status(ui, dot, word);
                }
            },
        );
        widgets::hairline(ui);
        let projects = self.paths.projects();
        if current.sdk().is_some() || projects.as_ref().is_some_and(|dir| dir.is_dir()) {
            ui.add_space(theme::SPACE_2);
            widgets::muted(
                ui,
                "The level editor keeps your projects in the projects folder of the kjk folder. Removing the level editor or a version of kjk never deletes them. Backups of your saves do not include them.",
            );
            if let Some(projects) = projects {
                ui.add_space(theme::SPACE_1);
                if widgets::compact_button(ui, "Open the projects folder").clicked() {
                    launch::open_folder(&projects);
                }
            }
        }
        ui.add_space(theme::SPACE_6);
        if install {
            self.start_sdk_install(ctx, current.clone());
        }
        if remove {
            self.confirm = Some(Confirm::RemoveSdk(current.tag));
        }
    }

    /// The sentence under the version's title, and the status at the right
    /// end of its row.
    fn sdk_words(
        &self,
        current: &Installed,
        offer: &Offer,
    ) -> (String, Option<(Status, &'static str)>) {
        let not_available = Some((Status::Warn, "Not available"));
        let unknown = Some((Status::Warn, "Unknown"));
        match offer {
            Offer::Installed => {
                let taken = self.sdk_sizes.get(&current.dir).copied().unwrap_or(0);
                (
                    format!(
                        "The level editor is installed for this version. It takes {}.",
                        size(taken)
                    ),
                    Some((Status::Ok, "Installed")),
                )
            }
            Offer::Download(_, asset) => (
                format!(
                    "The level editor for this version is {}.",
                    level::download(asset)
                ),
                Some((Status::Warn, "Not installed")),
            ),
            Offer::None { newer: Some(newer) } => {
                let newer = release_menu::title(&newer.tag_name);
                (
                    format!(
                        "This version has no level editor for this computer. {newer} has one. Install {newer} on the Versions page, then install its level editor here."
                    ),
                    not_available,
                )
            }
            Offer::None { newer: None } => (
                "This version has no level editor for this computer. No newer release of kjk has one yet.".into(),
                not_available,
            ),
            Offer::Unlisted if self.checking.is_some() => (
                "The launcher is asking GitHub whether this version has a level editor.".into(),
                unknown,
            ),
            Offer::Unlisted if self.problem.is_some() => (
                "The launcher could not reach GitHub, so it cannot tell whether this version has a level editor. Check your internet connection, then press Check for updates now.".into(),
                unknown,
            ),
            Offer::Unlisted if self.checked_at.is_none() => (
                "The launcher has not asked GitHub for the level editor yet. Press Check for updates now.".into(),
                unknown,
            ),
            Offer::Unlisted => (
                "GitHub does not list this version, so the launcher cannot download its level editor.".into(),
                not_available,
            ),
            Offer::OwnBuild => (
                format!(
                    "{} This version is a build you added yourself.",
                    level::ONLY_RELEASES
                ),
                None,
            ),
        }
    }

    /// What the Play page's level editor button does for `current`, when
    /// there is a button. A player who never installed the level editor sees
    /// no button.
    pub(super) fn level_editor_button(&self, current: &Installed) -> Option<LevelEditor> {
        if current.sdk().is_some() {
            Some(LevelEditor::Open)
        } else if self.sdk_wanted(current) {
            Some(LevelEditor::Install)
        } else {
            None
        }
    }

    /// Whether the player wants the level editor and the launcher can
    /// download it for `version`.
    pub(super) fn sdk_wanted(&self, version: &Installed) -> bool {
        self.config.level_editor
            && matches!(
                level::offer(version, &self.releases, self.config.prereleases),
                Offer::Download(..)
            )
    }

    /// Starts the level editor of the selected version. The window stays
    /// open. The first start of a version takes a backup, which then shows
    /// in the Backups section.
    pub(super) fn open_level_editor(&mut self) {
        match launch::level_editor(&self.paths, &mut self.config) {
            Ok(_) => self.backups = backup::list(&self.paths),
            Err(e) => {
                self.notice = Some(Notice::Error(format!(
                    "The level editor could not start. {}",
                    level::sentence(&e)
                )));
            }
        }
    }

    /// Downloads and installs the level editor of `version` as a job.
    pub(super) fn start_sdk_install(&mut self, ctx: &egui::Context, version: Installed) {
        if self.job.is_some() {
            return;
        }
        let Some(release) = level::release_of(&version, &self.releases).cloned() else {
            return;
        };
        self.clear_error();
        let downloads = self.paths.downloads.clone();
        let title = format!(
            "Installing the level editor for {}",
            release_menu::title(&version.tag)
        );
        self.spawn_job(ctx, title, true, move |progress| Outcome::SdkInstalled {
            tag: version.tag.clone(),
            result: level::install(&version, &release, &downloads, progress),
        });
    }

    /// Takes the end of a level editor install.
    pub(super) fn sdk_finished(&mut self, tag: &str, result: Result<PathBuf, String>) {
        let installed = result.is_ok();
        self.notice = Some(match result {
            Ok(_) => Notice::Info(format!(
                "The level editor for {} is installed. The Play page has a button that opens it.",
                release_menu::title(tag)
            )),
            Err(e) if e == install::CANCELLED => Notice::Info(DOWNLOAD_CANCELLED.into()),
            Err(e) => Notice::Error(level::not_installed(tag, &e)),
        });
        if installed {
            self.config.level_editor = true;
            self.save();
        }
    }

    /// Removes the level editor of the version with `tag`, after the player
    /// said yes. The wish for the level editor ends with the last one.
    pub(super) fn remove_sdk(&mut self, tag: &str) {
        let version = self.installed.iter().find(|v| v.tag == tag).cloned();
        let removed = version.map_or(Ok(false), |version| level::remove(&version));
        self.notice = Some(match &removed {
            Ok(true) => Notice::Info(level::removed(tag)),
            Ok(false) => Notice::Info(level::nothing_to_remove(tag)),
            Err(e) => Notice::Error(format!(
                "The level editor for {} could not be removed. {}",
                release_menu::title(tag),
                level::sentence(e)
            )),
        });
        if removed == Ok(true) && !level::any_installed(&self.paths) {
            self.config.level_editor = false;
            self.save();
        }
    }
}
