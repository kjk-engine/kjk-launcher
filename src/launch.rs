//! Starting kjk (and its save editor), and telling whether it runs.

use crate::backup;
use crate::config::{Config, Paths};
use crate::install::{self, Installed};
use crate::kjk_report;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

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
            sentence,
            update_offered: offered,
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
/// is missing, or the backup failed.
pub fn play_now(paths: &Paths, config: &mut Config, offered: bool) -> PlayNow {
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
    if offered {
        return PlayNow::NeedsWindow(
            "A new version of kjk is available. Update or skip it, then press Play.".into(),
        );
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

/// Starts the current version with `args`. Before a version's first start
/// the saves are backed up; if that fails, kjk is not started.
pub fn play(paths: &Paths, config: &mut Config, args: &[String]) -> Result<Started, String> {
    let version = current(paths, config)?;
    let tag = version.tag.clone();
    let mut taken = None;
    if !config.launched.contains(&tag) {
        if config.backup_before_new_version {
            taken = backup::create(paths, &format!("before-{tag}"))?;
            backup::prune(paths, config.keep_backups);
        }
        config.launched.push(tag.clone());
        config.save(paths)?;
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

/// The command `kjk mod <what>` of `version` for the mod in `folder`. It
/// prints one JSON object when it ends.
pub fn mod_command(
    version: &Installed,
    what: &str,
    folder: &Path,
    more: &[&str],
    env: &[(&'static str, PathBuf)],
) -> Command {
    let mut command = Command::new(version.binary());
    command
        .args(["mod", what])
        .arg(folder)
        .args(more)
        .args(["--json", "--actor", "You"])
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

/// Whether a version of kjk installed in `install_dir`, or its save editor,
/// is running. Programs named kjk that run from other folders do not count.
/// The mod service of the launcher and of AI tools (`kjk mod`) counts too.
pub fn kjk_running(install_dir: &Path) -> bool {
    runs(install_dir, |_| true)
}

/// Whether the game or the save editor of a version in `install_dir` is
/// running. A kjk that uses no saves does not count.
pub fn game_or_editor_running(install_dir: &Path) -> bool {
    runs(install_dir, |args| !uses_no_saves(args))
}

/// Whether `args`, a program's name and its arguments, start a kjk that uses
/// no saves. This is `kjk mod`, or the second kjk that it starts to draw the
/// picture of a mod: `kjk --profile <file> draw-preview <folder>`.
fn uses_no_saves(args: &[OsString]) -> bool {
    match args.get(1..) {
        Some([command, ..]) if command == "mod" => true,
        Some([profile, _, command, ..]) => profile == "--profile" && command == "draw-preview",
        _ => false,
    }
}

/// Whether kjk or its save editor from `install_dir` runs with arguments
/// that `counts` says yes to.
fn runs(install_dir: &Path, counts: impl Fn(&[OsString]) -> bool) -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut system) = System::new() else {
        return false;
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet),
    );
    let install_dir = install_dir
        .canonicalize()
        .unwrap_or_else(|_| install_dir.to_path_buf());
    system
        .processes()
        .values()
        .filter(|process| counts(process.cmd()))
        .filter_map(|process| process.exe())
        .any(|exe| is_installed_kjk(exe, &install_dir))
}

/// Whether the program at `exe` is kjk or its save editor from a version
/// in `install_dir`. On macOS the program is inside `kjk.app` or
/// `kjk Save Editor.app`.
pub fn is_installed_kjk(exe: &Path, install_dir: &Path) -> bool {
    if !exe.starts_with(install_dir) {
        return false;
    }
    let stem = exe
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase());
    let named = matches!(stem.as_deref(), Some("kjk" | "kjk-save-editor"));
    let bundled = exe.ancestors().any(|folder| {
        let name = folder.file_name().map(|name| name.to_string_lossy());
        matches!(name.as_deref(), Some("kjk.app" | "kjk Save Editor.app"))
    });
    named || bundled
}

/// Opens a folder in the system's file manager. A test only notes the folder
/// in `OPENED`, because a file manager is a real window.
pub fn open_folder(path: &Path) {
    #[cfg(test)]
    tests::OPENED.lock().unwrap().push(path.to_path_buf());
    #[cfg(not(test))]
    {
        let _ = std::fs::create_dir_all(path);
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let _ = Command::new(program).arg(path).spawn();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The folders that the launcher opened during the tests.
    pub(crate) static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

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
