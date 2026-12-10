//! Starting kjk, its save editor and its level editor, and telling whether
//! one of them runs.

use crate::backup;
use crate::config::{Config, Paths};
use crate::install::{self, Installed};
use crate::kjk_report;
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

/// `kjk-launcher --play`: starts the selected version and waits until kjk
/// exits. `Err` carries the sentence the window opens with when the player
/// is needed first.
pub fn from_steam() -> Result<(), String> {
    let (paths, mut config) = crate::config::open()?;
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
            let _ = child.wait();
            Ok(())
        }
        PlayNow::NeedsWindow(sentence) => Err(sentence),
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
    let taken = first_start(paths, config, &version.tag)?;
    let mut env = game_env(config);
    env.extend(reshade_env());
    let child = start(&version.dir, &version.exe(), args, &env, true)?;
    Ok(Started {
        tag: version.tag,
        backup: taken,
        child,
    })
}

pub fn save_editor(paths: &Paths, config: &Config) -> Result<(), String> {
    let version = current(paths, config)?;
    let editor = version.editor().ok_or("this version has no save editor")?;
    start(
        &version.dir,
        &editor,
        &[],
        &crate::config::program_env(),
        false,
    )
    .map(drop)
}

/// Starts the level editor of the current version from its own folder.
/// Before the version's first start the saves are backed up, as for Play,
/// because the editor's kjk can write saves and settings. ReShade's
/// variables are left out. ReShade is for playing, and its loading check
/// would make it draw over the editor's own window.
pub fn level_editor(paths: &Paths, config: &mut Config) -> Result<Option<PathBuf>, String> {
    let version = current(paths, config)?;
    let program = version
        .sdk()
        .ok_or("This version has no level editor installed.")?;
    let backup = first_start(paths, config, &version.tag)?;
    let sdk_dir = crate::sdk::folder(&version.dir);
    start(&sdk_dir, &program, &[], &game_env(config), false)?;
    Ok(backup)
}

/// The backup taken before `tag` starts for the first time, when the
/// player wants one. Marks `tag` as started.
fn first_start(paths: &Paths, config: &mut Config, tag: &str) -> Result<Option<PathBuf>, String> {
    if config.launched.iter().any(|started| started == tag) {
        return Ok(None);
    }
    let mut taken = None;
    if config.backup_before_new_version {
        taken = backup::create(paths, &format!("before-{tag}"))?;
        backup::prune(paths, config.keep_backups);
    }
    config.launched.push(tag.to_string());
    config.save(paths)?;
    Ok(taken)
}

