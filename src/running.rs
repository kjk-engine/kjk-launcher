//! One launcher at a time. The launcher that runs listens on this computer
//! only, and writes into the file `running.json` in its folder how to reach
//! it. A second start hands over what it was started with, and ends.
//!
//! The launcher that runs says yes only once its window took the request. A
//! launcher that hangs, that closes, or that another user runs never does. The
//! second start then opens a window of its own, after less than 2 seconds.

use crate::args::Start;
use crate::log;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How the second start reaches the launcher that runs.
const FILE: &str = "running.json";
/// The file that a start locks while it looks for a launcher that runs, so
/// that two starts at the same moment open one window.
const LOCK: &str = "running.lock";

/// How long a second start waits for another start, for the connection and for
/// the answer. Together they stay under 2 seconds.
const LOCKED: Duration = Duration::from_millis(400);
const CONNECTS: Duration = Duration::from_millis(300);
const ANSWERS: Duration = Duration::from_millis(1100);
/// How long the launcher that runs waits for its window. This is less than
/// `ANSWERS`, so a request that the second start gave up is never done.
const TAKES: Duration = Duration::from_millis(900);
/// A launcher that is this young and has drawn nothing yet still opens its
/// window. It says yes at once, and the window does the request later.
const OPENS: Duration = Duration::from_secs(20);

/// The answers, one byte each.
const YES: u8 = b'y';
const NO: u8 = b'n';
/// The longest request that the launcher reads.
const MOST: u64 = 64 * 1024;

/// Wakes the window, so that it takes the requests.
pub type Wake = Box<dyn Fn() + Send + Sync>;

/// What happened to a start of the launcher.
pub enum Begin {
    /// The launcher that runs took the request. This one ends.
    HandedOver,
    /// This launcher opens its window. Without a `Running`, a later start
    /// cannot find it.
    Open(Option<Running>),
}

/// What `running.json` says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Place {
    port: u16,
    /// Only a program that can read the file knows it.
    token: String,
    /// The user whose window this is. Another user cannot see the window.
    user: String,
    pid: u32,
}

#[derive(Serialize, Deserialize)]
struct Request {
    token: String,
    start: Start,
}

/// The launcher that runs, for the starts that come after it.
pub struct Running {
    place: Place,
    root: PathBuf,
    shared: Arc<Shared>,
}

struct Shared {
    since: Instant,
    waiting: Mutex<Waiting>,
    taken: Condvar,
    /// Whether every request gets a no.
    closed: AtomicBool,
}

#[derive(Default)]
struct Waiting {
    /// The requests that the window did not take yet, each with its number.
    starts: Vec<(u64, Start)>,
    last: u64,
    /// Whether the window took requests before.
    drew: bool,
    wake: Option<Wake>,
}

/// Looks for a launcher that runs in the launcher's folder `root`. With
/// `ask`, that launcher gets `start`. Otherwise this launcher opens, and later
/// starts find it.
pub fn begin(root: &Path, start: &Start, ask: bool) -> Begin {
    let _lock = lock(root);
    if ask && hand_over(root, start) {
        return Begin::HandedOver;
    }
    let running = Running::listen(root)
        .map_err(|e| log::line(format!("running: later starts cannot find this one: {e}")));
    Begin::Open(running.ok())
}

/// Waits a short time for another start that looks now. The lock ends when
/// the file is closed.
fn lock(root: &Path) -> Option<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(LOCK))
        .ok()?;
    let end = Instant::now() + LOCKED;
    while file.try_lock().is_err() {
        if Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Some(file)
}

/// Whether the launcher that runs took `start`.
fn hand_over(root: &Path, start: &Start) -> bool {
    let Some(place) = read(root).filter(|place| place.user == user()) else {
        return false;
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, place.port));
    let Ok(stream) = TcpStream::connect_timeout(&address, CONNECTS) else {
        return false;
    };
    allow_front(place.pid);
    match ask(stream, place.token, start) {
        Ok(answer) => answer == YES,
        Err(e) => {
            log::line(format!("running: no answer from {address}: {e}"));
            false
        }
    }
}

