//! The launcher's window: the frame, the shared state and the footer. Each
//! page is in its own file.

mod activity_panel;
mod add_sheet;
mod ai;
mod ask;
mod create;
mod create_help;
mod dialogs;
mod frame;
mod games;
pub mod glyphs;
mod inspector;
mod later_start;
mod lighting;
mod menu;
mod mod_service;
mod mod_tools;
mod mods;
mod mods_list;
pub mod nav;
#[cfg(test)]
mod offscreen;
mod panes;
mod patch_sheet;
mod paths;
mod play;
mod playtest;
mod rows;
mod settings;
mod setup_rows;
mod studio;
#[cfg(all(test, unix))]
mod tests;
mod versions;

use crate::args::{ShowMods, Start};
use crate::backup::{self, Backup};
use crate::config::{self, Config, Paths};
use crate::couch;
use crate::folders;
use crate::github::{self, Release, Releases};
use crate::install::{self, Installed, Moved, Progress};
use crate::kept::Later;
use crate::kjk_report::{self, Game, GameStatus, Report};
use crate::kjk_settings;
use crate::launch::{self, SteamReason};
use crate::mod_answers::Said;
use crate::pad::{PadAction, PadKind, PadPoller, PollerMsg, STALE_EVENT_AGE};
use crate::running::{self, Begin, Running};
use crate::service::view::{self as mod_view, HistoryLine};
use crate::service::{self as mod_link, Client};
use crate::shot::{self, Shot};
use crate::size::size;
use crate::studio::Sizes;
use crate::theme::{self, Text};
use crate::versions as release_menu;
use crate::widgets::{self, Status, Tip as _};
use eframe::egui;
use std::cmp::Ordering as CmpOrdering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use paths::{folder_buttons, PathFor, TypedPath};

/// Opens the window, or hands `start` to the launcher that runs and returns.
/// `steam` carries the reason when `--play` could not start kjk at once.
pub fn run(start: Start, steam: Option<SteamReason>) -> eframe::Result {
    let opened = config::open_noting();
    let mut running = None;
    if let Ok((paths, ..)) = &opened {
        // Steam counts the time of the launcher that it started itself, and
        // gives it the controllers, so that one stays. kjk Studio passes the
        // variables of Steam on, so its request always goes over.
        let ask = steam.is_none() && (start.mods.is_some() || !couch::under_steam());
        match running::begin(&paths.root, &start, ask) {
            Begin::HandedOver => return Ok(()),
            Begin::Open(this) => running = this,
        }
    }
    let config_couch = (opened.as_ref()).map_or_else(|_| Default::default(), |o| o.1.couch_mode);
    let initial_couch = couch::resolve(
        start.couch,
        couch::env_override(),
        config_couch,
        couch::auto_couch(),
    );
    let explicit_size = shot::window_size();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("kjk launcher")
        .with_inner_size(explicit_size.unwrap_or(theme::WINDOW))
        .with_min_inner_size(theme::WINDOW_MIN);
    if initial_couch && explicit_size.is_none() {
        viewport = viewport.with_fullscreen(true);
    }
    if let Some(icon) = theme::app_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: frame::viewport(viewport),
        ..Default::default()
    };
    eframe::run_native(
        "kjk launcher",
        options,
        Box::new(move |cc| {
            let mut app = App::open(&cc.egui_ctx, opened, start, steam);
            if let App::Ready(ready) = &mut app {
                ready.listen(&cc.egui_ctx, running);
            }
            Ok(Box::new(app))
        }),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputMode {
    Pointer,
    Pad(PadKind),
}

/// The tabs of the top bar.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Play,
    Mods,
    Create,
    Settings,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Play, Tab::Mods, Tab::Create, Tab::Settings];

    fn name(self) -> &'static str {
        match self {
            Tab::Play => "Play",
            Tab::Mods => "Mods",
            Tab::Create => "Create",
            Tab::Settings => "Settings",
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|tab| *tab == self).unwrap_or(0)
    }

    fn prev(self) -> Tab {
        Tab::ALL[self.index().saturating_sub(1)]
    }

    fn next(self) -> Tab {
        Tab::ALL[(self.index() + 1).min(Tab::ALL.len() - 1)]
    }

    /// The tab `KJK_LAUNCHER_TAB` names, or Play. `versions` opens
    /// Settings, where the Versions page now is.
    fn from_env() -> Tab {
        let named = shot::tab();
        if named.as_deref() == Some("versions") {
            return Tab::Settings;
        }
        Tab::ALL
            .into_iter()
            .find(|tab| named.as_deref() == Some(&tab.name().to_ascii_lowercase()))
            .unwrap_or(Tab::Play)
    }
}

enum Outcome {
    Installed {
        make_current: bool,
        result: Result<Installed, String>,
    },
    Moved {
        to: PathBuf,
        moved: Moved,
    },
    /// kjk's folder moved from `from` to `to`, or why it did not.
    KjkMoved {
        from: PathBuf,
        to: PathBuf,
        result: Result<(), String>,
    },
    /// kjk's folder did not move to `to`, because kjk runs.
    KjkRuns {
        to: PathBuf,
    },
    /// A version was uninstalled, or why it was not.
    Uninstalled {
        tag: String,
        result: Result<(), String>,
    },
    /// The install of kjk Studio for the version `tag` ended.
    StudioInstalled {
        tag: String,
        result: Result<(), String>,
    },
    /// The kjk Studio of the version `tag` was removed, or why it was not.
    StudioRemoved {
        tag: String,
        result: Result<(), String>,
    },
    /// How many older versions were deleted, and how many stay because one of
    /// their programs is open.
    DeletedOlder {
        deleted: usize,
        open: usize,
    },
    /// The new launcher runs, and this one has to go.
    SelfUpdated {
        launcher: std::process::Child,
        /// Steam counts the time while this launcher runs, so it waits for
        /// the new one.
        wait: bool,
    },
    /// The launcher's update failed.
    SelfUpdateFailed {
        link: String,
    },
    /// A download of the new lighting for a game ended.
    Lighting {
        game: Game,
        result: Result<crate::lighting::Outcome, String>,
    },
    /// The new lighting of a game was removed, or why it was not.
    LightingRemoved {
        game: Game,
        result: Result<bool, String>,
    },
}

/// What a job does with files.
#[derive(Clone, Copy, PartialEq, Eq)]
enum JobKind {
    /// It downloads files, so the player can cancel it.
    Download,
    /// It changes files that no other program uses.
    Files,
    /// It moves or deletes the files of the mod service's version or of
    /// kjk's folder, so the service stays stopped until the job ends.
    KjkFiles,
}

struct Job {
    title: String,
    kind: JobKind,
    progress: Arc<Progress>,
    done: mpsc::Receiver<Outcome>,
}

impl Job {
    /// What the job does now and how far it is, and the part that is done.
    fn stage(&self) -> (String, f32) {
        let (stage, done, total) = self.progress.snapshot();
        let items = self.progress.items.load(Ordering::Relaxed);
        if total == 0 {
            return (format!("{stage}."), 0.0);
        }
        let words = if items {
            format!("{stage}. {done} of {total}.")
        } else {
            let percent = (done * 100 / total).min(100);
            format!("{stage}. {} of {} ({percent}%).", size(done), size(total))
        };
        (words, done as f32 / total as f32)
    }

    /// The button that cancels the job, for as long as the player can.
    fn cancel_button(&self, ui: &mut egui::Ui) {
        let locked = self.progress.locked.load(Ordering::Relaxed);
        if self.kind != JobKind::Download || locked {
            return;
        }
        let button = widgets::compact_button(ui, "Cancel");
        nav::register(ui, &button, nav::Role::CancelJob, false);
        if button.clicked() {
            self.progress.cancel.store(true, Ordering::Relaxed);
        }
    }
}

enum Confirm {
    Restore(PathBuf),
    Uninstall(String),
    /// Remove the kjk Studio of this version.
    RemoveStudio(String),
    /// Install the kjk Studio of the selected version, which a mod needs.
    InstallStudio,
    /// Uninstall every version but the selected one.
    DeleteOlder,
    UseOlder(String),
    ChangeFolder(PathBuf),
    /// Move kjk's folder to this folder.
    MoveKjk(PathBuf),
    /// Use this folder, which already has kjk's files, as kjk's folder.
    UseKjk(PathBuf),
    /// Use the folder `to` for the library, although kjk found no files of
    /// the mods in the folder `from`.
    MoveMissingLibrary {
        from: PathBuf,
        to: PathBuf,
    },
}

