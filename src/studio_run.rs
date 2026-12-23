//! Opening kjk Studio. It is a program of its own, and it stays open after
//! the launcher. A second start hands its mod to the kjk Studio that runs, and
//! ends without an error.

use crate::config::{self, Config, Paths};
use crate::helper::{Kind, Program};
use crate::install::Installed;
use crate::{launch, log, this_launcher};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// How long after its start an error of kjk Studio is an error of the start.
const WATCHED: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 15 });

/// How the first seconds of kjk Studio went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum First {
    /// It still runs, or it handed its mod to the one that runs.
    Well,
    /// It ended with an error. The file has what it wrote, when it wrote
    /// something.
    Failed(Option<PathBuf>),
    /// The system could not start it, for this reason.
    NotStarted(String),
}

/// The variables for kjk Studio: those of the game, and where the launcher,
/// kjk's folder and the player's mods are.
pub fn env(paths: &Paths, config: &Config) -> Vec<(&'static str, PathBuf)> {
    let mut env = launch::play_env(config);
    if let Some(kjk) = &paths.kjk_data {
        env.retain(|(name, _)| *name != "KJK_HOME");
        env.push(("KJK_HOME", whole(kjk)));
        env.push((config::PROJECTS, whole(&config::projects(kjk))));
    }
    env.extend(this_launcher::path().map(|path| ("KJK_LAUNCHER", path)));
    env
}

