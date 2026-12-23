//! kjk Studio in the window: whether the selected version has it, installing
//! and removing it, and its lines on the Versions page of Settings.
//! `crate::studio` does the work on the disk.

use super::*;
use crate::install::CANCELLED;
use crate::kept::Later;
use crate::studio::{self, Found, Known, Offer};

/// What the window knows of kjk Studio on the disk.
#[derive(Default)]
pub(super) struct StudioView {
    /// The kjk Studio of each installed version that has one, by the
    /// version's folder.
    installed: HashMap<PathBuf, Found>,
    /// The kjk Studio beside a build that the player added. The build can be
    /// on a slow drive, so another thread looks.
    beside: Later<(PathBuf, u64), Option<Found>>,
}

/// What the launcher can do about kjk Studio for the selected version.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum State {
    /// The version has it.
    Installed(Found),
    /// The launcher can download it. It has this many bytes, or 0 when
    /// GitHub does not say it.
    Download(u64),
    /// There is none, for the reason in this sentence.
    None(String),
}

impl StudioView {
    /// Looks at the installed versions again.
    pub(super) fn refresh(&mut self, versions: &[Installed]) {
        self.installed = (versions.iter())
            .filter_map(|version| Some((version.dir.clone(), studio::find(version)?)))
            .collect();
    }

    /// The bytes of the kjk Studio that the launcher installed in the folder
    /// `dir` of a version.
    pub(super) fn size_in(&self, dir: &std::path::Path) -> Option<u64> {
        self.installed.get(dir)?.installed
    }
}

impl Ready {
    /// What the launcher can do about kjk Studio for the selected version.
    /// `None` without a version, and until the launcher looked for it.
    pub(super) fn studio_state(&mut self, ctx: &egui::Context) -> Option<State> {
        let version = self.current()?.clone();
        let found = if version.is_own() {
            let key = (version.exe(), self.visit);
            let look = version.clone();
            let known = (self.studio.beside).get(ctx, key.clone(), move |_| studio::find(&look));
            // The last look can be about another build.
            known.filter(|(of, _)| of.0 == key.0)?.1.clone()
        } else {
            self.studio.installed.get(&version.dir).cloned()
        };
        if let Some(found) = found {
            return Some(State::Installed(found));
        }
        Some(match self.studio_offer(&version) {
            Offer::Download(release) => {
                State::Download(release.studio_package().map_or(0, |package| package.size))
            }
            Offer::None(why) => State::None(why),
        })
    }