/// The game folders as the selected version reports them.
enum Games {
    /// Not asked for the selected version yet, or asked again.
    Stale,
    /// Asked, and waiting for the answer for this version.
    Asking(String),
    /// The answer for this version (`None` when it cannot report).
    Known(String, Option<Report>),
}

enum Notice {
    Warn(String),
    Info(String),
    Error(String),
    /// The player's own change `made`, the newest revision, with an Undo
    /// button.
    Undo {
        words: String,
        made: u64,
    },
    /// What turning Jedi Academy on or off did to the mods. It goes when
    /// the list shows another state of Jedi Academy or another profile.
    Academy {
        words: String,
        switch: mod_link::PartSwitch,
    },
    /// Why a trial or kjk Studio did not work, with a button that opens the
    /// folder of the log.
    Failed(Said),
}

/// The open dialog that adds a build of the player's own.
struct AddBuild {
    /// The path of the program, as chosen or typed.
    program: String,
    name: String,
    /// The name the launcher suggested for the program, so choosing
    /// another program replaces it but not a name the player typed.
    suggested: String,
    /// Why the build cannot be added.
    problem: Option<String>,
}

impl AddBuild {
    fn new(program: Option<PathBuf>) -> AddBuild {
        let mut add = AddBuild {
            program: String::new(),
            name: String::new(),
            suggested: String::new(),
            problem: None,
        };
        if let Some(program) = program {
            add.set_program(&program);
        }
        add
    }

    /// Puts `program` in the dialog, and its suggested name too unless the
    /// player typed a name of their own.
    fn set_program(&mut self, program: &std::path::Path) {
        self.program = program.display().to_string();
        self.suggest();
    }

    /// Suggests a name for the program in the dialog, unless the player
    /// typed a name of their own.
    fn suggest(&mut self) {
        let program = PathBuf::from(self.program.trim());
        let suggested = crate::own::suggested_name(&program);
        if self.name.trim().is_empty() || self.name == self.suggested {
            self.name = suggested.clone();
        }
        self.suggested = suggested;
        self.problem = None;
    }
}

/// A game folder kjk is checking on a background thread.
struct FolderCheck {
    game: Game,
    done: mpsc::Receiver<FolderChecked>,
}

/// What kjk said about a folder the player chose.
enum FolderChecked {
    /// kjk found the game there; whether the folder could be saved.
    Found(Result<(), String>),
    /// kjk did not find the game there, and why.
    Refused(String),
    /// This version of kjk cannot check a folder.
    CannotCheck,
}

struct Ready {
    paths: Paths,
    config: Config,
    installed: Vec<Installed>,
    /// The builds the player added by hand.
    own: Vec<Installed>,
    /// The sizes of the installed versions, by their folders. The key has the
    /// folders and `refreshed`.
    sizes: Later<(Vec<PathBuf>, u64), HashMap<PathBuf, Sizes>>,
    /// How often the launcher looked at the installed versions.
    refreshed: u64,
    releases: Vec<Release>,
    backups: Vec<Backup>,
    /// The check in progress: kjk's releases and the launcher's own.
    checking: Option<mpsc::Receiver<(Releases, Releases)>>,
    /// The launcher's own releases.
    launcher_releases: Vec<Release>,
    /// Why the launcher could not update itself, with the release page.
    self_update_failed: Option<(String, String)>,
    online: Option<bool>,
    /// When GitHub last answered a check.
    checked_at: Option<std::time::Instant>,
    problem: Option<String>,
    job: Option<Job>,
    not_now: bool,
    confirm: Option<Confirm>,
    notice: Option<Notice>,
    tab: Tab,
    /// Passed to kjk when Play starts it.
    args: Vec<String>,
    /// Opened by `--play`: after Play the window hides, and the launcher
    /// exits when kjk does.
    from_steam: bool,
    mark: Option<theme::Mark>,
    /// What the selected version reports about its game folders.
    games: Games,
    /// The report being asked for, on a background thread.
    asking: Option<mpsc::Receiver<Option<Report>>>,
    /// Whether the full Setup list is open while all is ready.
    show_details: bool,
    /// Why a folder the player chose is not usable, by game.
    folder_problems: HashMap<&'static str, String>,
    /// The folder check in progress.
    folder_check: Option<FolderCheck>,
    /// Whether Settings lists every backup, not only the newest.
    show_all_backups: bool,
    /// Opens the version menu on the first frame (`KJK_LAUNCHER_MENU`).
    open_menu: bool,
    /// The dialog for a typed folder path, while it is open.
    typed: Option<TypedPath>,
    /// The dialog that adds a build of the player's own, while it is open.
    adding: Option<AddBuild>,
    /// Why the answer to the open question could not be carried out, shown
    /// in the dialog so the player can try again.
    confirm_problem: Option<String>,
    /// Puts the focus on Play (or on the install button) until the player
    /// first presses a key or clicks, so Enter alone starts the game.
    focus_start: bool,
    shot: Shot,
    /// What the selected version says about the new lighting.
    lighting: lighting::Lighting,
    /// The answer about the new lighting, asked on a background thread.
    lighting_asking: Option<mpsc::Receiver<crate::lighting::Status>>,
    /// What the last download of the new lighting found, by game.
    lighting_done: HashMap<&'static str, crate::lighting::Outcome>,
    /// The games whose list of areas with the game's own lighting is open.
    lighting_open: HashSet<&'static str>,
    /// The games whose lighting this session tried to refresh with a
    /// second manifest.
    lighting_refreshed: HashSet<&'static str>,
    /// The link to the mod service of the version selected for Play.
    service: Client,
    /// The version whose report the service was last chosen by, and whether
    /// that version can report its games. A version that cannot is too old
    /// for the mod service.
    service_for: Option<(String, bool)>,
    /// The kjk command for AI tools, or why the launcher could not write it.
    shim: Option<Result<PathBuf, String>>,
    /// The kjk folder and the program the command was last pointed at.
    shim_for: Option<(PathBuf, PathBuf)>,
    /// The open page of Settings.
    page: settings::Page,
    /// The changes others made while the launcher was closed, oldest first,
    /// until the player reviews them.
    catch_up: Vec<HistoryLine>,
    /// Whether this session looked for those changes yet.
    catch_up_checked: bool,
    /// The game that Play starts now, on another thread.
    starting: Option<games::Starting>,
    /// The end of the game that Play started while the launcher stays open.
    playing: Option<mpsc::Receiver<()>>,
    /// What the launcher knows of games that it does not wait for.
    watch: games::Watch,
    /// When the launcher last asked whether a game started elsewhere still
    /// runs.
    running_checked: Option<std::time::Instant>,
    /// The Mods tab's list, filter, selection and dialogs.
    mods: mods_list::ModsView,
    /// The Create tab's mods, filter and menu.
    create: create::CreateView,
    /// Whether the launcher is closing, or hidden until kjk exits. The mod
    /// service does not start again then.
    leaving: bool,
    /// The tab and the Settings page on screen, and a number that changes
    /// each time the player opens another one.
    place: (Tab, settings::Page),
    visit: u64,
    looked: settings::Looked,
    studio: studio::StudioView,
    /// The names of the mods whose folder the player wanted to open and which
    /// is gone. Another thread looks for the folder and sends the name.
    gone: (mpsc::Sender<String>, mpsc::Receiver<String>),
    /// The requests of later starts of the launcher.
    running: Option<Running>,
    /// Since when the window tries to get in front of the others.
    to_front: Option<Instant>,
    /// Whether the window had the focus on the last frame.
    had_focus: bool,
    /// What the file about this launcher in kjk's folder says.
    noted: Later<(PathBuf, PathBuf, Option<PathBuf>), ()>,
    /// Explicit CLI override for Couch Mode (`--couch` / `--desktop`).
    cli_couch: Option<bool>,
    /// Whether fullscreen 10-foot Couch Mode is currently active.
    couch: bool,
    /// Whether running inside a gamescope compositor (hide external windows).
    gamescope: bool,
    /// Active input modality (pointer/keyboard vs gamepad).
    input_mode: InputMode,
    /// Currently connected hardware gamepad, if any.
    connected_pad: Option<(PadKind, String)>,
    /// Background `gilrs` hardware poller (dropped before kjk starts under Steam).
    pad_poller: Option<PadPoller>,
    /// Soft focus gate: ignore unfocused pad events only after focus was seen once.
    seen_focus: bool,
    /// Last pointer position used to detect intentional mouse movement.
    last_pointer_pos: Option<egui::Pos2>,
    /// Pending high-level pad actions queued by `raw_input_hook` for `update`.
    pending_pad_actions: Vec<PadAction>,
    /// Active right-stick vertical scroll velocity in points per second.
    scroll_velocity: f32,
    /// Right-stick scroll delta (points, positive = scroll down) computed for
    /// this frame and applied inside the active ScrollArea.
    pending_scroll_delta: f32,
    /// As `pending_scroll_delta`, for the list of an open sheet.
    sheet_scroll_delta: f32,
    /// Double-buffered controller focus ring navigator.
    nav: nav::FocusNav,
    /// True while the version menu popup is open this frame / last frame.
    version_menu_open: bool,
    was_version_menu_open: bool,
    /// Set by Y button on Play tab to toggle the version menu.
    toggle_version_menu: bool,
    /// Set by B button while the version menu is open to close it on the same frame.
    close_version_menu: bool,
    /// True after Play launched kjk while staying alive under Steam (Wayland fallback).
    kjk_running: bool,
}