fn ask(mut stream: TcpStream, token: String, start: &Start) -> io::Result<u8> {
    stream.set_write_timeout(Some(CONNECTS))?;
    stream.set_read_timeout(Some(ANSWERS))?;
    let start = start.clone();
    let mut line = serde_json::to_vec(&Request { token, start })?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut answer = [NO];
    stream.read_exact(&mut answer)?;
    Ok(answer[0])
}

fn read(root: &Path) -> Option<Place> {
    let text = fs::read(root.join(FILE)).ok()?;
    serde_json::from_slice(&text).ok()
}

impl Running {
    fn listen(root: &Path) -> io::Result<Running> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let place = Place {
            port: listener.local_addr()?.port(),
            token: token(),
            user: user(),
            pid: std::process::id(),
        };
        let shared = Arc::new(Shared {
            since: Instant::now(),
            waiting: Mutex::default(),
            taken: Condvar::new(),
            closed: AtomicBool::new(false),
        });
        let running = Running {
            place,
            root: root.to_path_buf(),
            shared,
        };
        write(root, &running.place)?;
        let (shared, token) = (running.shared.clone(), running.place.token.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // A program that says nothing keeps no other one waiting.
                let (shared, token) = (shared.clone(), token.clone());
                std::thread::spawn(move || drop(shared.answer(stream, &token)));
            }
        });
        Ok(running)
    }

    /// `wake` runs after each request, until the window takes it.
    pub fn wake_with(&self, wake: Wake) {
        self.shared.waiting().wake = Some(wake);
    }

    /// The requests of later starts, oldest first. The window calls this on
    /// every frame, and then does all of them.
    pub fn take(&self) -> Vec<Start> {
        let mut waiting = self.shared.waiting();
        waiting.drew = true;
        let starts = std::mem::take(&mut waiting.starts);
        drop(waiting);
        self.shared.taken.notify_all();
        starts.into_iter().map(|(_, start)| start).collect()
    }

    /// What makes this launcher refuse every request (`true`), or take them
    /// again. A new launcher that replaces this one must not end because this
    /// one still runs.
    pub fn closer(&self) -> impl Fn(bool) + Send + 'static {
        let shared = self.shared.clone();
        move |closed| shared.closed.store(closed, Ordering::SeqCst)
    }

    /// Makes later starts find this launcher, in the folder `root` from now
    /// on. Another launcher can have opened after this one. The player uses
    /// this one again. The work happens on another thread.
    pub fn stay_in(&mut self, root: &Path) {
        let old = std::mem::replace(&mut self.root, root.to_path_buf());
        let (root, place) = (self.root.clone(), self.place.clone());
        std::thread::spawn(move || {
            if old != root {
                remove(&old, &place);
            }
            if read(&root).as_ref() != Some(&place) {
                if let Err(e) = write(&root, &place) {
                    log::line(format!("running: {}: {e}", root.display()));
                }
            }
        });
    }

    /// Refuses every later request, and removes the file.
    pub fn end(&self) {
        self.closer()(true);
        remove(&self.root, &self.place);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

impl Shared {
    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        (self.waiting.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads one request from `stream`, and says whether the window does it.
    fn answer(&self, stream: TcpStream, token: &str) -> io::Result<()> {
        stream.set_read_timeout(Some(CONNECTS))?;
        stream.set_write_timeout(Some(CONNECTS))?;
        let mut line = String::new();
        BufReader::new((&stream).take(MOST)).read_line(&mut line)?;
        let request: Request = serde_json::from_str(&line)?;
        let known = request.token == token;
        let yes = known && self.offer(request.start);
        (&stream).write_all(&[if yes { YES } else { NO }])
    }

    /// Whether the window takes `start`.
    fn offer(&self, start: Start) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        let mut waiting = self.waiting();
        waiting.last += 1;
        let number = waiting.last;
        waiting.starts.push((number, start));
        if let Some(wake) = &waiting.wake {
            wake();
        }
        if !waiting.drew && self.since.elapsed() < OPENS {
            return true;
        }
        let waits = |waiting: &mut Waiting| waiting.starts.iter().any(|(one, _)| *one == number);
        let (mut waiting, _) = (self.taken)
            .wait_timeout_while(waiting, TAKES, waits)
            .unwrap_or_else(PoisonError::into_inner);
        let before = waiting.starts.len();
        waiting.starts.retain(|(one, _)| *one != number);
        waiting.starts.len() == before
    }
}

/// Writes `place` into the folder `root`. Only this user can read the file.
fn write(root: &Path, place: &Place) -> io::Result<()> {
    let half = root.join(format!("{FILE}.{}", place.pid));
    let mut options = File::options();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&half)?
        .write_all(&serde_json::to_vec(place)?)?;
    fs::rename(&half, root.join(FILE)).inspect_err(|_| drop(fs::remove_file(&half)))
}

