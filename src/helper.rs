//! The programs that the launcher starts to help it: the mod service, the
//! checks of kjk, and the commands that make a picture or a package. All of
//! them start here and end here, each one together with the programs that it
//! started, so that none stays behind.
//!
//! On macOS and Linux each program gets a process group of its own, and the
//! launcher ends the group. On Windows each program gets a job object.
//! Windows ends the programs of a helper's job when the launcher ends, also
//! after a crash.

use std::io;
use std::process::{Child, Command, ExitStatus};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

/// How often a thread looks whether a program ended.
const TICK: Duration = Duration::from_millis(20);

/// How long the launcher waits at its end for programs that start just then.
const PATIENCE: Duration = Duration::from_secs(3);

/// What a program is to the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It only helps the launcher, so it ends with the launcher.
    Helper,
    /// It is a game that the player plays. It stays open after the launcher.
    Game,
}

/// What `mutex` has. A thread that panicked with the lock changes nothing,
/// because no code here panics between two changes that belong together.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something that happens once, and for which other threads can wait.
#[derive(Clone, Default)]
pub struct Signal(Arc<(Mutex<bool>, Condvar)>);

impl Signal {
    pub fn give(&self) {
        self.give_after(|| {});
    }

    /// Runs `last` and gives the signal. Nothing that `unless_given` runs can
    /// come between the two.
    fn give_after(&self, last: impl FnOnce()) {
        let (given, changed) = &*self.0;
        let mut given = lock(given);
        if !*given {
            last();
            *given = true;
            changed.notify_all();
        }
    }

    /// Runs `act` when nobody gave the signal yet.
    fn unless_given(&self, act: impl FnOnce()) {
        let given = lock(&self.0 .0);
        if !*given {
            act();
        }
    }

    pub fn given(&self) -> bool {
        *lock(&self.0 .0)
    }

    /// Waits for the signal, for at most `limit`. Returns whether it came.
    pub fn wait(&self, limit: Duration) -> bool {
        let (given, changed) = &*self.0;
        let waited = changed.wait_timeout_while(lock(given), limit, |given| !*given);
        *waited.unwrap_or_else(PoisonError::into_inner).0
    }
}

/// Waits until each of `signals` came, for at most `limit` together.
pub fn wait_for_all(signals: &[Signal], limit: Duration) -> bool {
    let end = Instant::now() + limit;
    (signals.iter()).all(|signal| signal.wait(end.saturating_duration_since(Instant::now())))
}

/// A program and every program that it started.
struct Group {
    system: system::Group,
    /// The program ended and the launcher read how. The system can use its
    /// number for another program after that.
    gone: Signal,
}

impl Group {
    fn end(&self) {
        self.gone.unless_given(|| self.system.end());
    }
}

/// Ends a program from another thread than the one that waits for it.
#[derive(Clone)]
pub struct Ender {
    group: Arc<Group>,
    /// The number that the system uses for the program.
    pub number: u32,
}

impl Ender {
    /// Ends the program and every program that it started. Does not wait.
    pub fn end(&self) {
        self.group.end();
    }

    /// The signal that the program is gone.
    pub fn gone(&self) -> Signal {
        self.group.gone.clone()
    }
}

/// A program that the launcher started.
pub struct Program {
    pub child: Child,
    kind: Kind,
    group: Arc<Group>,
}

impl Program {
    /// Starts `command`. A helper does not start any more once the launcher
    /// closes.
    pub fn start(command: Command, kind: Kind) -> io::Result<Program> {
        OWNER.start(command, kind)
    }

    pub fn ender(&self) -> Ender {
        Ender {
            group: self.group.clone(),
            number: self.child.id(),
        }
    }

    /// How the program ended, or `None` while it runs. What a helper started
    /// ends with it, because it can keep the output of the helper open.
    pub fn ended(&mut self) -> Option<ExitStatus> {
        let status = self.child.try_wait().ok().flatten()?;
        // The system keeps the number of a group while one of its programs
        // runs. Right after the end of the last one it uses the number for
        // nothing else yet.
        self.group.gone.give_after(|| {
            if self.kind == Kind::Helper {
                self.group.system.end();
            }
        });
        Some(status)
    }

    /// Waits for the end of the program, for at most `limit`.
    pub fn wait(&mut self, limit: Duration) -> Option<ExitStatus> {
        let started = Instant::now();
        loop {
            let status = self.ended();
            if status.is_some() || started.elapsed() >= limit {
                return status;
            }
            std::thread::sleep(TICK);
        }
    }