enum App {
    Ready(Box<Ready>),
    Broken(String),
}

impl App {
    /// The launcher with the folders and the settings in `opened`, and the
    /// words of a problem with its folder. It shows what `start` asks for.
    fn open(
        ctx: &egui::Context,
        opened: Result<(Paths, Config, Option<String>), String>,
        start: Start,
        steam: Option<SteamReason>,
    ) -> App {
        theme::install(ctx);
        frame::start(ctx);
        match opened {
            Ok((paths, config, moved)) => {
                let paths_launcher_cache = paths.launcher_cache_file.clone();
                install::clean_leftovers(&paths);
                let page = settings::Page::from_env(&config);
                let wake_ctx = ctx.clone();
                let mods = mods_list::ModsView::new(config.mods_inspector.unwrap_or(true));
                let couch_active = couch::resolve(
                    start.couch,
                    couch::env_override(),
                    config.couch_mode,
                    couch::auto_couch(),
                );
                let gamescope = couch::in_gamescope();
                let shot = Shot::from_env();
                let initial_mode = if let Some(kind) = shot.pad_kind() {
                    InputMode::Pad(kind)
                } else if couch_active {
                    let kind = if couch::on_steam_deck() || gamescope {
                        PadKind::Deck
                    } else {
                        PadKind::Xbox
                    };
                    InputMode::Pad(kind)
                } else {
                    InputMode::Pointer
                };
                let prefer_update = steam.as_ref().is_some_and(|r| r.update_offered);
                let from_steam = steam.is_some();
                let steam_sentence = steam.map(|r| r.sentence);
                let pad_poller = if shot.pad_kind().is_some() || cfg!(test) {
                    None
                } else {
                    Some(PadPoller::start(ctx.clone()))
                };
                let mut ready = Ready {
                    releases: github::cached(&paths),
                    installed: Vec::new(),
                    own: Vec::new(),
                    sizes: Later::default(),
                    refreshed: 0,
                    backups: Vec::new(),
                    paths,
                    config,
                    checking: None,
                    launcher_releases: github::cached_in(&paths_launcher_cache),
                    self_update_failed: None,
                    online: None,
                    checked_at: None,
                    problem: None,
                    job: None,
                    not_now: false,
                    confirm: None,
                    notice: None,
                    tab: Tab::from_env(),
                    args: start.pass,
                    from_steam,
                    mark: theme::Mark::new(),
                    games: Games::Stale,
                    asking: None,
                    show_details: false,
                    folder_problems: HashMap::new(),
                    folder_check: None,
                    show_all_backups: false,
                    open_menu: shot::menu_open(),
                    typed: None,
                    adding: shot::add_build().map(AddBuild::new),
                    confirm_problem: None,
                    focus_start: true,
                    shot,
                    lighting: lighting::Lighting::Stale,
                    lighting_asking: None,
                    lighting_done: HashMap::new(),
                    lighting_open: HashSet::new(),
                    lighting_refreshed: HashSet::new(),
                    service: Client::new(Arc::new(move || wake_ctx.request_repaint())),
                    service_for: None,
                    shim: None,
                    shim_for: None,
                    page,
                    place: (Tab::from_env(), page),
                    visit: 0,
                    looked: settings::Looked::default(),
                    studio: studio::StudioView::default(),
                    gone: mpsc::channel(),
                    leaving: false,
                    catch_up: Vec::new(),
                    catch_up_checked: false,
                    starting: None,
                    playing: None,
                    watch: games::Watch::default(),
                    running_checked: None,
                    mods,
                    create: create::CreateView::default(),
                    running: None,
                    to_front: None,
                    had_focus: false,
                    noted: Later::default(),
                    cli_couch: start.couch,
                    couch: couch_active,
                    gamescope,
                    input_mode: initial_mode,
                    connected_pad: None,
                    pad_poller,
                    seen_focus: false,
                    last_pointer_pos: None,
                    pending_pad_actions: Vec::new(),
                    scroll_velocity: 0.0,
                    pending_scroll_delta: 0.0,
                    sheet_scroll_delta: 0.0,
                    nav: nav::FocusNav::new(prefer_update),
                    version_menu_open: false,
                    was_version_menu_open: false,
                    toggle_version_menu: false,
                    close_version_menu: false,
                    kjk_running: false,
                };
                ready.typed =
                    shot::typed_open().map(|text| TypedPath::new(PathFor::KjkFolder, text));
                ready.refresh();
                ready.notice = steam_sentence
                    .map(Notice::Warn)
                    .or(moved.map(Notice::Error));
                ready.confirm = shot::move_to().map(Confirm::MoveKjk);
                if let Some(mods) = start.mods {
                    ready.ask_for_mods(mods);
                }
                if ready.config.check_on_start {
                    ready.check(ctx);
                }
                App::Ready(Box::new(ready))
            }
            Err(error) => App::Broken(error),
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let App::Ready(ready) = self {
            ready.shot.input(raw);
            ready.process_pad_raw_input(ctx, raw);
        }
    }

    /// This also runs while the window is minimized or covered, and no frame
    /// is drawn. A later start of the launcher must not wait for a frame.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let App::Ready(ready) = self {
            ready.keep_running(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        match self {
            App::Broken(error) => {
                egui::CentralPanel::default().show(ui, |ui| {
                    widgets::page_title(ui, "The launcher cannot start");
                    widgets::muted(ui, error.as_str());
                });
            }
            App::Ready(ready) => ready.update(ui),
        }
    }

    /// The window closed. No helper may stay behind, and no frame is drawn
    /// any more, so the launcher waits for them here.
    fn on_exit(&mut self) {
        if let App::Ready(ready) = self {
            ready.leave();
            ready.stop_download();
            ready.service.shut_down();
        }
        // The tests of the window run beside each other in one program.
        if !cfg!(test) {
            crate::helper::end_all();
        }
    }
}

/// How long the launcher waits at its end for a download that it stops.
const DOWNLOAD_ENDS: Duration = Duration::from_secs(2);

/// How long a job that moves or deletes files waits for the helpers. It is
/// longer than the end of the mod service can take.
const HELPERS_END: Duration = mod_link::STOPS_IN.saturating_add(Duration::from_secs(2));

/// "Checked for updates 3 minutes ago."
fn checked_ago(minutes: u64) -> String {
    match minutes {
        0 => "Checked for updates less than a minute ago.".to_string(),
        1 => "Checked for updates 1 minute ago.".to_string(),
        n => format!("Checked for updates {n} minutes ago."),
    }
}

impl Ready {
    /// Drops an error notice once an action goes ahead, so an old error
    /// does not stay on screen after the player tried again.
    fn clear_error(&mut self) {
        if matches!(self.notice, Some(Notice::Error(_) | Notice::Failed(_))) {
            self.notice = None;
        }
    }

