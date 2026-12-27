//! Starting kjk and its save editor, and telling which programs of kjk run.

use crate::backup;
use crate::config::{Config, Paths};
use crate::folders::{comparable, inside};
use crate::install::{self, Installed};
use crate::kjk_report;
use crate::my_mods::Playtest;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// What Play did besides starting kjk.
pub struct Started {
    pub tag: String,
    /// The backup taken because this version had never started before.
    pub backup: Option<PathBuf>,
    /// The running game. On macOS it is `open -W`, which lives as long as
    /// kjk does.
    pub child: Child,
}

/// Why `kjk-launcher --play` had to open the window instead of starting kjk
/// immediately.
#[derive(Clone, Debug)]
pub struct SteamReason {
    pub sentence: String,
    /// True when the window opened specifically because a newer kjk release
    /// is offered (so initial controller focus lands on Update).
    pub update_offered: bool,
}

/// `kjk-launcher --play`: starts the selected version and waits until kjk
/// exits, returning kjk's exit code. `Err` carries the reason the window
/// opens with when the player is needed first.
pub fn from_steam() -> Result<i32, SteamReason> {
    let (paths, mut config) = crate::config::open().map_err(|sentence| SteamReason {
        sentence,
        update_offered: false,
    })?;
    let releases = crate::github::fetch(&paths);
    let current = config
        .current
        .as_deref()
        .and_then(|tag| install::find(&paths, tag));
    let offered = current.as_ref().is_some_and(|version| {
        crate::github::offer(&releases.list, &config, Some(version.key())).is_some()
    });
    match play_now(&paths, &mut config, offered) {
        PlayNow::Started(mut child) => {
            let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
            Ok(code)
        }
        PlayNow::NeedsWindow(sentence) => Err(SteamReason {
            update_offered: sentence == UPDATE_OFFERED,
            sentence,
        }),
    }
}

/// What `--play` does.
pub enum PlayNow {
    Started(Child),
    /// The window opens with this sentence.
    NeedsWindow(String),
}

/// For --play: starts the selected version when nothing needs the player.
/// NeedsWindow carries the sentence to show: no version installed, the
/// selected version's folder is gone, an update is offered, a game folder
/// is missing, a game is open already, or the backup failed.
pub fn play_now(paths: &Paths, config: &mut Config, offered: bool) -> PlayNow {
    // The selected version comes back after an install that never ended.
    install::clean_leftovers(paths);
    let Some(tag) = config.current.clone() else {
        return PlayNow::NeedsWindow(
            "No version of kjk is installed yet. Install one, then press Play.".into(),
        );
    };
    let Some(version) = install::find(paths, &tag) else {
        return PlayNow::NeedsWindow(format!(
            "The folder of {} is gone. Choose another version, then press Play.",
            crate::versions::title(&tag)
        ));
    };
    if let Err(why) = no_game_open(paths) {
        return PlayNow::NeedsWindow(why);
    }
    if offered {
        return PlayNow::NeedsWindow(UPDATE_OFFERED.into());
    }
    let report = kjk_report::ask(&version.binary());
    if let Some(game) = kjk_report::blocked_by(report.as_ref()) {
        return PlayNow::NeedsWindow(format!("Choose the {} folder to play.", game.name()));
    }
    match play(paths, config, &[]) {
        Ok(started) => PlayNow::Started(started.child),
        Err(e) => PlayNow::NeedsWindow(e),
    }
}

/// Why `--play` opens the window when a newer version is offered.
const UPDATE_OFFERED: &str =
    "A new version of kjk is available. Update or skip it, then press Play.";

/// Why no game starts while another one is open.
pub const ALREADY_OPEN: &str = "A game is already open. Close it first.";

/// An error while a game is open. Every way to start a game asks this right
/// before the start: Play, Play KOTOR, Try, Steam and the command line.
pub fn no_game_open(paths: &Paths) -> Result<(), String> {
    if game_open(paths) {
        Err(ALREADY_OPEN.into())
    } else {
        Ok(())
    }
}