    /// Ends the program and every program that it started, and waits until
    /// the program is gone.
    pub fn end(&mut self) -> Option<ExitStatus> {
        self.group.end();
        self.wait(PATIENCE)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        if self.kind == Kind::Helper {
            self.end();
        }
    }
}

/// Every helper of this launcher.
static OWNER: Owner = Owner::new();

/// Ends every helper, and lets none start after that. The launcher calls it
/// right before it ends.
pub fn end_all() {
    OWNER.end_all();
}

/// Lets the launcher end its helpers first when the terminal, Steam or the
/// system asks it to end, such as with Ctrl+C. A helper has a process group of
/// its own, so it does not get that signal by itself. On Windows the jobs of
/// the helpers do this.
pub fn end_on_signals() {
    #[cfg(unix)]
    system::on_end_signal(end_all);
}

struct Owner {
    helpers: Mutex<Helpers>,
    started: Condvar,
}

struct Helpers {
    closed: bool,
    /// How many threads start a helper now.
    starting: usize,
    running: Vec<Weak<Group>>,
}

impl Owner {
    const fn new() -> Owner {
        Owner {
            helpers: Mutex::new(Helpers {
                closed: false,
                starting: 0,
                running: Vec::new(),
            }),
            started: Condvar::new(),
        }
    }

    fn start(&self, mut command: Command, kind: Kind) -> io::Result<Program> {
        crate::run::no_window(&mut command);
        system::apart(&mut command);
        if kind == Kind::Game {
            return Ok(program(command.spawn()?, kind));
        }
        let mut helpers = lock(&self.helpers);
        if helpers.closed {
            return Err(io::Error::other("the launcher closes"));
        }
        helpers.starting += 1;
        // macOS can check a new program for some seconds. Nobody waits for
        // the lock in that time.
        drop(helpers);
        let started = command.spawn().map(|child| program(child, kind));
        let mut helpers = lock(&self.helpers);
        helpers.starting -= 1;
        if let Ok(program) = &started {
            helpers.running.retain(|group| group.strong_count() > 0);
            helpers.running.push(Arc::downgrade(&program.group));
            if helpers.closed {
                // `end_all` stopped waiting for this start.
                program.group.end();
            }
        }
        self.started.notify_all();
        started
    }

    fn end_all(&self) {
        let mut helpers = lock(&self.helpers);
        helpers.closed = true;
        let waited = (self.started)
            .wait_timeout_while(helpers, PATIENCE, |helpers| helpers.starting > 0)
            .unwrap_or_else(PoisonError::into_inner);
        for group in waited.0.running.iter().filter_map(Weak::upgrade) {
            group.end();
        }
    }
}

fn program(child: Child, kind: Kind) -> Program {
    let group = Arc::new(Group {
        system: system::Group::of(&child, kind),
        gone: Signal::default(),
    });
    Program { child, kind, group }
}