    fn check(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let paths = self.paths.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let launcher =
                github::fetch_from(crate::config::LAUNCHER_REPO, &paths.launcher_cache_file);
            let _ = tx.send((github::fetch(&paths), launcher));
            ctx.request_repaint();
        });
        self.checking = Some(rx);
    }

    fn save(&mut self) {
        if let Err(e) = self.config.save(&self.paths) {
            self.notice = Some(Notice::Error(e));
        }
    }

    /// Reads the install folder and backups again, and keeps `current`
    /// pointing at an installed version.
    fn refresh(&mut self) {
        self.visit += 1;
        self.installed = install::installed(&self.paths);
        self.own = crate::own::installed(&self.paths);
        // A folder unzipped by hand has no date; GitHub's list knows it.
        for version in self
            .installed
            .iter_mut()
            .filter(|v| v.published_at.is_none())
        {
            if let Some(release) = self.releases.iter().find(|r| r.tag_name == version.tag) {
                version.published_at = release.published_at.clone();
                version.prerelease = release.prerelease;
            }
        }
        self.studio.refresh(&self.installed);
        self.refreshed += 1;
        self.backups = backup::list(&self.paths);
        let known = self
            .config
            .current
            .as_deref()
            .is_some_and(|tag| self.versions().any(|i| i.tag == tag));
        if !known {
            let newest = self.installed.first().map(|i| i.tag.clone());
            if newest != self.config.current {
                self.config.current = newest;
                self.save();
            }
        }
    }

    /// The installed versions and the builds the player added.
    fn versions(&self) -> impl Iterator<Item = &Installed> {
        self.installed.iter().chain(&self.own)
    }

    fn current(&self) -> Option<&Installed> {
        let tag = self.config.current.as_deref()?;
        self.versions().find(|i| i.tag == tag)
    }

    fn offer(&self) -> Option<Release> {
        let current = self.current().map(Installed::key);
        current?;
        github::offer(&self.releases, &self.config, current).cloned()
    }

    /// Makes `tag` the version Play starts, asking first when it is older.
    fn choose(&mut self, tag: String) {
        let older = match (self.current(), self.installed.iter().find(|i| i.tag == tag)) {
            // A build the player added has no place among the releases.
            (Some(now), _) if now.is_own() => false,
            (Some(now), Some(picked)) => {
                github::compare(
                    &picked.tag,
                    picked.published_at.as_deref(),
                    &now.tag,
                    now.published_at.as_deref(),
                ) == CmpOrdering::Less
            }
            _ => false,
        };
        self.clear_error();
        if older {
            self.confirm = Some(Confirm::UseOlder(tag));
        } else {
            self.config.current = Some(tag);
            self.games = Games::Stale;
            self.save();
        }
    }

    /// Runs `work` on another thread, and shows `title` with its progress
    /// until it ends. No job starts while another one runs.
    fn start_job(
        &mut self,
        ctx: &egui::Context,
        title: String,
        kind: JobKind,
        work: impl FnOnce(&Arc<Progress>) -> Outcome + Send + 'static,
    ) {
        if self.job.is_some() {
            return;
        }
        self.clear_error();
        let progress = Arc::new(Progress::default());
        let (tx, done) = mpsc::channel();
        let worker = progress.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work(&worker));
            ctx.request_repaint();
        });
        self.job = Some(Job {
            title,
            kind,
            progress,
            done,
        });
    }

    /// Stops the download that runs, so that it deletes its files. The
    /// launcher ends then.
    fn stop_download(&mut self) {
        let Some(job) = self.job.take_if(|job| job.kind == JobKind::Download) else {
            return;
        };
        job.progress.cancel.store(true, Ordering::Relaxed);
        let _ = job.done.recv_timeout(DOWNLOAD_ENDS);
    }

    /// As `start_job`, for a job that moves or deletes files of kjk. A
    /// program that runs keeps its files, so the job first waits for the
    /// helpers that end now: every one with `stop`, or only those that the
    /// launcher stopped before.
    fn start_kjk_files_job(
        &mut self,
        ctx: &egui::Context,
        title: String,
        stop: bool,
        work: impl FnOnce(&Arc<Progress>) -> Outcome + Send + 'static,
    ) {
        if self.job.is_some() {
            return;
        }
        let (kind, helpers) = if stop {
            (JobKind::KjkFiles, self.stop_service())
        } else {
            (JobKind::Files, self.service.ending().to_vec())
        };
        self.start_job(ctx, title, kind, move |progress| {
            crate::helper::wait_for_all(&helpers, HELPERS_END);
            work(progress)
        });
    }

    fn start_install(&mut self, ctx: &egui::Context, release: Release, make_current: bool) {
        if self.job.is_some() {
            return;
        }
        let name = release_menu::title(&release.tag_name);
        if self.installed.iter().any(|i| i.tag == release.tag_name) {
            let mut text = format!("{name} is already installed.");
            if make_current {
                self.choose(release.tag_name.clone());
                text.push_str(" Play now starts it.");
            }
            self.notice = Some(Notice::Info(text));
            return;
        }
        let paths = self.paths.clone();
        let title = format!("Installing {name}");
        self.start_job(ctx, title, JobKind::Download, move |progress| {
            Outcome::Installed {
                make_current,
                result: install::install(&paths, &release, progress),
            }
        });
    }

    fn start_move(&mut self, ctx: &egui::Context, to: PathBuf) {
        let versions = self.installed.clone();
        let title = "Moving installed versions".to_string();
        self.start_kjk_files_job(ctx, title, true, move |progress| {
            let moved = install::move_installs(&versions, &to, progress);
            Outcome::Moved { to, moved }
        });
    }

    fn uninstall(&mut self, ctx: &egui::Context, tag: String) {
        // The service of the selected version runs from its folder.
        let selected = self.config.current.as_deref() == Some(tag.as_str());
        let paths = self.paths.clone();
        let title = format!("Uninstalling {}", release_menu::title(&tag));
        self.start_kjk_files_job(ctx, title, selected, move |_| {
            let result = install::uninstall(&paths, &tag);
            Outcome::Uninstalled { tag, result }
        });
    }

    fn delete_older(&mut self, ctx: &egui::Context) {
        let (paths, config) = (self.paths.clone(), self.config.clone());
        let title = "Deleting older versions".to_string();
        self.start_kjk_files_job(ctx, title, false, move |_| {
            let (deleted, open) = install::delete_older(&paths, &config);
            Outcome::DeletedOlder { deleted, open }
        });
    }

    fn set_install_dir(&mut self, dir: PathBuf) {
        self.config.install_dir = (dir != self.paths.default_install_dir()).then_some(dir);
        if let Err(e) = self.paths.use_install_dir(&self.config) {
            self.notice = Some(Notice::Error(e));
        }
        self.save();
        self.refresh();
    }

    /// Whether controller chrome (LB/RB badges and bottom hint bar) is shown.
    pub(super) fn show_pad_ui(&self) -> bool {
        self.couch || matches!(self.input_mode, InputMode::Pad(_))
    }

    /// Active controller glyph family to display.
    pub(super) fn active_pad_kind(&self) -> PadKind {
        match self.input_mode {
            InputMode::Pad(kind) => kind,
            InputMode::Pointer => self
                .connected_pad
                .as_ref()
                .map(|(k, _)| *k)
                .or_else(|| self.shot.pad_kind())
                .unwrap_or_else(|| {
                    if couch::on_steam_deck() || self.gamescope {
                        PadKind::Deck
                    } else {
                        PadKind::Xbox
                    }
                }),
        }
    }

    /// Single entry point for switching tabs so Play always refreshes game
    /// folders and controller focus lands cleanly on the new tab.
    pub(super) fn open_tab(&mut self, tab: Tab) {
        if tab == Tab::Play && self.tab != Tab::Play {
            self.games = Games::Stale;
        }
        self.tab = tab;
        self.nav.want_landing = true;
        self.nav.reset_column();
    }

    /// Re-evaluates Couch Mode after changing the setting and updates
    /// fullscreen state (when no explicit `KJK_LAUNCHER_SIZE` is active).
    pub(super) fn apply_couch_mode(&mut self, ctx: &egui::Context) {
        let next = couch::resolve(
            self.cli_couch,
            couch::env_override(),
            self.config.couch_mode,
            couch::auto_couch(),
        );
        if next != self.couch {
            self.couch = next;
            if shot::window_size().is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(next));
            }
            if !next {
                ctx.set_zoom_factor(1.0);
            }
        }
    }

    /// Restarts the hardware `gilrs` poller (e.g. if spawning kjk failed).
    pub(super) fn start_pad_poller(&mut self, ctx: &egui::Context) {
        if self.pad_poller.is_none() && self.shot.pad_kind().is_none() && !cfg!(test) {
            self.pad_poller = Some(PadPoller::start(ctx.clone()));
        }
    }

    /// Discards any buffered gamepad events accumulated during a blocking
    /// OS dialog call (`rfd`).
    pub(super) fn drain_stale_pad(&mut self) {
        if let Some(poller) = &self.pad_poller {
            let _ = poller.poll();
        }
        self.scroll_velocity = 0.0;
    }

    /// Processes hardware and emulated gamepad events inside `raw_input_hook`.
    fn process_pad_raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if raw.focused {
            self.seen_focus = true;
        }
        let gate_blocked = self.seen_focus && !raw.focused;

        // Detect intentional mouse movement or clicks to switch back to Pointer mode.
        let mut pointer_used = false;
        for event in &raw.events {
            match event {
                egui::Event::PointerButton { pressed: true, .. } => {
                    pointer_used = true;
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(prev) = self.last_pointer_pos {
                        if pos.distance(prev) > 6.0 {
                            pointer_used = true;
                        }
                    }
                    self.last_pointer_pos = Some(*pos);
                }
                _ => {}
            }
        }
        if pointer_used && matches!(self.input_mode, InputMode::Pad(_)) {
            self.input_mode = InputMode::Pointer;
            self.nav.reset_column();
        }

        let mut incoming: Vec<PadAction> = Vec::new();
        let mut saw_pad_activity: Option<PadKind> = None;

        // 1. Hardware poller events (subject to soft focus gate & stale drop).
        if let Some(poller) = &self.pad_poller {
            let now = Instant::now();
            for msg in poller.poll() {
                match msg {
                    PollerMsg::DeviceStatus { connected } => {
                        self.connected_pad = connected;
                    }
                    PollerMsg::Action { at, kind, action } => {
                        if !gate_blocked && now.saturating_duration_since(at) <= STALE_EVENT_AGE {
                            saw_pad_activity = Some(kind);
                            incoming.push(action);
                        }
                    }
                    PollerMsg::Scroll { at, kind, velocity } => {
                        if gate_blocked || now.saturating_duration_since(at) > STALE_EVENT_AGE {
                            self.scroll_velocity = 0.0;
                        } else {
                            self.scroll_velocity = velocity;
                            if velocity.abs() > 1.0 {
                                saw_pad_activity = Some(kind);
                            }
                        }
                    }
                }
            }
            if gate_blocked {
                self.scroll_velocity = 0.0;
            }
        }

        // 2. Deterministic scripted controller emulator (`KJK_LAUNCHER_PAD`).
        if let Some(script_kind) = self.shot.pad_kind() {
            let (actions, scroll) = self.shot.pad_step(ctx);
            self.scroll_velocity = scroll;
            if scroll.abs() > 1.0 {
                saw_pad_activity = Some(script_kind);
            }
            for action in actions {
                saw_pad_activity = Some(script_kind);
                incoming.push(action);
            }
        }

        if let Some(kind) = saw_pad_activity {
            self.take_pad_actions(kind, incoming, raw);
        }
    }

    /// Switches to the controller `kind`. Its A and B buttons become keys in
    /// `raw` where egui has to see them. Every other action waits for
    /// `handle_pad_actions`.
    fn take_pad_actions(
        &mut self,
        kind: PadKind,
        actions: Vec<PadAction>,
        raw: &mut egui::RawInput,
    ) {
        if matches!(self.input_mode, InputMode::Pointer) {
            // Clear stale hover highlights and tooltips from the resting pointer.
            raw.events.push(egui::Event::PointerGone);
        }
        self.input_mode = InputMode::Pad(kind);
        self.focus_start = false;

        // B closes what Escape closes: a dialog, or a menu of the Mods tab.
        let modal_open = self.keys_taken();

        for action in actions {
            match action {
                PadAction::Confirm => {
                    inject_key(raw, egui::Key::Enter);
                }
                PadAction::Back if modal_open => {
                    inject_key(raw, egui::Key::Escape);
                }
                PadAction::Back if self.was_version_menu_open => {
                    self.close_version_menu = true;
                }
                other => {
                    self.pending_pad_actions.push(other);
                }
            }
        }
    }

    /// Asks to move kjk's folder to `to`, or to use `to` when it already
    /// has kjk's files.
    fn kjk_folder_chosen(&mut self, to: PathBuf) {
        let Some(from) = self.paths.kjk_data.clone() else {
            return;
        };
        if to == from {
            return;
        }
        if let Some(why) = folders::refuse_move(&from, &to) {
            self.notice = Some(Notice::Error(why));
        } else if folders::is_empty(&to) {
            self.clear_error();
            self.confirm = Some(Confirm::MoveKjk(to));
        } else if folders::is_kjk_folder(&to) {
            self.clear_error();
            self.confirm = Some(Confirm::UseKjk(to));
        } else {
            self.notice = Some(Notice::Error(
                "Choose an empty folder for the kjk folder.".into(),
            ));
        }
    }

    /// Moves kjk's folder to `to` on another thread. While kjk runs it stays,
    /// and the question comes back and says why. The mod service keeps files
    /// of the folder open, so it stops first.
    fn start_kjk_move(&mut self, ctx: &egui::Context, to: PathBuf) {
        let (Some(from), Some(default)) =
            (self.paths.kjk_data.clone(), config::default_kjk_folder())
        else {
            return;
        };
        let versions = self.paths.versions.clone();
        let title = "Moving the kjk folder".to_string();
        self.start_kjk_files_job(ctx, title, true, move |progress| {
            if launch::Programs::now().any_in(&versions) {
                return Outcome::KjkRuns { to };
            }
            progress.items.store(true, Ordering::Relaxed);
            let result = folders::move_kjk_folder(&from, &to, &default, progress);
            Outcome::KjkMoved { from, to, result }
        });
    }

    /// Makes `to`, which already has kjk's files, kjk's folder. The
    /// launcher's settings in that folder are kept and used.
    fn use_kjk_folder(&mut self, to: PathBuf) {
        let Some(default) = config::default_kjk_folder() else {
            return;
        };
        match folders::point_to(&default, &to) {
            Ok(()) => {
                self.notice = Some(Notice::Info(format!(
                    "The kjk folder is now {}.",
                    to.display()
                )));
                self.reload_paths(true);
            }
            Err(e) => self.notice = Some(Notice::Error(e)),
        }
    }

    /// Finds the launcher's folders again after kjk's folder changed. With
    /// `adopt`, the new folder's own settings are loaded when it has them;
    /// otherwise the present settings are saved at the new place.
    fn reload_paths(&mut self, adopt: bool) {
        let found = Paths::discover().and_then(|(mut paths, _)| {
            let (config, save) = if adopt {
                self.config.for_folder(&paths)
            } else {
                (self.config.clone(), true)
            };
            paths.use_install_dir(&config)?;
            Ok((paths, config, save))
        });
        match found {
            Ok((paths, config, save)) => {
                self.paths = paths;
                self.config = config;
                if save {
                    self.save();
                }
                self.stay_found();
                self.games = Games::Stale;
                // The service starts again with the new folder.
                self.service.want(None);
                self.mods.folders.forget_move();
            }
            Err(e) => self.notice = Some(Notice::Error(e)),
        }
    }

    /// Uses `dir` as the install folder, asking first whether the installed
    /// versions move there.
    fn install_dir_chosen(&mut self, dir: PathBuf) {
        if dir == self.paths.versions {
            return;
        }
        if let Some(inside) = self.installed.iter().find(|v| dir.starts_with(&v.dir)) {
            self.notice = Some(Notice::Error(format!(
                "That folder is inside the install of {}. Choose the folder above the versions.",
                release_menu::title(&inside.tag)
            )));
            return;
        }
        self.clear_error();
        if self.installed.is_empty() {
            self.set_install_dir(dir);
        } else {
            self.confirm = Some(Confirm::ChangeFolder(dir));
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.poll_folder_check();
        self.folder_gone();
        self.poll_lighting();
        self.keep_games(ctx);
        if let Some(rx) = &self.checking {
            if let Ok((releases, launcher)) = rx.try_recv() {
                self.checking = None;
                if !launcher.list.is_empty() {
                    self.launcher_releases = launcher.list;
                }
                self.online = Some(releases.online);
                if releases.online {
                    self.checked_at = Some(std::time::Instant::now());
                }
                self.problem = releases.problem;
                if !releases.list.is_empty() {
                    self.releases = releases.list;
                }
            }
        }
        if let Some(rx) = &self.asking {
            if let Ok(answer) = rx.try_recv() {
                self.asking = None;
                if let Games::Asking(tag) = &self.games {
                    self.games = Games::Known(tag.clone(), answer);
                }
            }
        }
        let finished = self.job.as_ref().and_then(|job| job.done.try_recv().ok());
        let Some(outcome) = finished else { return };
        self.job = None;
        match outcome {
            outcome @ (Outcome::Lighting { .. } | Outcome::LightingRemoved { .. }) => {
                self.lighting_finished(outcome);
            }
            outcome @ (Outcome::StudioInstalled { .. } | Outcome::StudioRemoved { .. }) => {
                self.studio_finished(outcome);
            }
            Outcome::KjkMoved { from, to, result } => {
                // An install folder inside kjk's folder moved with it.
                if result.is_ok() {
                    if let Some(followed) = self
                        .config
                        .install_dir
                        .as_deref()
                        .and_then(|dir| folders::follow_move(dir, &from, &to))
                    {
                        self.config.install_dir = Some(followed);
                    }
                }
                self.notice = Some(match result {
                    Ok(()) => Notice::Info(format!("The kjk folder is now {}.", to.display())),
                    Err(e) => Notice::Error(format!("The kjk folder could not be moved. {e}")),
                });
                self.reload_paths(false);
            }
            Outcome::KjkRuns { to } => {
                self.confirm = Some(Confirm::MoveKjk(to));
                self.confirm_problem = Some(
                    "kjk or one of its editors is still running. Close it, then press Move again."
                        .into(),
                );
            }
            Outcome::Uninstalled { tag, result } => {
                let name = release_menu::title(&tag);
                self.notice = Some(match result {
                    Ok(()) => Notice::Info(format!("Uninstalled {name}.")),
                    Err(e) => Notice::Error(e),
                });
            }
            Outcome::DeletedOlder { deleted, open } => {
                let mut words = match deleted {
                    0 => "No version was deleted.".to_string(),
                    1 => "Deleted 1 older version.".to_string(),
                    n => format!("Deleted {n} older versions."),
                };
                if open > 0 {
                    words.push_str(
                        " Some versions stay, because their programs are open. Close kjk, the save editor and kjk Studio, then try again.",
                    );
                }
                self.notice = Some(Notice::Info(words));
            }
            Outcome::SelfUpdated { launcher, wait } => {
                if wait {
                    self.hide_until_the_end(ctx, launcher);
                } else {
                    self.leave();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Outcome::SelfUpdateFailed { link } => {
                self.self_update_failed = Some((
                    "The launcher could not update itself. Download the new version from the release page.".to_string(),
                    link,
                ));
            }
            Outcome::Installed {
                make_current,
                result: Ok(installed),
            } => {
                let mut text = format!("Installed {}.", release_menu::title(&installed.tag));
                if make_current {
                    self.config.current = Some(installed.tag.clone());
                    self.not_now = false;
                    self.save();
                    text.push_str(" Play now starts it.");
                }
                self.notice = Some(Notice::Info(text));
            }
            Outcome::Installed { result: Err(e), .. } => {
                self.notice = Some(if e == install::CANCELLED {
                    Notice::Info("The download was cancelled. Nothing was installed.".into())
                } else {
                    Notice::Error(format!("kjk was not installed. {e}"))
                });
            }
            Outcome::Moved { to, moved } => {
                let versions = if moved.moved == 1 {
                    "version"
                } else {
                    "versions"
                };
                let mut text = format!("Moved {} {versions} to {}.", moved.moved, to.display());
                for problem in &moved.problems {
                    text.push_str(&format!(" {problem}."));
                }
                self.notice = Some(if moved.problems.is_empty() {
                    Notice::Info(text)
                } else {
                    Notice::Error(text)
                });
                self.set_install_dir(to);
            }
        }
        self.refresh();
    }

    /// Whether anything runs on a background thread.
    fn busy(&self) -> bool {
        self.job.is_some()
            || self.checking.is_some()
            || self.asking.is_some()
            || self.folder_check.is_some()
            || self.lighting_asking.is_some()
            || self.service.settling()
    }

    fn update(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        nav::begin_frame(ctx);
        nav::set_show_unfocused_focus(ctx, !self.seen_focus || self.shot.active());
        self.poll(ctx);
        self.update_couch_zoom(ctx);
        self.keep_service(ctx);
        self.keep_studio(ctx);
        if self.place != (self.tab, self.page) {
            self.place = (self.tab, self.page);
            self.visit += 1;
        }
        if let Some(mark) = &mut self.mark {
            mark.refresh(ctx);
        }
        let pressed = ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::PointerButton { pressed: true, .. }
                )
            })
        });
        self.mods.popup_open = egui::Popup::is_any_open(ctx) && !self.was_version_menu_open;
        // An open dialog takes the focus instead.
        let dialog = self.dialog_over();
        if pressed || dialog {
            self.focus_start = false;
        }

        // Dispatch queued high-level gamepad actions before drawing panels.
        self.handle_pad_actions(ctx, dialog);

        // Compute smooth right-stick vertical scroll delta for this frame. The
        // stick scrolls an open sheet, and never the page behind it.
        let scrolls = !dialog || self.patch_scrolls();
        let delta = if scrolls && self.scroll_velocity.abs() > 1.0 {
            let dt = if self.shot.pad_kind().is_some() {
                crate::pad::emulate::FRAME_MS as f32 / 1000.0
            } else {
                ctx.input(|i| i.stable_dt).clamp(0.004, 0.05)
            };
            ctx.request_repaint();
            self.scroll_velocity * dt
        } else {
            0.0
        };
        (self.pending_scroll_delta, self.sheet_scroll_delta) = match dialog {
            true => (0.0, delta),
            false => (delta, 0.0),
        };

        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            // The footer counts the minutes since the last check.
            ctx.request_repaint_after(Duration::from_secs(30));
        }
        // A service that has not said hello is given up at a set time.
        if let Some(wait) = self.service.next_check() {
            ctx.request_repaint_after(wait);
        }

        // The bars and the list of Mods reach the window's edges, and so does
        // the scroll bar of Create.
        let margin = match self.tab {
            Tab::Mods | Tab::Create => 0,
            Tab::Play | Tab::Settings => theme::SPACE_8 as i8,
        };
        self.version_menu_open = false;

        let page = egui::Frame::new()
            .fill(theme::GROUND)
            .inner_margin(egui::Margin::same(margin));
        let bar = egui::Frame::new()
            .fill(theme::GROUND)
            .inner_margin(egui::Margin::symmetric(
                theme::SPACE_8 as i8,
                theme::SPACE_3 as i8,
            ));

        let top = frame::bar(ctx, self.couch);
        egui::Panel::top("tabs")
            .frame(egui::Frame::new().fill(theme::GROUND))
            .exact_size(theme::TOP_BAR)
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.top_bar(ui, &top));

        if self.show_pad_ui() {
            let hint_frame =
                egui::Frame::new()
                    .fill(theme::GROUND)
                    .inner_margin(egui::Margin::symmetric(
                        theme::SPACE_8 as i8,
                        theme::SPACE_2 as i8,
                    ));
            egui::Panel::bottom("controller_hints")
                .frame(hint_frame)
                .resizable(false)
                .show(ui, |ui| self.controller_hint_bar(ui));
        }

        egui::Panel::bottom("status")
            .frame(bar)
            .resizable(false)
            .show(ui, |ui| {
                let size = egui::vec2(ui.available_width(), theme::FOOTER_ROW);
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    self.status_line(ui);
                    widgets::at_end(ui, egui::Align::Center, |ui| {
                        self.launcher_line(ui, ctx);
                        if self.couch {
                            ui.add_space(theme::SPACE_3);
                            let exit = widgets::compact_button(ui, "Exit");
                            nav::register(ui, &exit, nav::Role::Exit, false);
                            if exit.clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                    });
                });
            });

        // A notice has its own line above the footer, and wraps there.
        if self.notice.is_some() {
            let notice = egui::Frame::new()
                .fill(theme::GROUND)
                .inner_margin(egui::Margin::symmetric(theme::SPACE_8 as i8, 0));
            egui::Panel::bottom("notice")
                .frame(notice)
                .resizable(false)
                .show_separator_line(false)
                .show(ui, |ui| self.notice_line(ui));
        }

        egui::CentralPanel::default()
            .frame(page)
            .show(ui, |ui| match self.tab {
                // The Play page scrolls by itself: its release notes can scroll
                // inside their panel. Settings scrolls only its open page.
                Tab::Play => self.play_tab(ui, ctx),
                Tab::Settings => self.settings_tab(ui, ctx),
                Tab::Mods => self.mods_tab(ui, ctx),
                Tab::Create => self.create_tab(ui, ctx),
            });

        self.drop_files(ctx);
        self.confirm_window(ctx);
        self.mods_dialogs(ctx);
        self.typed_window(ctx);
        self.add_build_window(ctx);
        frame::edges(ctx, self.couch);

        self.was_version_menu_open = self.version_menu_open;
        let newly_focused_text = self.nav.end_frame(ctx, self.show_pad_ui());
        if newly_focused_text && matches!(self.input_mode, InputMode::Pad(_)) {
            couch::open_steam_keyboard();
        }

        let busy = self.busy() || self.mods.wait_flash;
        self.shot.frame(ctx, busy);
    }

    /// Computes and applies physical-pixel Couch Mode zoom factor.
    fn update_couch_zoom(&self, ctx: &egui::Context) {
        let current = ctx.zoom_factor();
        let desired = if self.couch {
            let ppp = ctx.pixels_per_point();
            let rect = ctx.content_rect();
            let phys = [rect.width() * ppp, rect.height() * ppp];
            let native = ctx.native_pixels_per_point().unwrap_or(1.0);
            couch::zoom_factor(phys, native)
        } else {
            1.0
        };
        if (desired - current).abs() > 0.005 {
            ctx.set_zoom_factor(desired);
            ctx.request_repaint();
        }
    }

    /// Dispatches high-level controller actions queued during `raw_input_hook`.
    fn handle_pad_actions(&mut self, ctx: &egui::Context, dialog: bool) {
        let actions = std::mem::take(&mut self.pending_pad_actions);
        self.mods.menu_of = None;
        let overlay = self.keys_taken() || self.was_version_menu_open;
        for action in actions {
            match action {
                PadAction::PrevTab if !overlay => {
                    let prev = self.tab.prev();
                    if prev != self.tab {
                        self.open_tab(prev);
                    }
                }
                PadAction::NextTab if !overlay => {
                    let next = self.tab.next();
                    if next != self.tab {
                        self.open_tab(next);
                    }
                }
                PadAction::Move(dir) => {
                    let focused = ctx.memory(|m| m.focused());
                    if let Some(target) = self.nav.step(focused, dir) {
                        ctx.memory_mut(|m| m.request_focus(target));
                        ctx.request_repaint();
                    }
                }
                PadAction::ActionY => match self.tab {
                    Tab::Play if !dialog && self.current().is_some() => {
                        self.toggle_version_menu = true;
                    }
                    Tab::Mods => self.switch_selected(ctx),
                    _ => {}
                },
                PadAction::Keyboard => match self.nav.focused(ctx) {
                    Some(entry) if entry.is_text_edit => {
                        couch::open_steam_keyboard();
                    }
                    Some(entry) if entry.has_menu && !overlay => {
                        self.mods.menu_of = Some(entry.id);
                    }
                    _ => {}
                },
                PadAction::Back if !overlay => {
                    if self.tab == Tab::Play && self.show_details {
                        self.show_details = false;
                        self.nav.want_landing = true;
                    } else if self.tab != Tab::Play && !self.close_topmost(ctx) {
                        self.open_tab(Tab::Play);
                    }
                    // On Play with nothing open, B is intentionally a no-op so
                    // mashing B never pops an accidental Exit dialog.
                }
                _ => {}
            }
        }
    }

    /// Contextual bottom controller hint bar.
    fn controller_hint_bar(&self, ui: &mut egui::Ui) {
        let kind = self.active_pad_kind();
        let size = egui::vec2(ui.available_width(), theme::HINT_ROW);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_4;
            if self.dialog_over() {
                glyphs::hint(ui, kind, glyphs::Glyph::Confirm, "Confirm");
                glyphs::hint(ui, kind, glyphs::Glyph::Back, "Cancel");
                if self.nav.has_text_edit() {
                    glyphs::hint(ui, kind, glyphs::Glyph::ActionX, "Keyboard");
                    glyphs::hint(ui, kind, glyphs::Glyph::Dpad, "Move");
                } else {
                    glyphs::hint(ui, kind, glyphs::Glyph::Dpad, "Choose");
                }
                if self.patch_scrolls() {
                    glyphs::hint(ui, kind, glyphs::Glyph::RightStick, "Scroll");
                }
            } else if self.version_menu_open || self.was_version_menu_open {
                glyphs::hint(ui, kind, glyphs::Glyph::Confirm, "Select");
                glyphs::hint(ui, kind, glyphs::Glyph::Back, "Close");
                glyphs::hint(ui, kind, glyphs::Glyph::Dpad, "Choose");
                glyphs::hint(ui, kind, glyphs::Glyph::RightStick, "Scroll");
            } else if self.keys_taken() {
                glyphs::hint(ui, kind, glyphs::Glyph::Confirm, "Select");
                glyphs::hint(ui, kind, glyphs::Glyph::Back, "Close");
                glyphs::hint(ui, kind, glyphs::Glyph::Dpad, "Choose");
            } else if self.tab == Tab::Play {
                glyphs::hint(ui, kind, glyphs::Glyph::Confirm, "Select");
                if self.current().is_some() {
                    glyphs::hint(ui, kind, glyphs::Glyph::ActionY, "Versions");
                }
                if self.show_details {
                    glyphs::hint(ui, kind, glyphs::Glyph::Back, "Hide details");
                }
                glyphs::tab_hint(ui, kind, "Tabs");
                glyphs::hint(ui, kind, glyphs::Glyph::RightStick, "Scroll");
            } else {
                let focused = self.nav.focused(ui.ctx());
                let my_mod = focused.is_some_and(|entry| self.is_my_mod(entry.id));
                let press = if my_mod { "Menu" } else { "Select" };
                glyphs::hint(ui, kind, glyphs::Glyph::Confirm, press);
                if let Some((names, on)) = self.pad_switch(ui.ctx()) {
                    let words = mods_list::switch_words(names.len(), on);
                    glyphs::hint(ui, kind, glyphs::Glyph::ActionY, &words);
                }
                match focused {
                    Some(entry) if entry.is_text_edit => {
                        glyphs::hint(ui, kind, glyphs::Glyph::ActionX, "Keyboard");
                    }
                    Some(entry) if entry.has_menu && !my_mod => {
                        glyphs::hint(ui, kind, glyphs::Glyph::ActionX, "Menu");
                    }
                    _ => {}
                }
                let back = (self.topmost(ui.ctx())).map_or("Play", |top| top.hint());
                glyphs::hint(ui, kind, glyphs::Glyph::Back, back);
                glyphs::tab_hint(ui, kind, "Tabs");
                glyphs::hint(ui, kind, glyphs::Glyph::RightStick, "Scroll");
            }
        });
    }

    /// How wide the mark and the word "kjk-engine" are together.
    fn name_width(&self, ui: &egui::Ui) -> f32 {
        let mark = self
            .mark
            .as_ref()
            .map_or(0.0, |mark| mark.size().x + theme::SPACE_2);
        mark + widgets::width(ui, "kjk-engine", Text::Wordmark)
    }

    /// Paints the mark and the word "kjk-engine" from `left`, centred on
    /// `middle`, and returns where they end.
    fn name(&self, ui: &egui::Ui, left: f32, middle: f32) -> f32 {
        let mut x = left;
        if let Some(mark) = &self.mark {
            x = mark.paint(ui, x, middle) + theme::SPACE_2;
        }
        widgets::paint_centred(ui, "kjk-engine", Text::Wordmark, theme::INK, x, middle).right()
    }

    /// The mark, the word "kjk-engine" and the tab names, all centred on
    /// the middle of the bar, which ends in a hairline. The open tab is
    /// `INK` with a 1px `INK` line on that hairline under its name, the
    /// others `INK_FAINT`. When controller UI is active, `[LB]`/`[RB]`
    /// bumper badges flank the tab strip.
    fn top_bar(&mut self, ui: &mut egui::Ui, bar: &frame::Bar) {
        let whole = ui.max_rect();
        frame::bar_background(ui, whole, self.couch);
        let middle = whole.center().y;
        let mut x = whole.left() + bar.left;
        if bar.name_at_right {
            let right = whole.right() - bar.right;
            self.name(ui, right - self.name_width(ui), middle);
        } else {
            x = self.name(ui, x, middle) + theme::SPACE_8;
        }
        let show_bumpers = self.show_pad_ui();
        let pad_kind = self.active_pad_kind();
        if show_bumpers {
            let can_left = self.tab.index() > 0;
            x = glyphs::paint_bumper(ui, pad_kind, true, can_left, x, middle) + theme::SPACE_4;
        }
        let mut underline = None;
        for tab in Tab::ALL {
            let open = self.tab == tab;
            let color = if open { theme::INK } else { theme::INK_FAINT };
            let rect = widgets::paint_centred(ui, tab.name(), Text::Label, color, x, middle);
            x = rect.right() + theme::SPACE_6;
            let response = ui
                .interact(rect, ui.scope_id().with(tab.name()), egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            widgets::name(&response, tab.name());
            widgets::focus_outline_unregistered(ui, &response);
            if open {
                underline = Some(rect.x_range());
            }
            if response.clicked() {
                self.open_tab(tab);
            }
        }
        if show_bumpers {
            let can_right = self.tab.index() + 1 < Tab::ALL.len();
            let rb_left = x - theme::SPACE_6 + theme::SPACE_4;
            x = glyphs::paint_bumper(ui, pad_kind, false, can_right, rb_left, middle)
                + theme::SPACE_4;
        }
        let buttons = egui::Rect::from_min_max(
            egui::pos2(x, whole.top()),
            egui::pos2(whole.right() - bar.right, whole.bottom()),
        );
        let couch = self.couch;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(buttons)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| frame::window_buttons(ui, couch),
        );
        let painter = ui.painter();
        let line = whole.bottom() - theme::HAIRLINE / 2.0;
        painter.hline(
            whole.x_range(),
            line,
            egui::Stroke::new(theme::HAIRLINE, theme::LINE),
        );
        if let Some(under) = underline {
            painter.hline(under, line, egui::Stroke::new(theme::HAIRLINE, theme::INK));
        }
    }

    /// The footer's right side: whether the launcher is up to date, or the
    /// offer of a newer launcher.
    fn launcher_line(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let version = env!("CARGO_PKG_VERSION");
        if let Some((sentence, link)) = &self.self_update_failed {
            widgets::status(ui, Status::Error, sentence);
            if !self.gamescope
                && !link.is_empty()
                && widgets::text_button(ui, "Release page").clicked()
            {
                ctx.open_url(egui::OpenUrl::new_tab(link));
            }
            return;
        }
        let offer = crate::selfupdate::offer(
            &self.launcher_releases,
            crate::selfupdate::prereleases_allowed(),
        )
        .cloned();
        let Some(offer) = offer else {
            // Only a check that worked can say that no newer launcher exists.
            let checked = self.checked_at.is_some() && self.problem.is_none();
            let end = if checked { " is up to date." } else { "" };
            ui.label(widgets::text(
                format!("Launcher {version}{end}"),
                Text::Label,
                theme::INK_MUTED,
            ));
            return;
        };
        let tag = offer.tag_name.trim_start_matches('v');
        ui.label(widgets::text(
            format!("Launcher {tag} is available."),
            Text::Label,
            theme::INK,
        ));
        let update = ui.add_enabled_ui(self.job.is_none(), |ui| {
            widgets::compact_button(ui, "Update launcher")
        });
        if update.inner.clicked() {
            self.start_self_update(ctx, offer.clone());
        }
    }

    /// Downloads the new launcher, swaps it in and starts it with the same
    /// arguments, then closes this window (or waits under Steam). A failure
    /// leaves this launcher running.
    fn start_self_update(&mut self, ctx: &egui::Context, release: Release) {
        let downloads = self.paths.downloads.clone();
        let forward_args: Vec<String> = std::env::args().skip(1).collect();
        let wait = self.stays_for_steam();
        let title = format!(
            "Updating the launcher to {}",
            release_menu::number(&release.tag_name)
        );
        // The new launcher starts while this one still runs, and must open.
        let close = self.running.as_ref().map(Running::closer);
        let close = move |closed| close.iter().for_each(|close| close(closed));
        self.start_job(ctx, title, JobKind::Download, move |progress| {
            let start = |home: &std::path::Path| {
                close(true);
                crate::selfupdate::restart(home, &forward_args)
            };
            match crate::selfupdate::update(&release, &downloads, progress, start) {
                Ok(launcher) => Outcome::SelfUpdated { launcher, wait },
                Err(e) => {
                    close(false);
                    eprintln!("launcher update: {e}");
                    let link = release.html_url;
                    Outcome::SelfUpdateFailed { link }
                }
            }
        });
    }

    /// The footer's left side: when the launcher last checked for updates.
    fn status_line(&mut self, ui: &mut egui::Ui) {
        let words = if self.checking.is_some() {
            "Checking for updates.".to_string()
        } else if self.problem.is_some() {
            "The launcher could not check GitHub for updates.".to_string()
        } else if let Some(at) = self.checked_at {
            checked_ago(at.elapsed().as_secs() / 60)
        } else {
            "The launcher has not checked for updates yet.".to_string()
        };
        ui.label(widgets::text(words, Text::Label, theme::INK_MUTED));
    }

    /// The notice on its own line above the footer, with Dismiss.
    fn notice_line(&mut self, ui: &mut egui::Ui) {
        let (status, words, action) = match &self.notice {
            Some(Notice::Info(text)) => (Status::Ok, text.clone(), None),
            Some(Notice::Warn(text)) => (Status::Warn, text.clone(), None),
            Some(Notice::Error(text)) => (Status::Error, text.clone(), None),
            Some(Notice::Undo { words, .. }) => (Status::Ok, words.clone(), Some("Undo")),
            Some(Notice::Academy { words, .. }) => (Status::Ok, words.clone(), None),
            Some(Notice::Failed(said)) => {
                // A file manager cannot open in Steam Deck Game Mode.
                let show = said.show.as_ref().filter(|_| !self.gamescope);
                let button = show.map(|show| show.button);
                (Status::Error, said.words.clone(), button)
            }
            None => return,
        };
        ui.add_space(theme::SPACE_3);
        let click = widgets::notice(ui, status, &words, action);
        if click.dismissed {
            self.notice = None;
        }
        if let Some(Notice::Failed(Said { show, .. })) = &self.notice {
            if let Some(show) = show.as_ref().filter(|_| click.action) {
                launch::open_folder(&show.folder);
            }
        }
        if let Some(Notice::Undo { made, .. }) = self.notice.as_ref().filter(|_| click.action) {
            // The undo goes once the launcher has the history with the change.
            self.mods.undo_made = Some(*made);
        }
        ui.add_space(theme::SPACE_3);
    }

    /// The download or move in progress: what it is doing, a progress
    /// line and, for a download, a Cancel button.
    fn progress(&mut self, ui: &mut egui::Ui) {
        let Some(job) = &self.job else { return };
        let (stage, fraction) = job.stage();
        widgets::row(
            ui,
            |ui| {
                ui.label(widgets::text(&job.title, Text::Heading, theme::INK));
                widgets::muted(ui, stage);
            },
            |ui| job.cancel_button(ui),
        );
        widgets::progress(ui, fraction);
        ui.add_space(theme::SPACE_6);
    }

    /// The install folder, with a button to change it.
    fn install_folder(&mut self, ui: &mut egui::Ui) {
        let folder = self.paths.versions.display().to_string();
        let idle = self.job.is_none();
        let typed = self.types_paths();
        let mut asked = None;
        widgets::row(
            ui,
            |ui| {
                ui.label(widgets::text("Install folder", Text::Heading, theme::INK));
                widgets::wrapped_mono(ui, &folder, theme::INK_MUTED);
            },
            |ui| {
                asked = folder_buttons(ui, "Change", idle, typed).inner;
            },
        );
        if let Some(ask) = asked {
            self.ask_folder(ui.ctx(), PathFor::InstallDir, ask);
        }
    }
}

/// A page that scrolls, down as far as `KJK_LAUNCHER_SCROLL` asks.
fn scroll_area() -> egui::ScrollArea {
    let page = egui::ScrollArea::vertical().auto_shrink([false, false]);
    match shot::scroll() {
        Some(offset) => page.vertical_scroll_offset(offset),
        None => page,
    }
}

/// Injects a single synthetic key press + release into `raw.events`.
fn inject_key(raw: &mut egui::RawInput, key: egui::Key) {
    for pressed in [true, false] {
        raw.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
}