/// Starts the current version with `args`, and notes in the settings that it
/// started.
pub fn play(paths: &Paths, config: &mut Config, args: &[String]) -> Result<Started, String> {
    let started = begin(paths, config, args)?;
    if note_start(config, &started.tag) {
        config.save(paths)?;
    }
    Ok(started)
}

/// Notes that the version `tag` started, so that its next start needs no
/// backup. Returns whether that is new.
pub fn note_start(config: &mut Config, tag: &str) -> bool {
    let new = !config.launched.iter().any(|launched| launched == tag);
    if new {
        config.launched.push(tag.to_string());
    }
    new
}

/// Starts the current version with `args`, unless a game is open. Before a
/// version's first start the saves are backed up; if that fails, kjk is not
/// started. The settings stay as they are, so any thread can call this.
pub fn begin(paths: &Paths, config: &Config, args: &[String]) -> Result<Started, String> {
    let version = current(paths, config)?;
    no_game_open(paths)?;
    let tag = version.tag.clone();
    let mut taken = None;
    if !config.launched.contains(&tag) && config.backup_before_new_version {
        taken = backup::create(paths, &format!("before-{tag}"))?;
        backup::prune(paths, config.keep_backups);
    }
    let child = start(&version.dir, &version.exe(), args, &play_env(config))?;
    Ok(Started {
        tag,
        backup: taken,
        child,
    })
}

/// The variables for a kjk that starts a game.
pub fn play_env(config: &Config) -> Vec<(&'static str, PathBuf)> {
    let mut env = crate::config::kjk_env();
    env.extend(reshade_env());
    if config.skip_splash {
        // Passed as an environment variable rather than `--no-splash` so older
        // kjk versions that predate the flag still start without error.
        env.push(("KJK_NO_SPLASH", PathBuf::from("1")));
    }
    env
}

pub fn save_editor(paths: &Paths, config: &Config) -> Result<(), String> {
    let version = current(paths, config)?;
    let editor = version.editor().ok_or("this version has no save editor")?;
    start(&version.dir, &editor, &[], &crate::config::kjk_env()).map(drop)
}

fn current(paths: &Paths, config: &Config) -> Result<Installed, String> {
    let tag = config
        .current
        .as_deref()
        .ok_or("no version of kjk is installed yet")?;
    install::find(paths, tag)
        .ok_or_else(|| format!("{} is not installed any more.", crate::versions::title(tag)))
}

/// ReShade reads its settings, presets and shaders from the folder this
/// variable names, in place of the folder of the program it is drawing in.
const RESHADE_FOLDER: &str = "RESHADE_BASE_PATH_OVERRIDE";

/// Set, this variable makes ReShade's Vulkan layer draw in a program whose
/// folder has no `ReShade.ini`. ReShade 5 looks for that file beside the
/// program's own exe before it reads `RESHADE_FOLDER`; ReShade 6 looks in
/// the folder `RESHADE_FOLDER` names, so it needs only that variable.
const RESHADE_ANY_PROGRAM: &str = "RESHADE_DISABLE_LOADING_CHECK";

/// wgpu's variable for the graphics APIs it may use.
const WGPU_APIS: &str = "WGPU_BACKEND";

/// With ReShade set up beside the launcher, makes the launcher and the kjk
/// it starts (which inherits the variable) use Vulkan alone. ReShade 6.6
/// and later crash in `dxgi.dll` when wgpu also sets up DirectX 12 to look
/// for graphics cards, before either program can draw; ReShade 5.8 does
/// not. Called first in `main`, before any window or thread is made.
pub fn vulkan_alone_under_reshade() {
    if std::env::var_os(WGPU_APIS).is_none() && !reshade_env().is_empty() {
        std::env::set_var(WGPU_APIS, "vulkan");
    }
}

