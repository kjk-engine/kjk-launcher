//! kjk Studio in the window: whether the selected version has it, installing,
//! removing and opening it, its row on Create, and its lines on the Versions
//! page of Settings. `crate::studio` does the work on the disk, and
//! `crate::studio_run` starts the program.

use super::*;
use crate::install::CANCELLED;
use crate::kept::Later;
use crate::mod_answers::{Show, LOG_FOLDER};
use crate::my_mods::same_folder;
use crate::service::view::ModRow;
use crate::studio::{self, Found, Known, Offer};
use crate::studio_run::{self, First};
use std::path::Path;

/// How long every button that opens kjk Studio waits after a start. A second
/// kjk Studio that starts later finds the first one, and hands its mod to it.
const OPENS: Duration = Duration::from_millis(if cfg!(test) { 1500 } else { 5000 });

/// What the window knows of kjk Studio.
pub(super) struct StudioView {
    /// The kjk Studio of each installed version that has one, by the
    /// version's folder.
    installed: HashMap<PathBuf, Found>,
    /// The kjk Studio beside a build that the player added. The build can be
    /// on a slow drive, so another thread looks.
    beside: Later<(PathBuf, u64), Option<Found>>,
    /// What the launcher can do about it for the selected version. `None`
    /// without a version, and until the launcher looked for it.
    state: Option<State>,
    /// The version whose kjk Studio the job that runs installs.
    installing: Option<String>,
    /// The start of the last few seconds.
    opening: Option<Opening>,
    /// How the first seconds of each start went, with the time of the start.
    /// The thread that started it says so.
    told: (mpsc::Sender<Told>, mpsc::Receiver<Told>),
}

type Told = (Instant, First);

impl Default for StudioView {
    fn default() -> Self {
        StudioView {
            installed: HashMap::new(),
            beside: Later::default(),
            state: None,
            installing: None,
            opening: None,
            told: mpsc::channel(),
        }
    }
}

/// A kjk Studio that starts.
struct Opening {
    since: Instant,
    /// The folder of the mod that it opens.
    project: Option<PathBuf>,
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

    /// Whether the version in the folder `dir` has a kjk Studio that the
    /// launcher installed.
    pub(super) fn is_in(&self, dir: &Path) -> bool {
        self.installed.get(dir).is_some_and(|found| found.installed)
    }

    /// The words on the row of the mod in `folder` while kjk Studio opens it.
    pub(super) fn word(&self, folder: &Path) -> Option<&'static str> {
        let project = self.opening.as_ref()?.project.as_deref();
        (project == Some(folder)).then_some("Opening in kjk Studio")
    }

    /// The words of a button that opens kjk Studio without a mod.
    pub(super) fn open_words(&self) -> &'static str {
        if self.opening.is_some() {
            "Opening kjk Studio"
        } else {
            OPEN_STUDIO
        }
    }
}

impl StudioView {
    /// Whether the launcher looked for the kjk Studio of the selected version.
    pub(super) fn known(&self) -> bool {
        self.state.is_some()
    }

    /// The program of the selected version's kjk Studio.
    pub(super) fn program(&self) -> Option<&Path> {
        match &self.state {
            Some(State::Installed(found)) => Some(&found.program),
            _ => None,
        }
    }
}

impl Ready {
    /// Runs on every frame. Looks for the kjk Studio of the selected version,
    /// and takes the news of the one that started.
    pub(super) fn keep_studio(&mut self, ctx: &egui::Context) {
        self.studio.state = self.look_for_studio(ctx);
        let told: Vec<_> = self.studio.told.1.try_iter().collect();
        for (start, first) in told {
            (self.studio.opening).take_if(|opening| opening.since == start);
            if let Some(said) = not_opened(first) {
                self.notice = Some(Notice::Failed(said));
            }
        }
        if let Some(opening) = &self.studio.opening {
            match OPENS.checked_sub(opening.since.elapsed()) {
                Some(left) => ctx.request_repaint_after(left),
                None => self.studio.opening = None,
            }
        }
    }