#[cfg(unix)]
mod system {
    use super::Kind;
    use std::io::Read;
    use std::os::fd::IntoRawFd;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicI32, Ordering};

    /// The signals that ask a program to end.
    const END_SIGNALS: [libc::c_int; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];

    /// The end of the pipe into which `pass_on` writes.
    static PIPE: AtomicI32 = AtomicI32::new(-1);

    /// Tells the thread of `on_end_signal` which signal came. The system runs
    /// this between two steps of any thread, so it must not do more.
    extern "C" fn pass_on(signal: libc::c_int) {
        let number = signal as u8;
        // SAFETY: a signal handler may call `write`, and `number` lives until
        // the end of the call.
        unsafe {
            libc::write(PIPE.load(Ordering::Relaxed), (&raw const number).cast(), 1);
        }
    }

    /// Runs `first` when a signal asks this program to end, and then ends the
    /// program as that signal does.
    pub fn on_end_signal(first: fn()) {
        let Ok((mut signals, pipe)) = std::io::pipe() else {
            return;
        };
        PIPE.store(pipe.into_raw_fd(), Ordering::Relaxed);
        for signal in END_SIGNALS {
            // SAFETY: `pass_on` does only what a signal handler may do.
            unsafe {
                let handler = pass_on as extern "C" fn(libc::c_int);
                // A program that `nohup` started ignores a signal, and goes on
                // doing so.
                if libc::signal(signal, handler as libc::sighandler_t) == libc::SIG_IGN {
                    libc::signal(signal, libc::SIG_IGN);
                }
            }
        }
        std::thread::spawn(move || {
            let mut signal = [0];
            if signals.read_exact(&mut signal).is_err() {
                return;
            }
            first();
            let signal = libc::c_int::from(signal[0]);
            // SAFETY: both functions take only numbers.
            unsafe {
                libc::signal(signal, libc::SIG_DFL);
                libc::raise(signal);
            }
        });
    }

    /// Lets `command` start in a process group of its own.
    pub fn apart(command: &mut Command) {
        command.process_group(0);
    }

    /// The number of a process group, which is the number of its first
    /// program.
    pub struct Group(libc::pid_t);

    impl Group {
        pub fn of(child: &Child, _: Kind) -> Group {
            Group(child.id() as libc::pid_t)
        }

        pub fn end(&self) {
            // SAFETY: the function takes two numbers and no memory. The
            // caller ends only a group that the launcher made and that is
            // still there.
            unsafe {
                libc::killpg(self.0, libc::SIGKILL);
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use super::Kind;
    use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::{Child, Command};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::TerminateProcess;

    /// A program goes into its job after its start, so nothing changes here.
    pub fn apart(_: &mut Command) {}

    pub struct Group {
        /// The job with the program and every program that it starts from
        /// then on. `None` when Windows did not make the job.
        job: Option<OwnedHandle>,
        first: Option<OwnedHandle>,
    }

    impl Group {
        pub fn of(child: &Child, kind: Kind) -> Group {
            Group {
                job: job_of(child, kind),
                first: child.as_handle().try_clone_to_owned().ok(),
            }
        }

        pub fn end(&self) {
            // SAFETY: `self` owns both handles, so they are open.
            unsafe {
                if let Some(job) = &self.job {
                    TerminateJobObject(job.as_raw_handle(), 1);
                } else if let Some(first) = &self.first {
                    TerminateProcess(first.as_raw_handle(), 1);
                }
            }
        }
    }

    /// Puts `child` into a new job. Windows ends the programs of a helper's
    /// job once nobody has the job open, which is when the launcher ends.
    fn job_of(child: &Child, kind: Kind) -> Option<OwnedHandle> {
        // SAFETY: every pointer is null or points to `limits`, which lives
        // until the end of the call. `job` is a new handle that nobody else
        // closes.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let job = OwnedHandle::from_raw_handle(job);
            if kind == Kind::Helper {
                let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                );
            }
            let inside = AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle());
            (inside != 0).then_some(job)
        }
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::path::{Path, PathBuf};
    use std::process::Stdio;

    /// Whether the program with this number runs.
    pub(crate) fn runs(number: &str) -> bool {
        let ps = Command::new("ps").args(["-p", number]).output();
        ps.unwrap().status.success()
    }

    /// Waits until the program with this number is gone. The system forgets
    /// a program a moment after its end.
    #[track_caller]
    pub(crate) fn goes(number: &str, what: &str) {
        let started = Instant::now();
        while runs(number) {
            assert!(started.elapsed() < PATIENCE, "{what}: it goes on");
            std::thread::sleep(TICK);
        }
    }

    pub(crate) fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    /// A file for the number of a program that a script starts.
    pub(crate) fn number_file(name: &str) -> PathBuf {
        let name = format!("kjk-launcher-helper-{name}-{}", std::process::id());
        let file = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&file);
        file
    }

    /// The number that a script wrote into `file`, once it did.
    pub(crate) fn number_in(file: &Path) -> String {
        let started = Instant::now();
        loop {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            if let Some(number) = text.strip_suffix('\n') {
                let _ = std::fs::remove_file(file);
                return number.to_string();
            }
            assert!(started.elapsed() < Duration::from_secs(20), "no number");
            std::thread::sleep(TICK);
        }
    }

    /// Scripts that start a program and write its number into the file `$1`.
    /// In the second one, the program in between ends at once, so nothing
    /// says any more who started the last one. In the third one, the script
    /// itself ends at once.
    pub(crate) const FAMILIES: [(&str, &str); 3] = [
        ("child", "sleep 600 & echo $! > \"$1\"; wait"),
        (
            "orphan",
            "sh -c 'sleep 600 & echo $! > \"$1\"' sh \"$1\"; sleep 600",
        ),
        ("left", "sleep 600 & echo $! > \"$1\"; exit 0"),
    ];

    pub(crate) fn family(script: &str, file: &Path) -> Command {
        let mut command = shell(script);
        command.arg("sh").arg(file).stdout(Stdio::null());
        command
    }

    type Way = fn(&Owner, Program);

    #[test]
    fn a_helper_takes_every_program_that_it_started_along() {
        let ways: [(&str, Way); 4] = [
            ("end", |_, mut helper| {
                helper.end();
            }),
            ("drop", |_, helper| drop(helper)),
            ("ender", |_, mut helper| {
                helper.ender().end();
                helper.wait(PATIENCE);
            }),
            ("all", |owner, mut helper| {
                owner.end_all();
                helper.wait(PATIENCE);
            }),
        ];
        for (way, end) in ways {
            for (kind, script) in FAMILIES {
                let what = format!("{way}-{kind}");
                let file = number_file(&what);
                let owner = Owner::new();
                let helper = owner.start(family(script, &file), Kind::Helper).unwrap();
                let first = helper.child.id().to_string();
                let gone = helper.ender().gone();
                let last = number_in(&file);
                end(&owner, helper);
                goes(&first, &what);
                goes(&last, &what);
                assert!(gone.given(), "{what}");
            }
        }
    }

    /// The file for the number of the last program, in the launcher that the
    /// next test starts.
    const AS_LAUNCHER: &str = "KJK_TEST_AS_LAUNCHER";

    /// The launcher of the next test. Without the variable it does nothing.
    #[test]
    fn as_a_launcher_with_a_helper() {
        let Some(file) = std::env::var_os(AS_LAUNCHER) else {
            return;
        };
        // A program that ignores this signal passes that on to the programs that
        // it starts. `nohup` and some CI runners do so.
        unsafe { libc::signal(libc::SIGHUP, libc::SIG_DFL) };
        end_on_signals();
        let helper = Program::start(family(FAMILIES[0].1, Path::new(&file)), Kind::Helper);
        std::thread::sleep(Duration::from_secs(60));
        drop(helper);
    }

    #[test]
    fn a_launcher_that_a_signal_ends_takes_its_helpers_along() {
        for (name, signal) in [("INT", 2), ("TERM", 15), ("HUP", 1)] {
            let file = number_file(&format!("signal-{name}"));
            let mut launcher = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "helper::tests::as_a_launcher_with_a_helper"])
                .env(AS_LAUNCHER, &file)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let last = number_in(&file);
            let number = launcher.id().to_string();
            let sent = Command::new("kill").args(["-s", name, &number]).status();
            assert!(sent.unwrap().success());
            assert_eq!(launcher.wait().unwrap().signal(), Some(signal), "{name}");
            goes(&last, name);
        }
    }

    #[test]
    fn a_game_stays_open_after_the_launcher() {
        let file = number_file("game");
        let owner = Owner::new();
        let game = owner.start(family(FAMILIES[0].1, &file), Kind::Game);
        let ender = game.as_ref().unwrap().ender();
        let last = number_in(&file);
        owner.end_all();
        drop(game);
        assert!(runs(&last));
        ender.end();
        goes(&last, "the game");
    }

    #[test]
    fn no_helper_starts_once_the_launcher_closes() {
        let owner = Owner::new();
        owner.end_all();
        assert!(owner.start(shell("exit 0"), Kind::Helper).is_err());
        assert!(owner.start(shell("exit 0"), Kind::Game).is_ok());
    }

    /// The system can use the number of a program that is gone for another
    /// one.
    #[test]
    fn the_launcher_ends_nothing_after_the_program_is_gone() {
        let mut helper = Owner::new().start(shell("exit 3"), Kind::Helper).unwrap();
        let ender = helper.ender();
        let status = helper.wait(PATIENCE).unwrap();
        assert_eq!(status.code(), Some(3));
        let mut ended = false;
        ender.group.gone.unless_given(|| ended = true);
        assert!(!ended && ender.gone().given());
    }

    #[test]
    fn waiting_for_several_signals_takes_the_limit_only_once() {
        let given = Signal::default();
        given.give();
        assert!(wait_for_all(
            &[given.clone(), given.clone()],
            Duration::ZERO
        ));
        let limit = Duration::from_millis(100);
        let open = [given, Signal::default(), Signal::default()];
        let started = Instant::now();
        assert!(!wait_for_all(&open, limit));
        assert!(started.elapsed() < 2 * limit);
        let late = open[1].clone();
        std::thread::spawn(move || late.give());
        assert!(open[1].wait(PATIENCE));
    }
}