/// Removes the file in the folder `root` when it still names `place`.
fn remove(root: &Path, place: &Place) {
    if read(root).as_ref() == Some(place) {
        let _ = fs::remove_file(root.join(FILE));
    }
}

/// 32 letters that another program cannot guess. Each `RandomState` has keys
/// that come from the random numbers of the system.
fn token() -> String {
    use std::hash::{BuildHasher, RandomState};
    let part = || RandomState::new().hash_one(std::process::id());
    format!("{:016x}{:016x}", part(), part())
}

/// The user of this program. On Windows, a user can have two desktops at the
/// same time, so the number of the desktop is part of it.
#[cfg(windows)]
fn user() -> String {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let mut session = 0;
    // SAFETY: the call writes a number into `session`.
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    let name = std::env::var("USERNAME").unwrap_or_default();
    format!("{name} {session}")
}

#[cfg(unix)]
fn user() -> String {
    // SAFETY: the call only returns a number.
    unsafe { libc::geteuid() }.to_string()
}

/// Lets the program `pid` put its window in front. Windows allows this only
/// to the program that the player used last, and that program can pass it on.
fn allow_front(pid: u32) {
    #[cfg(windows)]
    // SAFETY: the call only takes a number.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid);
    }
    #[cfg(not(windows))]
    let _ = pid;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::args::ShowMods;

    pub(crate) fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kjk-running-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    /// A launcher that opens, because none runs in `root`.
    pub(crate) fn opened(root: &Path) -> Running {
        match begin(root, &Start::default(), true) {
            Begin::Open(Some(running)) => running,
            _ => panic!("a launcher runs in {}", root.display()),
        }
    }

    pub(crate) fn mods(profile: &str) -> Start {
        Start {
            mods: Some(ShowMods {
                game: None,
                profile: Some(profile.into()),
            }),
            ..Start::default()
        }
    }

    /// Whether the launcher that runs in `root` takes `start`, and how long the
    /// second start waited.
    pub(crate) fn second(root: &Path, start: &Start) -> (bool, Duration) {
        let since = Instant::now();
        // The second start would open its window now, so it takes the place.
        let begin = begin(root, start, true);
        (matches!(begin, Begin::HandedOver), since.elapsed())
    }

    /// Takes the requests on every frame, as a window does.
    fn window(running: Running) -> std::sync::mpsc::Receiver<Start> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || loop {
            for start in running.take() {
                if tx.send(start).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        });
        rx
    }

    const LIMIT: Duration = Duration::from_secs(2);

    /// What the window of `running` gets when `start` comes after it.
    fn gets(running: &Running, root: &Path, start: Start) -> Vec<Start> {
        std::thread::scope(|scope| {
            let later = scope.spawn(|| second(root, &start).0);
            let mut starts = Vec::new();
            while !later.is_finished() {
                starts.extend(running.take());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(later.join().unwrap(), !starts.is_empty());
            starts
        })
    }

    #[test]
    fn a_second_start_hands_over_what_it_was_started_with() {
        let root = scratch("hands-over");
        let running = opened(&root);
        running.take();
        let taken = window(running);
        for start in [Start::default(), mods("dark-side")] {
            let (yes, _) = second(&root, &start);
            assert!(yes);
            assert_eq!(taken.recv_timeout(LIMIT), Ok(start));
        }
    }

    #[test]
    fn a_launcher_that_opens_takes_the_request_later() {
        let root = scratch("opens");
        let running = opened(&root);
        // Two starts at the same moment, such as after a double click.
        assert!(second(&root, &mods("one")).0);
        assert_eq!(running.take(), [mods("one")]);
    }

    #[test]
    fn a_launcher_that_hangs_does_not_stop_the_second_one() {
        let root = scratch("hangs");
        let hangs = opened(&root);
        hangs.take();
        let (yes, took) = second(&root, &mods("one"));
        assert!(!yes && took < LIMIT, "{took:?}");
        // It does not do the request once it goes on.
        assert!(hangs.take().is_empty());
        // This listener answers nobody.
        let silent = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = silent.local_addr().unwrap().port();
        let place = Place {
            port,
            ..hangs.place.clone()
        };
        write(&root, &place).unwrap();
        let held = File::create(root.join(LOCK)).unwrap();
        held.lock().unwrap();
        let (yes, took) = second(&root, &mods("one"));
        assert!(!yes && took < LIMIT, "{took:?}");
    }

    #[test]
    fn only_a_launcher_of_the_same_user_that_stays_gets_the_request() {
        for (name, change) in [
            ("same", (|_| {}) as fn(&mut Place)),
            ("user", |place| place.user.push('x')),
            ("token", |place| place.token.push('x')),
            ("gone", |place| {
                let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
                place.port = free.local_addr().unwrap().port();
            }),
        ] {
            let root = scratch(name);
            let running = opened(&root);
            let mut place = running.place.clone();
            change(&mut place);
            write(&root, &place).unwrap();
            let (yes, took) = second(&root, &Start::default());
            assert_eq!(yes, name == "same", "{name}");
            assert!(took < LIMIT, "{name}: {took:?}");
            assert_eq!(running.take().len(), usize::from(yes), "{name}");
        }
    }

    #[test]
    fn a_launcher_that_closes_refuses_and_leaves_no_file() {
        let root = scratch("closes");
        let running = opened(&root);
        running.closer()(true);
        let other = opened(&root);
        // The file is about the other one now.
        drop(running);
        assert!(second(&root, &Start::default()).0);
        drop(other);
        assert!(!root.join(FILE).exists());
        assert!(!second(&root, &Start::default()).0);
    }

    #[test]
    fn the_launcher_that_the_player_uses_gets_the_request() {
        let (root, moved) = (scratch("used"), scratch("used-moved"));
        let mut first = opened(&root);
        // A start that does not ask, such as one from Steam.
        let Begin::Open(Some(second_one)) = begin(&root, &Start::default(), false) else {
            panic!("no second launcher");
        };
        assert_eq!(gets(&second_one, &root, mods("two")), [mods("two")]);
        for root in [&root, &moved] {
            first.stay_in(root);
            let end = Instant::now() + LIMIT;
            while read(root).as_ref() != Some(&first.place) {
                assert!(Instant::now() < end);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(gets(&first, root, mods("one")), [mods("one")]);
        }
        assert!(!root.join(FILE).exists());
    }

    #[test]
    fn two_starts_at_the_same_moment_open_one_window() {
        let root = scratch("together");
        // The first start holds the lock, and listens a moment later.
        let held = lock(&root).unwrap();
        let first = std::thread::scope(|scope| {
            let later = scope.spawn(|| second(&root, &Start::default()).0);
            std::thread::sleep(LOCKED / 4);
            let first = Running::listen(&root).unwrap();
            drop(held);
            assert!(later.join().unwrap());
            first
        });
        assert_eq!(first.take(), [Start::default()]);
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch("private");
        let running = opened(&root);
        let mode = fs::metadata(root.join(FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(running.place.token.len(), 32);
        assert_ne!(token(), token());
    }
}