    /// Whether no kjk Studio starts now.
    #[cfg(all(test, unix))]
    pub(super) fn studio_is_quiet(&self) -> bool {
        self.studio.opening.is_none()
    }

    /// Whether the selected version has kjk Studio, and the window of kjk
    /// Studio has a place on this screen.
    pub(super) fn has_studio(&self) -> bool {
        !self.gamescope && matches!(self.studio.state, Some(State::Installed(_)))
    }

    /// As `has_studio`, also when the launcher can install it.
    pub(super) fn can_have_studio(&self) -> bool {
        let download = matches!(self.studio.state, Some(State::Download(_)));
        self.has_studio() || (download && !self.gamescope)
    }

    /// How large the download of kjk Studio is, as a sentence.
    pub(super) fn studio_download(&self) -> Option<String> {
        match self.studio.state {
            Some(State::Download(bytes)) if bytes > 0 => {
                Some(format!("The download is {}.", size(bytes)))
            }
            _ => None,
        }
    }

    /// The folder of a mod of the list on Mods, when kjk Studio can open the
    /// mod.
    pub(super) fn studio_folder(&self, row: &ModRow) -> Option<PathBuf> {
        if !self.can_have_studio() {
            return None;
        }
        let (mods, folder) = (self.create.mods.as_ref()?, self.folder_path(row)?);
        let mut mods = mods.iter().filter(|one| one.studio);
        let one = mods.find(|one| same_folder(&one.folder, &folder))?;
        Some(one.folder.clone())
    }

    /// Why the buttons that open kjk Studio do not work now.
    pub(super) fn cannot_open_studio(&self) -> Option<String> {
        if self.studio.opening.is_some() {
            return Some("kjk Studio is opening.".into());
        }
        // A download changes no files of a kjk Studio that is there.
        let there = self.has_studio();
        let waits = |job: &Job| !(there && job.kind == JobKind::Download);
        let job = self.job.as_ref().filter(|job| waits(job));
        job.and_then(|_| self.cannot_install_studio())
    }

    /// Why `Install kjk Studio` does not work now. The launcher does one job at a
    /// time, and that can be the kjk Studio of another version.
    fn cannot_install_studio(&self) -> Option<String> {
        self.job.as_ref()?;
        Some(match &self.studio.installing {
            Some(_) if self.installs_studio() => "The launcher is installing kjk Studio.".into(),
            Some(tag) => {
                let version = release_menu::title(tag);
                format!("The launcher is installing kjk Studio for {version}.")
            }
            None => mod_tools::WAIT.into(),
        })
    }

    /// Whether the job that runs installs the kjk Studio of the selected
    /// version.
    fn installs_studio(&self) -> bool {
        let tag = self.studio.installing.as_ref();
        tag.is_some() && tag == self.config.current.as_ref()
    }