/// `path` for a program that starts in another folder.
fn whole(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The command that opens the kjk Studio `program` of `version`, with the mod
/// in the folder `project` when there is one.
pub fn command(
    version: &Installed,
    program: &Path,
    project: Option<&Path>,
    env: Vec<(&'static str, PathBuf)>,
) -> Command {
    let mut command = Command::new(program);
    if let Some(project) = project {
        // What comes after `--` is no option of kjk Studio.
        command.arg("--").arg(whole(project));
    }
    command.envs(env).current_dir(&version.dir);
    command
}

/// The file with what kjk Studio writes, in the launcher's folder `root`.
pub fn log_in(root: &Path) -> PathBuf {
    log::file_in(root).with_file_name("studio.log")
}

/// Starts `command` with its output in the file `log`, and tells how its first
/// seconds went. This returns when kjk Studio ended.
pub fn run(mut command: Command, log: &Path, tell: impl FnOnce(First)) {
    let before = match output(&mut command, log) {
        Ok(before) => Some(before),
        Err(e) => {
            log::line(format!("studio: no log in {}: {e}", log.display()));
            None
        }
    };
    let mut studio = match Program::start(command, Kind::Game) {
        Ok(studio) => studio,
        Err(e) => return tell(First::NotStarted(e.to_string())),
    };
    let Some(end) = studio.wait(WATCHED) else {
        tell(First::Well);
        // The system keeps a program that ended until someone asks how.
        let _ = studio.child.wait();
        return;
    };
    log::line(format!("studio: ended early, {end}"));
    tell(if end.success() {
        First::Well
    } else {
        let wrote = before.is_some_and(|before| size(log) > before);
        First::Failed(wrote.then(|| log.to_path_buf()))
    });
}

/// Lets `command` write into the file `log`, after a line that names the
/// command. Returns how long the file was before the command wrote.
fn output(command: &mut Command, log: &Path) -> io::Result<u64> {
    if let Some(dir) = log.parent() {
        fs::create_dir_all(dir)?;
    }
    log::start_again(log);
    let mut file = File::options().create(true).append(true).open(log)?;
    log::entry(&mut file, &format!("{command:?}"))?;
    let errors = file.try_clone()?;
    command.stdin(Stdio::null()).stdout(file).stderr(errors);
    Ok(size(log))
}

fn size(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |about| about.len())
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use crate::studio::tests::{packed_program, version_in};
    use std::sync::mpsc;
    use std::time::Instant;

    /// Makes the program `file`, which runs the shell lines `lines`. It is a
    /// link to `tests/stub_script.sh`.
    pub(crate) fn script_at(file: &Path, lines: &str) {
        let shared = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_script.sh");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut beside = file.as_os_str().to_owned();
        beside.push(".lines");
        fs::write(beside, lines).unwrap();
        let _ = fs::remove_file(file);
        std::os::unix::fs::symlink(shared, file).unwrap();
    }

    /// A stand-in for kjk Studio in `dir`. It writes its arguments and its
    /// variables into the file `starts` there, and then runs the line `then`.
    pub(crate) fn stand_in(dir: &Path, then: &str) -> PathBuf {
        let starts = dir.join("starts");
        let lines = [
            format!("exec 3>> '{}'", starts.display()),
            "if [ \"$1\" = -- ]; then shift; fi".to_string(),
            "echo \"open $# $1\" >&3".to_string(),
            "echo \"in $PWD\" >&3".to_string(),
            "env | grep '^KJK_' | sort >&3".to_string(),
            "exec 3>&-".to_string(),
            then.to_string(),
        ];
        let program = dir.join(packed_program());
        script_at(&program, &lines.join("\n"));
        program
    }

    fn scratch(name: &str) -> (Paths, Installed) {
        let root =
            std::env::temp_dir().join(format!("kjk-studio-run-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut paths = Paths::at(root.join("launcher"));
        paths.kjk_data = Some(root.join("kjk"));
        let version = version_in(&paths, "v0.27.0");
        (paths, version)
    }

    /// Runs the kjk Studio that does `then`, and returns how its first seconds
    /// went and how long the launcher took to say so.
    fn first(paths: &Paths, version: &Installed, then: &str) -> (First, Duration) {
        let program = stand_in(&version.dir, then);
        let command = command(version, &program, None, Vec::new());
        let (tx, told) = mpsc::channel();
        let start = Instant::now();
        let log = log_in(&paths.root);
        std::thread::spawn(move || run(command, &log, move |first| drop(tx.send(first))));
        let first = told.recv_timeout(Duration::from_secs(20)).unwrap();
        (first, start.elapsed())
    }

    #[test]
    fn only_an_error_in_the_first_seconds_is_a_failed_start() {
        let (paths, version) = scratch("first");
        let log = log_in(&paths.root);
        for (then, wanted) in [
            ("exit 0", First::Well),
            (
                "echo no window >&2; exit 1",
                First::Failed(Some(log.clone())),
            ),
            ("exit 1", First::Failed(None)),
            ("kill -9 $$", First::Failed(None)),
        ] {
            let (first, took) = first(&paths, &version, then);
            assert_eq!(first, wanted, "{then}");
            assert!(took < WATCHED, "{then}: {took:?}");
        }
        assert!(fs::read_to_string(&log).unwrap().contains("no window"));
        // An error after that is not one of the start.
        let late = format!("sleep {}; exit 1", WATCHED.as_secs() + 1);
        let (first, took) = first(&paths, &version, &late);
        assert_eq!(first, First::Well);
        assert!(took >= WATCHED, "{took:?}");
    }

    #[test]
    fn a_program_that_cannot_start_says_why() {
        let (paths, version) = scratch("not-started");
        let command = command(&version, &version.dir.join("gone"), None, Vec::new());
        let (tx, told) = mpsc::channel();
        run(command, &log_in(&paths.root), move |first| {
            drop(tx.send(first));
        });
        let first = told.recv().unwrap();
        assert!(matches!(first, First::NotStarted(_)), "{first:?}");
    }

    #[test]
    fn studio_gets_the_mod_and_the_folders_as_whole_paths() {
        let (paths, version) = scratch("env");
        let kjk = paths.kjk_data.clone().unwrap();
        let config = Config {
            skip_splash: true,
            ..Config::default()
        };
        let env = env(&paths, &config);
        for (name, value) in [
            ("KJK_HOME", kjk.clone()),
            ("KJK_STUDIO_PROJECTS", config::projects(&kjk)),
            ("KJK_LAUNCHER", std::env::current_exe().unwrap()),
            ("KJK_NO_SPLASH", PathBuf::from("1")),
        ] {
            let found: Vec<_> = env.iter().filter(|(known, _)| *known == name).collect();
            assert_eq!(found, [&(name, value)], "{name}");
        }
        let program = stand_in(&version.dir, "exit 0");
        let command = command(&version, &program, Some(Path::new("-odd mod")), env);
        // kjk Studio reads what comes after `--` as no option of its own.
        assert_eq!(command.get_args().next(), Some("--".as_ref()));
        run(command, &log_in(&paths.root), |first| {
            assert_eq!(first, First::Well);
        });
        let starts = fs::read_to_string(version.dir.join("starts")).unwrap();
        let project = std::env::current_dir().unwrap().join("-odd mod");
        let first = format!("open 1 {}\nin ", project.display());
        assert!(starts.starts_with(&first), "{starts}");
        assert!(starts.contains(&format!("\nKJK_HOME={}\n", kjk.display())));
    }
}