/// The variables the launcher passes to kjk and its level editor. They are
/// `config::program_env()`, and `KJK_NO_SPLASH=1` when the player skips the
/// splash screen.
fn game_env(config: &Config) -> Vec<(&'static str, PathBuf)> {
    let mut env = crate::config::program_env();
    if config.skip_splash {
        // Passed as an environment variable rather than `--no-splash` so older
        // kjk versions that predate the flag still start without error.
        env.push(("KJK_NO_SPLASH", PathBuf::from("1")));
    }
    env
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

/// Starts kjk or one of its editors with the variables in `env`, in the
/// working folder `dir`. With `wait` on macOS, the child that starts an app
/// lives as long as the app does.
fn start(
    dir: &Path,
    program: &Path,
    args: &[String],
    env: &[(&'static str, PathBuf)],
    wait: bool,
) -> Result<Child, String> {
    let mut command = if cfg!(target_os = "macos") && install::is_app(program) {
        // A bare program, such as a build the player added from
        // `target/release`, runs directly below; `open` would show it in
        // Terminal.
        // -W waits until the app quits, so the child lives as long as kjk.
        // An app started by `open` gets its variables only through --env.
        let mut open = Command::new("open");
        if wait {
            open.arg("-W");
        }
        open.arg("-n");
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

/// Whether kjk, its save editor or its level editor from a version in
/// `install_dir` is running. Programs named kjk that run from other folders
/// do not count.
pub fn kjk_running(install_dir: &Path) -> bool {
    runs_from(&running_programs(), install_dir)
}

/// The programs that run now, by their canonical paths. A path that cannot
/// be made canonical is kept as the system gave it.
pub fn running_programs() -> Vec<PathBuf> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    system
        .processes()
        .values()
        .filter_map(|process| process.exe())
        .map(|exe| exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf()))
        .collect()
}

/// Whether one of `programs` is kjk, its save editor or its level editor
/// from `dir` (`is_installed_kjk`). `dir` is made canonical first, as
/// `running_programs` makes the programs' paths.
pub fn runs_from(programs: &[PathBuf], dir: &Path) -> bool {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    programs.iter().any(|exe| is_installed_kjk(exe, &dir))
}

/// Whether the program at `exe` is kjk, its save editor or its level editor
/// from a version in `install_dir`. On macOS the program is inside
/// `kjk.app`, `kjk Save Editor.app` or `KJK-SDK.app`. The level editor's own
/// kjk counts too, because it is named kjk.
pub fn is_installed_kjk(exe: &Path, install_dir: &Path) -> bool {
    if !exe.starts_with(install_dir) {
        return false;
    }
    let stem = exe
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase());
    let named = matches!(stem.as_deref(), Some("kjk" | "kjk-save-editor" | "kjk-sdk"));
    let bundled = exe.ancestors().any(|folder| {
        let name = folder.file_name().map(|name| name.to_string_lossy());
        matches!(
            name.as_deref(),
            Some("kjk.app" | "kjk Save Editor.app" | "KJK-SDK.app")
        )
    });
    named || bundled
}

/// Opens a folder in the system's file manager.
pub fn open_folder(path: &Path) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
            ("/home/p/kjk/versions/0.26.0/sdk/kjk-sdk", true),
            ("/home/p/kjk/versions/0.26.0/sdk/kjk-sdk.exe", true),
            ("/home/p/kjk/versions/0.26.0/sdk/kjk", true),
            (
                "/home/p/kjk/versions/0.26.0/sdk/KJK-SDK.app/Contents/MacOS/kjk-sdk",
                true,
            ),
            (
                "/home/p/kjk/versions/0.26.0/sdk/kjk.app/Contents/MacOS/kjk",
                true,
            ),
            ("/home/p/code/kjk/target/release/kjk-sdk", false),
            (
                "/home/p/kjk/versions/0.26.0/sdk/data/lights/fittings.toml",
                false,
            ),
        ];
        for (exe, expected) in cases {
            assert_eq!(is_installed_kjk(Path::new(exe), install), expected, "{exe}");
        }
    }

    /// A program is found under a folder named by a path that is not
    /// canonical, such as the temporary folder on macOS (`/var` is a link
    /// to `/private/var`).
    #[test]
    fn running_programs_are_matched_by_canonical_paths() {
        let paths = scratch("canonical");
        let sdk = paths.versions.join("0.26.0").join("sdk");
        std::fs::create_dir_all(&sdk).unwrap();
        let editor = sdk.join("kjk-sdk");
        std::fs::write(&editor, "").unwrap();
        let programs = [editor.canonicalize().unwrap()];
        assert!(runs_from(&programs, &paths.versions));
        assert!(runs_from(&programs, &sdk));
        assert!(!runs_from(&programs, &paths.backups));
    }

    #[test]
    fn level_editor_needs_an_installed_editor() {
        let paths = scratch("no-sdk");
        let dir = paths.versions.join("0.26.0");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("kjk-launcher.json"), r#"{"tag":"v0.26.0"}"#).unwrap();
        let mut config = Config {
            current: Some("v0.26.0".into()),
            ..Config::default()
        };
        assert_eq!(
            level_editor(&paths, &mut config),
            Err("This version has no level editor installed.".to_string())
        );
        assert!(config.launched.is_empty());
    }

    #[test]
    fn programs_get_the_folder_variables_but_not_reshade() {
        for skip_splash in [false, true] {
            let config = Config {
                skip_splash,
                ..Config::default()
            };
            let env = game_env(&config);
            assert!(env.iter().all(|(name, _)| !name.starts_with("RESHADE")));
            assert_eq!(
                env.iter().any(|(name, _)| *name == "KJK_NO_SPLASH"),
                skip_splash
            );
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