/// The variables that make ReShade draw in kjk with the settings beside the
/// launcher. Every version of kjk has its own folder, so settings beside
/// `kjk.exe` would be gone after each update. ReShade's setup writes
/// `ReShade.ini` beside the program the player picks, and ReShade's Vulkan
/// layer draws only in a program whose folder has that file.
fn reshade_env() -> Vec<(&'static str, PathBuf)> {
    if !cfg!(windows) || std::env::var_os(RESHADE_FOLDER).is_some() {
        return Vec::new();
    }
    match std::env::current_exe() {
        Ok(exe) => exe.parent().map(reshade_beside).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// `reshade_env` for a launcher in `launcher_dir`.
fn reshade_beside(launcher_dir: &Path) -> Vec<(&'static str, PathBuf)> {
    if !launcher_dir.join("ReShade.ini").is_file() {
        return Vec::new();
    }
    vec![
        (RESHADE_FOLDER, launcher_dir.to_path_buf()),
        (RESHADE_ANY_PROGRAM, PathBuf::from("1")),
    ]
}

/// The command of `version` that starts the game with the mod in `folder`. It
/// prints one JSON object when it ends. `how` has the player's choices, which
/// an older kjk does not know.
pub fn try_command(
    version: &Installed,
    folder: &Path,
    how: Option<Playtest>,
    env: &[(&'static str, PathBuf)],
) -> Command {
    let mut command = Command::new(version.binary());
    command.args(["mod", "try", "--window", "--json", "--actor", "You"]);
    if let Some(Playtest { start, alone }) = how {
        command.args(["--start", start.key()]);
        if !alone {
            command.arg("--in-profile");
        }
    }
    command
        .arg("--")
        .arg(folder)
        .envs(env.iter().map(|(name, value)| (name, value)))
        .current_dir(&version.dir);
    command
}

/// Starts kjk or its save editor with the variables in `env`.
fn start(
    dir: &Path,
    program: &Path,
    args: &[String],
    env: &[(&'static str, PathBuf)],
) -> Result<Child, String> {
    let mut command = if cfg!(target_os = "macos") && install::is_app(program) {
        // A bare program, such as a build the player added from
        // `target/release`, runs directly below; `open` would show it in
        // Terminal.
        // -W waits until the app quits, so the child lives as long as kjk.
        // An app started by `open` gets its variables only through --env.
        let mut open = Command::new("open");
        open.arg("-W").arg("-n");
        for (name, value) in env {
            open.arg("--env").arg(format!("{name}={}", value.display()));
        }
        open.arg(program).arg("--args").args(args);
        open
    } else {
        let mut direct = Command::new(program);
        direct
            .args(args)
            .envs(env.iter().map(|(name, value)| (name, value)));
        direct
    };
    command
        .current_dir(dir)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", program.display()))
}

/// The programs that ran on this computer at one moment: where each one is,
/// and its name with its arguments.
pub struct Programs(Vec<(PathBuf, Vec<OsString>)>);

impl Programs {
    /// Looks at every program that runs now. This takes a moment.
    pub fn now() -> Programs {
        let about = ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet);
        let mut found = Vec::new();
        any_process(about, |process| {
            let exe = process.exe().map(real);
            found.extend(exe.map(|exe| (exe, process.cmd().to_vec())));
            false
        });
        Programs(found)
    }

    /// Whether kjk, its save editor or kjk Studio from `folder` ran.
    /// Programs named kjk from other folders do not count. The mod service of
    /// the launcher and of AI tools (`kjk mod`) counts too.
    pub fn any_in(&self, folder: &Path) -> bool {
        self.in_folder(folder, |_| true)
    }

    /// Whether the game, the save editor or kjk Studio from `folder` ran. A
    /// kjk that uses no saves does not count.
    pub fn game_or_editor_in(&self, folder: &Path) -> bool {
        self.in_folder(folder, |args| !uses_no_saves(args))
    }

    fn in_folder(&self, folder: &Path, counts: impl Fn(&[OsString]) -> bool) -> bool {
        let folder = real(folder);
        (self.0.iter()).any(|(exe, args)| is_installed_kjk(exe, &folder) && counts(args))
    }
}

/// Whether `args`, a program's name and its arguments, start a kjk that uses
/// no saves. This is `kjk mod`, or the second kjk that it starts to draw the
/// picture of a mod.
fn uses_no_saves(args: &[OsString]) -> bool {
    matches!(command_in(args), Some("mod" | "draw-preview"))
}

/// The options of kjk that go before its command and have a value.
const WITH_VALUE: [&str; 7] = [
    "--cmds",
    "--load",
    "--game",
    "--size",
    "--lighting",
    "--profile",
    "--bake",
];

/// The commands of kjk that open a window in which the player plays. A kjk
/// without a command does so too. Every other command is a tool.
const GAMES: [&str; 6] = ["play", "host", "join", "module", "setup", "run-trial"];

/// The command in `args`, a program's name and its arguments, such as `mod`.
fn command_in(args: &[OsString]) -> Option<&str> {
    let mut args = args.iter().skip(1).filter_map(|arg| arg.to_str());
    loop {
        match args.next()? {
            option if WITH_VALUE.contains(&option) => {
                args.next();
            }
            option if option.starts_with('-') => {}
            command => return Some(command),
        }
    }
}

/// kjk's variable for how long a run may take. Only a run without a window
/// has it, such as the trial of an AI.
const RUN_LIMIT: &str = "KJK_RUN_LIMIT=";

/// Whether a kjk with `args` and with the variables `env` shows a game in a
/// window.
fn shows_game(args: &[OsString], env: &[OsString]) -> bool {
    let hidden = args.iter().any(|arg| arg == "--headless")
        || (env.iter()).any(|var| var.to_str().is_some_and(|var| var.starts_with(RUN_LIMIT)));
    !hidden && command_in(args).is_none_or(|command| GAMES.contains(&command))
}

/// Whether a game is open: one that the player plays, or the trial of a mod.
/// It counts whoever started it, because the answer comes from the programs
/// that run now. It looks for the installed versions and for the builds that
/// the player added. This takes a moment, so the window asks on another
/// thread.
pub fn game_open(paths: &Paths) -> bool {
    let known = Known::new(paths);
    let about = ProcessRefreshKind::nothing()
        .with_exe(UpdateKind::OnlyIfNotSet)
        .with_cmd(UpdateKind::OnlyIfNotSet)
        .with_environ(UpdateKind::OnlyIfNotSet);
    any_process(about, |process| {
        let kjk = process.exe().is_some_and(|exe| known.is_kjk(&real(exe)));
        kjk && shows_game(process.cmd(), process.environ())
    })
}

/// Whether the program with the number `parent` has started another one that
/// still runs.
pub fn has_child(parent: u32) -> bool {
    let parent = sysinfo::Pid::from_u32(parent);
    any_process(ProcessRefreshKind::nothing(), |process| {
        process.parent() == Some(parent)
    })
}

/// Where the kjk programs are that this launcher can start.
struct Known {
    versions: PathBuf,
    /// The builds that the player added: a program, or an app of macOS.
    own: Vec<PathBuf>,
}

impl Known {
    fn new(paths: &Paths) -> Known {
        Known {
            versions: real(&paths.versions),
            own: (crate::own::list(paths).iter())
                .map(|build| real(&build.program))
                .collect(),
        }
    }

    fn is_kjk(&self, exe: &Path) -> bool {
        let own = || self.own.iter().any(|program| inside(exe, program));
        (is_installed_kjk(exe, &self.versions) && !is_editor(exe)) || own()
    }
}

/// `path` without links. The system can name a program by a path with links.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Whether a program of this computer runs that `counts` says yes to.
fn any_process(about: ProcessRefreshKind, counts: impl FnMut(&Process) -> bool) -> bool {
    let Ok(mut system) = System::new() else {
        return false;
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, about);
    system.processes().values().any(counts)
}

/// The programs of the save editor and of kjk Studio, and their apps of macOS.
const EDITORS: [&str; 2] = ["kjk-save-editor", "kjk-studio"];
const EDITOR_APPS: [&str; 2] = ["kjk save editor.app", "kjk studio.app"];

/// Whether the program at `exe` is the save editor or kjk Studio.
fn is_editor(exe: &Path) -> bool {
    let exe = comparable(exe);
    let named = |name: Option<&OsStr>, names: &[&str]| {
        let name = name.map(|name| name.to_string_lossy().to_ascii_lowercase());
        name.is_some_and(|name| names.contains(&name.as_str()))
    };
    named(exe.file_stem(), &EDITORS)
        || (exe.ancestors()).any(|folder| named(folder.file_name(), &EDITOR_APPS))
}

/// Whether the program at `exe` is kjk, its save editor or kjk Studio from a
/// version in `install_dir`. On macOS the program is inside `kjk.app` or the
/// app of the editor. kjk Studio has a kjk of its own, which counts too.
pub fn is_installed_kjk(exe: &Path, install_dir: &Path) -> bool {
    if !inside(exe, install_dir) {
        return false;
    }
    let stem = exe
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase());
    let bundled = exe.ancestors().any(|folder| {
        let name = folder.file_name().map(|name| name.to_string_lossy());
        matches!(name.as_deref(), Some("kjk.app" | "kjk Save Editor.app"))
    });
    stem.as_deref() == Some("kjk") || is_editor(exe) || bundled
}

/// Opens a folder in the system's file manager. A test only notes the folder
/// in `OPENED`, because a file manager is a real window.
pub fn open_folder(path: &Path) {
    // A whole path starts with no dash, so the file manager takes no name of
    // a folder for an option.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(test)]
    tests::OPENED.lock().unwrap().push(path);
    // A slow drive must not stop the window.
    #[cfg(not(test))]
    std::thread::spawn(move || {
        let _ = std::fs::create_dir_all(&path);
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let _ = Command::new(program).arg(path).spawn();
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::helper::{Kind, Program};
    use crate::my_mods::Start;
    use std::sync::Mutex;

    /// The folders that the launcher opened during the tests.
    pub(crate) static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// Makes this test program wait as a game does. Without the variable the
    /// test below does nothing.
    #[cfg(unix)]
    const AS_GAME: &str = "KJK_TEST_AS_GAME";

    /// The game of `game_at`. `kjk join` opens a game, and this test program
    /// takes the word for the name of the tests that it runs.
    #[cfg(unix)]
    #[test]
    fn a_game_to_join() {
        if std::env::var_os(AS_GAME).is_some() {
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }

    /// Starts a game whose program is `kjk` in the folder `version`. The
    /// program is a copy of this test program, because the system must know
    /// it by that path. It ends when nobody has it any more.
    #[cfg(unix)]
    pub(crate) fn game_at(version: &Path) -> Program {
        std::fs::create_dir_all(version).unwrap();
        let program = version.join("kjk");
        std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let mut command = Command::new(program);
        command
            .arg("join")
            .env(AS_GAME, "1")
            .stdout(std::process::Stdio::null());
        Program::start(command, Kind::Helper).unwrap()
    }

    /// Launcher folders in a fresh temporary folder.
    fn scratch(name: &str) -> Paths {
        let root =
            std::env::temp_dir().join(format!("kjk-launcher-play-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("kjk-engine")).unwrap();
        Paths::at(root)
    }

    #[test]
    fn only_kjk_from_the_install_folder_counts() {
        let install = Path::new("/home/p/kjk/versions");
        let cases = [
            ("/home/p/kjk/versions/0.19.0/kjk", true),
            ("/home/p/kjk/versions/0.19.0/kjk-save-editor", true),
            ("/home/p/kjk/versions/0.18.5/kjk.exe", true),
            (
                "/home/p/kjk/versions/0.19.0/kjk.app/Contents/MacOS/kjk",
                true,
            ),
            (
                "/home/p/kjk/versions/0.19.0/kjk Save Editor.app/Contents/MacOS/save_editor",
                true,
            ),
            ("/home/p/code/kjk/target/debug/kjk", false),
            ("/usr/local/bin/kjk", false),
            ("/home/p/kjk/versions/0.19.0/ffmpeg", false),
            ("/home/p/kjk/versions-old/0.19.0/kjk", false),
            ("/home/p/kjk/versions/0.27.0/studio/kjk-studio", true),
            ("/home/p/kjk/versions/0.27.0/studio/kjk-studio.exe", true),
            ("/home/p/kjk/versions/0.27.0/studio/kjk", true),
            (
                "/home/p/kjk/versions/0.27.0/studio/kjk Studio.app/Contents/MacOS/kjk-studio",
                true,
            ),
            ("/home/p/code/kjk/target/release/kjk-studio", false),
        ];
        for (exe, expected) in cases {
            assert_eq!(is_installed_kjk(Path::new(exe), install), expected, "{exe}");
        }
    }

    #[test]
    fn kjk_mod_and_the_pictures_of_mods_use_no_saves() {
        let cases: [(&[&str], bool); 6] = [
            (&["kjk", "mod", "serve"], true),
            (&["kjk", "--profile", "p", "draw-preview", "saber"], true),
            (&["kjk", "--profile", "p", "run-trial", "saber", "1"], false),
            (&["kjk"], false),
            (&["kjk", "--game", "mod"], false),
            (&[], false),
        ];
        for (args, expected) in cases {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            assert_eq!(uses_no_saves(&args), expected, "{args:?}");
        }
    }

    /// kjk's variable for a run without a window.
    const LIMITED: &str = "KJK_RUN_LIMIT=180";

    #[test]
    fn only_a_kjk_with_a_window_shows_a_game() {
        let cases: [(&[&str], &str, bool); 12] = [
            (&["kjk"], "", true),
            (&["kjk", "--game", "tsl"], "", true),
            (&["kjk", "--game", "mod", "module", "end_m01aa"], "", true),
            (&["kjk", "join", "ABCD"], "", true),
            (
                &["kjk", "--profile", "p", "run-trial", "saber", "1"],
                "",
                true,
            ),
            (
                &["kjk", "--profile", "p", "run-trial", "saber", "1"],
                LIMITED,
                false,
            ),
            (&["kjk", "--headless", "module", "end_m01aa"], "", false),
            (&["kjk", "mod", "serve"], "", false),
            // This waits for its game, which is a program of its own.
            (&["kjk", "mod", "try", "--window", "--", "saber"], "", false),
            (
                &["kjk", "--profile", "p", "draw-preview", "saber"],
                "",
                false,
            ),
            (&["kjk", "installs", "--json"], "", false),
            (&["kjk", "lighting", "download"], "", false),
        ];
        for (args, var, expected) in cases {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            let env = [OsString::from("HOME=/home/p"), OsString::from(var)];
            assert_eq!(shows_game(&args, &env), expected, "{args:?} {var}");
        }
    }

    #[test]
    fn a_game_comes_from_a_version_or_from_an_added_build() {
        let known = Known {
            versions: "/home/p/kjk/versions".into(),
            own: vec![
                "/code/target/release/kjk-dev".into(),
                "/apps/kjk.app".into(),
            ],
        };
        for (exe, expected) in [
            ("/home/p/kjk/versions/0.26.0/kjk", true),
            (
                "/home/p/kjk/versions/0.26.0/kjk.app/Contents/MacOS/kjk",
                true,
            ),
            ("/home/p/kjk/versions/0.26.0/kjk-save-editor", false),
            (
                "/home/p/kjk/versions/0.26.0/kjk Save Editor.app/Contents/MacOS/save_editor",
                false,
            ),
            ("/home/p/kjk/versions/0.27.0/studio/kjk-studio", false),
            (
                "/home/p/kjk/versions/0.27.0/studio/kjk Studio.app/Contents/MacOS/kjk-studio",
                false,
            ),
            // The game that kjk Studio starts is a game.
            ("/home/p/kjk/versions/0.27.0/studio/kjk", true),
            ("/code/target/release/kjk-studio", false),
            ("/code/target/release/kjk-dev", true),
            ("/apps/kjk.app/Contents/MacOS/kjk", true),
            ("/code/target/release/kjk", false),
            ("/usr/local/bin/kjk", false),
        ] {
            assert_eq!(known.is_kjk(Path::new(exe)), expected, "{exe}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn no_way_to_start_a_game_works_while_one_is_open() {
        let paths = scratch("open");
        // Nothing here starts this build, which would do nothing.
        let next = paths.root.join("kjk-next");
        std::fs::write(&next, "#!/bin/sh\nexit 0\n").unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&next, mode).unwrap();
        let mut config = Config {
            current: Some(crate::own::add(&paths, "next", &next).unwrap()),
            ..Config::default()
        };
        assert!(!game_open(&paths));
        let mut game = game_at(&paths.versions.join("v0.19.0"));
        assert!(game_open(&paths));
        for offered in [false, true] {
            // Steam starts the launcher while a trial from before is open.
            match play_now(&paths, &mut config, offered) {
                PlayNow::NeedsWindow(why) => assert_eq!(why, ALREADY_OPEN),
                PlayNow::Started(_) => panic!("two games are open"),
            }
        }
        for started in [
            play(&paths, &mut config, &[]),
            begin(&paths, &config, &["join".into()]),
        ] {
            assert_eq!(started.err().as_deref(), Some(ALREADY_OPEN));
        }
        assert!(config.launched.is_empty(), "it did not start");
        game.end();
        assert!(!game_open(&paths), "nothing keeps Play from working");
        let _ = std::fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn no_folder_reads_as_an_option_of_a_program() {
        open_folder(Path::new("-odd folder"));
        let whole = std::env::current_dir().unwrap().join("-odd folder");
        assert!(OPENED.lock().unwrap().contains(&whole));

        let version = Installed {
            tag: "v0.26.0".into(),
            published_at: None,
            prerelease: false,
            installed_at: String::new(),
            dir: "/kjk/0.26.0".into(),
            adopted: false,
            program: None,
        };
        let playtest = |start, alone| Some(Playtest { start, alone });
        for (how, words) in [
            // An older kjk knows no choices.
            (None, &[][..]),
            (
                playtest(Start::NewGame, false),
                &["--start", "new-game", "--in-profile"],
            ),
            (playtest(Start::TestArea, true), &["--start", "test-area"]),
        ] {
            let command = try_command(&version, Path::new("-odd"), how, &[]);
            let args: Vec<&OsStr> = command.get_args().collect();
            let same = ["mod", "try", "--window", "--json", "--actor", "You"];
            assert_eq!(args, [&same, words, &["--", "-odd"]].concat());
        }
    }

    #[test]
    fn reshade_settings_beside_the_launcher_are_used() {
        let dir = scratch("reshade").root;
        assert_eq!(reshade_beside(&dir), Vec::new());
        std::fs::write(dir.join("ReShade.ini"), "").unwrap();
        assert_eq!(
            reshade_beside(&dir),
            vec![
                (RESHADE_FOLDER, dir.clone()),
                (RESHADE_ANY_PROGRAM, PathBuf::from("1")),
            ]
        );
    }

    #[test]
    fn play_now_needs_the_window_without_a_version() {
        let paths = scratch("none");
        let mut config = Config::default();
        assert!(matches!(
            play_now(&paths, &mut config, false),
            PlayNow::NeedsWindow(_)
        ));
    }

    /// The computer went off while a new kjk took the place of this one.
    #[test]
    fn play_now_finds_a_version_that_an_install_moved_away() {
        let paths = scratch("moved-away");
        let version = crate::studio::tests::version_in(&paths, "v0.19.0");
        std::fs::rename(&version.dir, paths.versions.join("0.19.0.replaced")).unwrap();
        assert!(install::installed(&paths).is_empty());
        let mut config = Config {
            current: Some(version.tag.clone()),
            ..Config::default()
        };
        let PlayNow::NeedsWindow(why) = play_now(&paths, &mut config, true) else {
            panic!("a new version is offered");
        };
        assert_eq!(why, UPDATE_OFFERED);
        assert!(version.dir.exists());
        let _ = std::fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn play_now_needs_the_window_when_the_folder_is_gone() {
        let paths = scratch("gone");
        let mut config = Config {
            current: Some("v0.19.0".into()),
            ..Config::default()
        };
        assert!(matches!(
            play_now(&paths, &mut config, false),
            PlayNow::NeedsWindow(_)
        ));
    }
}