    /// Opens kjk Studio, with the mod in the folder and with the name in
    /// `project` when there is one. Asks to install kjk Studio first when the
    /// selected version does not have it. The launcher stays open.
    pub(super) fn open_studio(&mut self, ctx: &egui::Context, project: Option<(&Path, &str)>) {
        if self.cannot_open_studio().is_some() || !self.can_have_studio() {
            return;
        }
        let Some(State::Installed(found)) = &self.studio.state else {
            self.confirm = Some(Confirm::InstallStudio);
            return;
        };
        let Some(version) = self.current().cloned() else {
            return;
        };
        let (program, log) = (found.program.clone(), studio_run::log_in(&self.paths.root));
        let env = studio_run::env(&self.paths, &self.config);
        let (folder, name) = project.map_or((None, String::new()), |(folder, name)| {
            (Some(folder.to_path_buf()), name.to_string())
        });
        self.clear_error();
        let since = Instant::now();
        self.studio.opening = Some(Opening {
            since,
            project: folder.clone(),
        });
        let (tell, gone, ctx) = (self.studio.told.0.clone(), self.gone.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let told = move |first| {
                let _ = tell.send((since, first));
                ctx.request_repaint();
            };
            let folder = folder.as_deref();
            if folder.is_some_and(|folder| !crate::folders::is_there(folder)) {
                let _ = gone.send(name);
                return told(First::Well);
            }
            studio_run::run(
                studio_run::command(&version, &program, folder, env),
                &log,
                told,
            );
        });
    }

    /// The row of kjk Studio on Create, with the one primary button of the
    /// page. Steam Deck Game Mode has no place for the window of kjk Studio,
    /// so the row does not show there.
    pub(super) fn studio_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.gamescope {
            return;
        }
        const WHAT: &str = "Edit areas, conversations and quests.";
        let installing = self.job.as_ref().filter(|_| self.installs_studio());
        let stage = installing.map(Job::stage);
        let version = self.current().filter(|version| !version.is_own());
        let (words, button) = match (&stage, &self.studio.state) {
            (Some((stage, _)), _) => (stage.clone(), None),
            (None, Some(State::Installed(_))) => {
                let version = version.map(|one| release_menu::number(&one.tag));
                let version = version.map(|number| format!("Version {number}. "));
                let words = format!("{}{WHAT}", version.unwrap_or_default());
                (words, Some(self.studio.open_words()))
            }
            (None, Some(State::Download(_))) => {
                let size = self.studio_download();
                let words = size.map_or(WHAT.into(), |size| format!("{WHAT} {size}"));
                (words, Some(INSTALL_STUDIO))
            }
            (None, Some(State::None(why))) => (why.clone(), None),
            (None, None) => (String::new(), None),
        };
        let cannot = match button {
            Some(INSTALL_STUDIO) => self.cannot_install_studio(),
            _ => self.cannot_open_studio(),
        };
        let mut pressed = false;
        let panel = ui.scope(|ui| {
            widgets::panel_with(ui, theme::TOOL_PAD, |ui| {
                let line = ui.horizontal(|ui| {
                    ui.set_min_height(theme::TOOL);
                    ui.add_space(theme::TOOL + theme::SPACE_3);
                    let controls = if button.is_some() || installing.is_some() {
                        TOOL_CONTROLS
                    } else {
                        0.0
                    };
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width() - controls);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(widgets::text(
                            studio::NAME,
                            Text::Heading,
                            theme::INK_BRIGHT,
                        ));
                        widgets::wrapped(ui, words, Text::Label, theme::INK_MUTED);
                    });
                    widgets::at_end(ui, egui::Align::Center, |ui| {
                        if let Some(job) = installing {
                            job.cancel_button(ui);
                        }
                        let Some(words) = button else { return };
                        let button = unless(ui, cannot, |ui| widgets::primary_button(ui, words));
                        widgets::describe(ui, &button, studio::NAME);
                        pressed = button.clicked();
                    });
                });
                let line = line.response.rect;
                let side = egui::Vec2::splat(theme::TOOL);
                let left = egui::pos2(line.left(), line.center().y - side.y / 2.0);
                paint_cube(ui.painter(), egui::Rect::from_min_size(left, side));
            });
        });
        if let Some((_, part)) = stage {
            let mut line = panel
                .response
                .rect
                .shrink2(egui::vec2(f32::from(theme::RADIUS_LG), 0.0));
            line.min.y = line.max.y - theme::PROGRESS;
            widgets::paint_progress(ui.painter(), line, part);
        }
        ui.add_space(theme::SPACE_4);
        if pressed && button == Some(INSTALL_STUDIO) {
            self.install_studio(ctx);
        } else if pressed {
            self.open_studio(ctx, None);
        }
    }

    /// What the launcher can do about kjk Studio for the selected version.
    fn look_for_studio(&mut self, ctx: &egui::Context) -> Option<State> {
        let version = self.current()?.clone();
        let found = if version.is_own() {
            let look = version.clone();
            let look = move |_: &PathBuf| studio::find(&look);
            let beside = &mut self.studio.beside;
            (beside.on_visit(ctx, version.exe(), self.visit, look)?).clone()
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
        if self.job.is_some() {
            return;
        }
        let (release, downloads) = (release.clone(), self.paths.downloads.clone());
        let tag = version.tag.clone();
        let title = format!("Installing kjk Studio for {}", release_menu::title(&tag));
        self.start_job(ctx, title, JobKind::Download, move |progress| {
            Outcome::StudioInstalled {
                result: studio::install(&version, &release, &downloads, progress),
                tag: version.tag,
            }
        });
        self.studio.installing = Some(tag);
    }

    /// Deletes the kjk Studio that the launcher installed for `tag`.
    pub(super) fn remove_studio(&mut self, ctx: &egui::Context, tag: &str) {
        let Some(version) = self.installed.iter().find(|i| i.tag == tag).cloned() else {
            return;
        };
        let title = format!("Removing kjk Studio for {}", release_menu::title(tag));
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
        self.studio.installing = None;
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
                "Removed kjk Studio for {}. Your mods stay as they are.",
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
        let state = self.studio.state.as_ref();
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
        if let (Some(State::Download(bytes)), Some(tag)) = (state, &selected) {
            lines.push((tag.clone(), line(tag, "Not installed", *bytes), INSTALL));
        }
        for version in &self.installed {
            if self.studio.is_in(&version.dir) {
                let bytes = self.sizes_of(&version.dir).map_or(0, |sizes| sizes.studio);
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
                installed: false, ..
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

/// What the launcher says after kjk Studio did not open, or `None` when it
/// did.
fn not_opened(first: First) -> Option<Said> {
    let (words, log) = match first {
        First::Well => return None,
        First::Failed(Some(log)) => (
            "kjk Studio closed right after it opened. Its log can say why.".into(),
            Some(log),
        ),
        First::Failed(None) => ("kjk Studio closed right after it opened.".into(), None),
        First::NotStarted(why) => (
            format!(
                "kjk Studio could not start. {}",
                crate::adding::sentence(&why)
            ),
            None,
        ),
    };
    Some(Said {
        words,
        show: log.and_then(|log| Show::folder_of(LOG_FOLDER, &log)),
    })
}

/// The button that `draw` draws. It does not work when `cannot` says why, and
/// its hover text says that then.
pub(super) fn unless(
    ui: &mut egui::Ui,
    cannot: Option<String>,
    draw: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    let button = ui.add_enabled_ui(cannot.is_none(), draw);
    match cannot {
        Some(why) => button.inner.tip_disabled(why),
        None => button.inner,
    }
}

/// Paints the drawing of kjk Studio in `rect`: a cube that shows three sides.
fn paint_cube(painter: &egui::Painter, rect: egui::Rect) {
    let scale = rect.width() / 34.0;
    let at = |(x, y): (f32, f32)| rect.min + egui::vec2(x, y) * scale;
    let pen = egui::Stroke::new(1.6 * scale, theme::INK);
    let edge = [
        (17.0, 4.0),
        (29.0, 11.0),
        (29.0, 23.0),
        (17.0, 30.0),
        (5.0, 23.0),
        (5.0, 11.0),
    ];
    painter.add(egui::Shape::closed_line(edge.map(at).to_vec(), pen));
    let middle = [(5.0, 11.0), (17.0, 18.0), (29.0, 11.0)];
    painter.add(egui::Shape::line(middle.map(at).to_vec(), pen));
    painter.line_segment([(17.0, 18.0), (17.0, 30.0)].map(at), pen);
}

/// The room that the row of kjk Studio keeps for its button.
const TOOL_CONTROLS: f32 = 150.0;

/// The button that opens kjk Studio without a mod.
pub(super) const OPEN_STUDIO: &str = "Open kjk Studio";
/// The button that opens a mod in kjk Studio.
pub(super) const OPEN_IN_STUDIO: &str = "Open in kjk Studio";
pub(super) const INSTALL_STUDIO: &str = "Install kjk Studio";
const INSTALL: &str = "Install";
const REMOVE: &str = "Remove";

/// Why the launcher does not open kjk Studio in Steam Deck Game Mode.
const NOT_IN_GAME_MODE: &str = "It has a window of its own and needs a mouse and a keyboard, so it does not open in Steam Deck Game Mode. Open it in Desktop Mode.";