    fn studio_offer(&self, version: &Installed) -> Offer<'_> {
        let known = if self.checking.is_some() {
            Known::Asking
        } else if self.online == Some(true) || !self.releases.is_empty() {
            Known::Listed
        } else {
            Known::Offline
        };
        Offer::of(version, &self.releases, self.config.prereleases, known)
    }

    /// Downloads and installs the kjk Studio of the selected version.
    pub(super) fn install_studio(&mut self, ctx: &egui::Context) {
        let Some(version) = self.current().cloned() else {
            return;
        };
        let Offer::Download(release) = self.studio_offer(&version) else {
            return;
        };
        let (release, downloads) = (release.clone(), self.paths.downloads.clone());
        let title = format!(
            "Installing kjk Studio for {}",
            release_menu::title(&version.tag)
        );
        self.start_job(ctx, title, JobKind::Download, move |progress| {
            Outcome::StudioInstalled {
                result: studio::install(&version, &release, &downloads, progress),
                tag: version.tag,
            }
        });
    }

    /// Deletes the kjk Studio that the launcher installed for `tag`.
    pub(super) fn remove_studio(&mut self, ctx: &egui::Context, tag: &str) {
        let Some(version) = self.installed.iter().find(|i| i.tag == tag).cloned() else {
            return;
        };
        let title = format!("Removing the kjk Studio of {}", release_menu::title(tag));
        self.start_job(ctx, title, JobKind::Files, move |progress| {
            progress.stage("Removing");
            Outcome::StudioRemoved {
                result: studio::remove(&version),
                tag: version.tag,
            }
        });
    }

    /// Says how an install or a removal of kjk Studio ended.
    pub(super) fn studio_finished(&mut self, outcome: Outcome) {
        self.notice = Some(match outcome {
            Outcome::StudioInstalled {
                tag,
                result: Ok(()),
            } => Notice::Info(format!(
                "Installed kjk Studio for {}.",
                release_menu::title(&tag)
            )),
            Outcome::StudioInstalled { result: Err(e), .. } if e == CANCELLED => Notice::Info(
                "The download of kjk Studio was cancelled. Nothing was installed.".into(),
            ),
            Outcome::StudioInstalled { result: Err(e), .. } => {
                Notice::Error(format!("kjk Studio was not installed. {e}"))
            }
            Outcome::StudioRemoved {
                tag,
                result: Ok(()),
            } => Notice::Info(format!(
                "Removed the kjk Studio of {}. Your mods stay as they are.",
                release_menu::title(&tag)
            )),
            Outcome::StudioRemoved { result: Err(e), .. } => Notice::Error(e),
            _ => return,
        });
    }

    /// The lines of kjk Studio on the Versions page: the one of the selected
    /// version with Install or Remove, and then those of the other versions.
    pub(super) fn studio_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        widgets::section_label(ui, studio::NAME);
        widgets::muted(
            ui,
            "kjk Studio is the 3D editor for areas, conversations and quests. Each version of kjk has its own.",
        );
        if self.gamescope {
            widgets::muted(ui, NOT_IN_GAME_MODE);
        }
        ui.add_space(theme::SPACE_2);
        let selected = self.current().map(|current| current.tag.clone());
        let state = self.studio_state(ctx);
        let line = |tag: &str, word: &str, bytes: u64| {
            let bytes = if bytes > 0 {
                size(bytes)
            } else {
                String::new()
            };
            [release_menu::shown_tag(tag).to_string(), word.into(), bytes]
        };
        // The version, the words of its line, and what its button does.
        let mut lines: Vec<(String, [String; 3], &str)> = Vec::new();
        if let (Some(State::Download(bytes)), Some(tag)) = (&state, &selected) {
            lines.push((tag.clone(), line(tag, "Not installed", *bytes), INSTALL));
        }
        for version in &self.installed {
            if let Some(bytes) = self.studio.size_in(&version.dir) {
                let place = if Some(&version.tag) == selected.as_ref() {
                    0
                } else {
                    lines.len()
                };
                let words = line(&version.tag, "Installed", bytes);
                lines.insert(place, (version.tag.clone(), words, REMOVE));
            }
        }
        let cells: Vec<Vec<widgets::Cell>> = (lines.iter())
            .map(|(_, [tag, state, size], _)| {
                let muted = |words| widgets::Cell::new(words, Text::Body, theme::INK_MUTED);
                let tag = widgets::Cell::new(tag, Text::Mono, theme::INK);
                vec![tag, muted(state), muted(size)]
            })
            .collect();
        let starts = widgets::columns(ui, &cells);
        let idle = self.job.is_none();
        let mut pressed = None;
        for ((tag, _, does), cells) in lines.iter().zip(&cells) {
            widgets::hairline(ui);
            ui.push_id(("studio", tag), |ui| {
                widgets::list_line(ui, &starts, cells, |ui| {
                    let button = ui.add_enabled_ui(idle, |ui| widgets::compact_button(ui, does));
                    let about = format!("kjk Studio for {}", release_menu::title(tag));
                    widgets::describe(ui, &button.inner, &about);
                    if button.inner.clicked() {
                        pressed = Some((tag.clone(), *does));
                    }
                });
            });
        }
        if !lines.is_empty() {
            widgets::hairline(ui);
        }
        match state {
            Some(State::None(why)) => widgets::muted(ui, why),
            Some(State::Installed(Found {
                installed: None, ..
            })) => {
                let title = release_menu::title(&selected.unwrap_or_default());
                widgets::muted(
                    ui,
                    format!("{title} uses the kjk Studio in its own folder."),
                );
            }
            _ => {}
        }
        match pressed {
            Some((_, INSTALL)) => self.install_studio(ctx),
            Some((tag, _)) => self.confirm = Some(Confirm::RemoveStudio(tag)),
            None => {}
        }
    }
}

const INSTALL: &str = "Install";
const REMOVE: &str = "Remove";

/// Why the launcher does not open kjk Studio in Steam Deck Game Mode.
const NOT_IN_GAME_MODE: &str = "It has a window of its own and needs a mouse and a keyboard, so it does not open in Steam Deck Game Mode. Open it in Desktop Mode.";
