//! One launcher at a time. The launcher that runs listens on this computer
//! only, and writes into the file `running.json` in its folder how to reach
//! it. A second start hands over what it was started with, and ends.
//!
//! The launcher that runs says yes only once its window took the request. A
//! launcher that hangs, that closes, or that another user runs never does. The
//! second start then opens a window of its own, after 5 seconds at most.
//!
//! The port of a launcher that crashed can belong to another program later.
//! The file has two secrets for this reason. The second start sends the one,
//! and the launcher answers with the other one.

use crate::args::Start;
use crate::{lock, log};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How the second start reaches the launcher that runs.
const FILE: &str = "running.json";
/// The file that a launcher locks while it looks for another one, and while it
/// changes `running.json`. Two starts at the same moment open one window.
const LOCK: &str = "running.lock";

/// How long a second start waits, from its first look to the answer. The
/// launcher that runs can still open its window.
const WAITS: Duration = Duration::from_secs(5);
/// The launcher that runs stops waiting this much earlier. Its answer still
/// comes in time then, so a request that it refused is done only once.
const EARLIER: Duration = Duration::from_millis(400);
/// How long a launcher that asks nobody waits for the lock.
const LOCKED: Duration = Duration::from_millis(400);
/// How long the launcher that runs waits for a whole request.
const READS: Duration = Duration::from_secs(1);

/// How many connections the launcher answers at the same time. It closes the
/// others at once.
const MOST: usize = 8;
/// The longest request that the launcher reads, in bytes.
const LONGEST: u64 = 64 * 1024;

/// The answers of the window, one byte each.
const YES: u8 = b'y';
const NO: u8 = b'n';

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
    /// What a second start sends, because only a program that can read the
    /// file knows it.
    token: String,
    /// What the launcher answers, for the same reason.
    proof: String,
    /// The user whose window this is. Another user cannot see the window.
    user: String,
    pid: u32,
}

#[derive(Serialize, Deserialize)]
struct Request {
    token: String,
    start: Start,
    /// For how many milliseconds the second start still waits.
    waits: u64,
}

/// The launcher that runs, for the starts that come after it.
pub struct Running {
    place: Place,
    root: PathBuf,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    waiting: Mutex<Waiting>,
    /// Told when the window took the requests, and when the launcher closes.
    changed: Condvar,
    connections: AtomicUsize,
}

#[derive(Default)]
struct Waiting {
    /// The requests that the window did not take yet, each with its number.
    starts: Vec<(u64, Start)>,
    last: u64,
    /// Whether every request gets a no.
    closed: bool,
    wake: Option<Wake>,
}

/// Looks for a launcher that runs in the launcher's folder `root`. With
/// `ask`, that launcher gets `start`. Otherwise this launcher opens, and later
/// starts find it.
pub fn begin(root: &Path, start: &Start, ask: bool) -> Begin {
    let end = Instant::now() + WAITS;
    let lock = locked(root, if ask { WAITS } else { LOCKED });
    if ask && hand_over(root, start, end) {
        return Begin::HandedOver;
    }
    let running = Running::listen(root, lock.as_ref())
        .map_err(|e| log::line(format!("running: later starts cannot find this one: {e}")));
    Begin::Open(running.ok())
}

/// The lock in the folder `root`, once no other launcher has it. The lock ends
/// when the file is closed.
fn locked(root: &Path, wait: Duration) -> Option<File> {
    lock::lock(&root.join(LOCK), wait)
        .map_err(|e| log::line(format!("running: no lock in {}: {e}", root.display())))
        .ok()
}

/// Whether the window of the launcher that runs took `start` before `end`.
fn hand_over(root: &Path, start: &Start, end: Instant) -> bool {
    let Some(place) = read(root).filter(|place| place.user == user()) else {
        return false;
    };
    let answer = ask(&place, start, end, || allow_front(place.pid));
    answer.unwrap_or_else(|e| {
        log::line(format!("running: no answer from port {}: {e}", place.port));
        false
    })
}

/// Sends `start` to the launcher at `place`. `proved` runs once the program
/// there proved that it is that launcher, and before its window can take the
/// request.
fn ask(place: &Place, start: &Start, end: Instant, proved: impl FnOnce()) -> io::Result<bool> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, place.port));
    let stream = TcpStream::connect_timeout(&address, left(end)?)?;
    stream.set_write_timeout(Some(left(end)?))?;
    let request = Request {
        token: place.token.clone(),
        start: start.clone(),
        waits: left(end)?.as_millis() as u64,
    };
    let mut line = serde_json::to_vec(&request)?;
    line.push(b'\n');
    (&stream).write_all(&line)?;
    let mut answer = Until {
        stream: &stream,
        end,
    };
    let mut proof = vec![0; place.proof.len()];
    answer.read_exact(&mut proof)?;
    if proof != place.proof.as_bytes() {
        return Err(io::Error::other("another program answers there"));
    }
    proved();
    let mut word = [NO];
    answer.read_exact(&mut word)?;
    Ok(word == [YES])
}

/// The time until `end`, or an error when it is over.
fn left(end: Instant) -> io::Result<Duration> {
    let left = end.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(left)
}

/// Reads from `stream` until `end`. A program that sends one letter after the
/// other gets no more time than another one.
struct Until<'a> {
    stream: &'a TcpStream,
    end: Instant,
}

impl Read for Until<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(left(self.end)?))?;
        self.stream.read(buffer)
    }
}

fn read(root: &Path) -> Option<Place> {
    let text = fs::read(root.join(FILE)).ok()?;
    serde_json::from_slice(&text).ok()
}

impl Running {
    /// Listens for later starts. Without the lock `lock`, they find this
    /// launcher only after `stay_in`.
    fn listen(root: &Path, lock: Option<&File>) -> io::Result<Running> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let running = Running {
            place: Place {
                port: listener.local_addr()?.port(),
                token: secret(),
                proof: secret(),
                user: user(),
                pid: std::process::id(),
            },
            root: root.to_path_buf(),
            shared: Arc::default(),
        };
        if let Some(lock) = lock {
            write(root, &running.place, lock)?;
        }
        let (shared, place) = (running.shared.clone(), running.place.clone());
        std::thread::Builder::new().spawn(move || serve(&listener, &shared, &place))?;
        Ok(running)
    }

    /// `wake` runs after each request, until the window takes it.
    pub fn wake_with(&self, wake: Wake) {
        self.shared.waiting().wake = Some(wake);
    }

    /// The requests of later starts, oldest first. The window calls this on
    /// every frame, and then does all of them. A launcher that closes gets
    /// none.
    pub fn take(&self) -> Vec<Start> {
        let mut waiting = self.shared.waiting();
        if waiting.closed {
            return Vec::new();
        }
        let starts = std::mem::take(&mut waiting.starts);
        drop(waiting);
        self.shared.changed.notify_all();
        starts.into_iter().map(|(_, start)| start).collect()
    }

    /// What makes this launcher refuse every request (`true`), or take them
    /// again. A new launcher that replaces this one must not end because this
    /// one still runs. A second start that waits gets its no at once.
    pub fn closer(&self) -> impl Fn(bool) + Send + 'static {
        let shared = self.shared.clone();
        move |closed| {
            shared.waiting().closed = closed;
            shared.changed.notify_all();
        }
    }

    /// Makes later starts find this launcher, in the folder `root` from now
    /// on. Another launcher can have opened after this one. The player uses
    /// this one again. The work happens on another thread.
    pub fn stay_in(&mut self, root: &Path) {
        let old = std::mem::replace(&mut self.root, root.to_path_buf());
        let (root, place, shared) = (self.root.clone(), self.place.clone(), self.shared.clone());
        std::thread::spawn(move || {
            if old != root {
                remove(&old, &place);
            }
            let Some(lock) = locked(&root, WAITS) else {
                return;
            };
            // A launcher that closed in the meantime stays away.
            if !shared.waiting().closed && read(&root).as_ref() != Some(&place) {
                if let Err(e) = write(&root, &place, &lock) {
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

/// Answers every connection on a thread of its own, so that a program that
/// says nothing keeps no other one waiting.
fn serve(listener: &TcpListener, shared: &Arc<Shared>, place: &Place) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // The system can have no more connections for some time.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(connection) = Connection::new(shared) else {
            continue;
        };
        let place = place.clone();
        let answer = move || drop(connection.0.answer(&stream, &place));
        if let Err(e) = std::thread::Builder::new().spawn(answer) {
            log::line(format!("running: no thread for a connection: {e}"));
        }
    }
}

/// One of the `MOST` connections at the same time.
struct Connection(Arc<Shared>);

impl Connection {
    /// `None` when there are too many. Only the thread that listens calls
    /// this.
    fn new(shared: &Arc<Shared>) -> Option<Connection> {
        if shared.connections.load(Ordering::SeqCst) >= MOST {
            return None;
        }
        shared.connections.fetch_add(1, Ordering::SeqCst);
        Some(Connection(shared.clone()))
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Shared {
    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        (self.waiting.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads one request from `stream`. A program that knows the token gets
    /// the proof at once, and later whether the window took the request.
    fn answer(&self, mut stream: &TcpStream, place: &Place) -> io::Result<()> {
        let end = Instant::now() + READS;
        stream.set_write_timeout(Some(READS))?;
        let mut line = String::new();
        BufReader::new(Until { stream, end }.take(LONGEST)).read_line(&mut line)?;
        let request: Request = serde_json::from_str(&line)?;
        if request.token != place.token {
            return Ok(());
        }
        stream.write_all(place.proof.as_bytes())?;
        let waits = Duration::from_millis(request.waits).min(WAITS);
        let yes = self.offer(request.start, waits.saturating_sub(EARLIER));
        stream.write_all(&[if yes { YES } else { NO }])
    }

    /// Whether the window takes `start` within `wait`.
    fn offer(&self, start: Start, wait: Duration) -> bool {
        let mut waiting = self.waiting();
        waiting.last += 1;
        let number = waiting.last;
        waiting.starts.push((number, start));
        if let Some(wake) = &waiting.wake {
            wake();
        }
        let there = |waiting: &Waiting| waiting.starts.iter().any(|(one, _)| *one == number);
        let (mut waiting, _) = (self.changed)
            .wait_timeout_while(waiting, wait, |waiting| !waiting.closed && there(waiting))
            .unwrap_or_else(PoisonError::into_inner);
        let taken = !there(&waiting);
        // The second start opens its own window now.
        waiting.starts.retain(|(one, _)| *one != number);
        taken
    }
}

/// Writes `place` into the folder `root`, which `_lock` is about. Only this
/// user can read the file.
fn write(root: &Path, place: &Place, _lock: &File) -> io::Result<()> {
    let half = root.join(format!("{FILE}.{}", place.pid));
    // An earlier launcher with the same number can have left this file, and
    // then other users can perhaps read it.
    let _ = fs::remove_file(&half);
    let mut options = File::options();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(&half)?
        .write_all(&serde_json::to_vec(place)?)?;
    fs::rename(&half, root.join(FILE)).inspect_err(|_| drop(fs::remove_file(&half)))
}

/// Removes the file in the folder `root` when it still names `place`. Without
/// the lock the file stays. Nobody answers at that place any more, so a later
/// start opens a window.
fn remove(root: &Path, place: &Place) {
    let names = || read(root).as_ref() == Some(place);
    if !names() {
        return;
    }
    if let Some(_lock) = locked(root, LOCKED) {
        if names() {
            let _ = fs::remove_file(root.join(FILE));
        }
    }
}

/// 32 letters that another program cannot guess. Each `RandomState` has keys
/// that come from the random numbers of the system.
fn secret() -> String {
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

    /// Writes `place` into the folder `root`, as another launcher does.
    fn put(root: &Path, place: &Place) {
        write(root, place, &locked(root, LIMIT).unwrap()).unwrap();
    }

    /// How long a test waits for what happens at once.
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

    /// Waits until a request came to `running`.
    fn asked(running: &Running) {
        let end = Instant::now() + LIMIT;
        while running.shared.waiting().starts.is_empty() {
            assert!(Instant::now() < end, "no request");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_second_start_hands_over_what_it_was_started_with() {
        let root = scratch("hands-over");
        let running = opened(&root);
        for start in [Start::default(), mods("dark-side")] {
            assert_eq!(gets(&running, &root, start.clone()), [start]);
        }
    }

    #[test]
    fn a_second_start_waits_until_the_window_is_there() {
        let root = scratch("opens");
        let running = opened(&root);
        std::thread::scope(|scope| {
            let later = scope.spawn(|| second(&root, &mods("one")).0);
            asked(&running);
            // The first launcher opens its window for some time.
            std::thread::sleep(Duration::from_millis(600));
            assert!(!later.is_finished());
            assert_eq!(running.take(), [mods("one")]);
            assert!(later.join().unwrap());
        });
    }

    #[test]
    fn a_launcher_that_hangs_does_not_stop_the_second_one() {
        let in_time = |(yes, took): (bool, Duration)| {
            assert!(!yes && took < Duration::from_secs(6), "{took:?}");
        };
        // The window of this one never opens, or it hangs later.
        let root = scratch("hangs");
        let hangs = opened(&root);
        in_time(second(&root, &mods("one")));
        // It does not do the request once it goes on.
        assert!(hangs.take().is_empty());
        // This listener answers nobody, and another start has the lock.
        let silent = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = silent.local_addr().unwrap().port();
        let place = Place {
            port,
            ..hangs.place.clone()
        };
        put(&root, &place);
        in_time(second(&root, &mods("one")));
        let _other = locked(&root, LIMIT).unwrap();
        in_time(second(&root, &mods("one")));
    }

    #[test]
    fn a_launcher_that_ends_lets_the_second_start_go_on_at_once() {
        for (name, end) in [
            ("ends", (|running| drop(running)) as fn(Running)),
            // The launcher installed a new launcher.
            ("replaced", |running| {
                running.closer()(true);
                assert!(running.take().is_empty(), "the window does nothing more");
            }),
        ] {
            let root = scratch(name);
            let running = opened(&root);
            std::thread::scope(|scope| {
                let later = scope.spawn(|| second(&root, &mods("one")));
                asked(&running);
                end(running);
                let (yes, took) = later.join().unwrap();
                assert!(!yes && took < LIMIT, "{name}: {took:?}");
            });
        }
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
            put(&root, &place);
            let starts = gets(&running, &root, Start::default());
            assert_eq!(starts.len(), usize::from(name == "same"), "{name}");
        }
    }

    /// A program that got the port of a launcher that crashed says yes to
    /// everything. Windows lets no such program come to the front.
    #[test]
    fn only_the_launcher_itself_may_come_to_the_front() {
        let root = scratch("front");
        let running = opened(&root);
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = other.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (stream, _) = other.accept().unwrap();
            let _ = (&stream).write_all(&[YES; 200]);
            let _ = (&stream).read(&mut [0; 1000]);
        });
        for (port, launcher) in [(port, false), (running.place.port, true)] {
            let place = Place {
                port,
                ..running.place.clone()
            };
            let mut proved = false;
            let end = Instant::now() + EARLIER * 2;
            let answer = ask(&place, &Start::default(), end, || proved = true);
            assert!(!answer.unwrap_or(false));
            assert_eq!(proved, launcher);
        }
    }

    #[test]
    fn the_launcher_answers_only_some_connections_at_the_same_time() {
        let root = scratch("many");
        let running = opened(&root);
        let port = running.place.port;
        let connect = || TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let request = Request {
            token: running.place.token.clone(),
            start: Start::default(),
            waits: WAITS.as_millis() as u64,
        };
        let request = serde_json::to_string(&request).unwrap() + "\n";
        // These wait for the window.
        let mut waiting: Vec<TcpStream> = (0..MOST).map(|_| connect()).collect();
        for stream in &mut waiting {
            stream.write_all(request.as_bytes()).unwrap();
        }
        // The launcher closes one more at once, without an answer. The end of a
        // connection is an error on some systems.
        let since = Instant::now();
        let mut more = connect();
        let _ = more.write_all(request.as_bytes());
        assert_eq!(more.read(&mut [0]).unwrap_or(0), 0);
        assert!(since.elapsed() < LIMIT, "{:?}", since.elapsed());
        // The window takes the requests, and then there is room again.
        asked(&running);
        while running.shared.connections.load(Ordering::SeqCst) > 0 {
            assert!(since.elapsed() < WAITS);
            running.take();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(gets(&running, &root, mods("one")), [mods("one")]);

        // A program that sends one letter after the other gets no more time.
        let slow = connect();
        let mut writer = slow.try_clone().unwrap();
        let since = Instant::now();
        while writer.write_all(b" ").is_ok() && since.elapsed() < 4 * READS {
            std::thread::sleep(READS / 10);
        }
        assert!(since.elapsed() < 3 * READS, "{:?}", since.elapsed());
    }

    #[test]
    fn a_launcher_that_closes_refuses_and_leaves_no_file() {
        let root = scratch("closes");
        let running = opened(&root);
        running.closer()(true);
        let mut other = opened(&root);
        // The file is about the other one now.
        drop(running);
        assert_eq!(gets(&other, &root, mods("one")), [mods("one")]);
        // The window can get the focus right before it closes. The file does
        // not come back.
        let lock = locked(&root, LIMIT);
        fs::remove_file(root.join(FILE)).unwrap();
        other.stay_in(&root);
        other.closer()(true);
        drop(lock);
        std::thread::sleep(Duration::from_millis(200));
        assert!(!root.join(FILE).exists());
        put(&root, &other.place);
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
    fn the_file_changes_only_with_the_lock() {
        let root = scratch("locked");
        let first = opened(&root);
        let before = fs::read(root.join(FILE)).unwrap();
        let same = || fs::read(root.join(FILE)).unwrap() == before;
        let lock = locked(&root, LIMIT).unwrap();
        // This one opens, and later starts find it once the player uses it.
        let Begin::Open(Some(mut other)) = begin(&root, &Start::default(), false) else {
            panic!("no second launcher");
        };
        assert!(same());
        other.stay_in(&root);
        drop(first);
        assert!(same());
        drop(lock);
        let end = Instant::now() + LIMIT;
        while read(&root).as_ref() != Some(&other.place) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn two_starts_at_the_same_moment_open_one_window() {
        let root = scratch("together");
        // The first start has the lock, and listens a moment later.
        let lock = locked(&root, LIMIT);
        std::thread::scope(|scope| {
            let later = scope.spawn(|| second(&root, &Start::default()).0);
            std::thread::sleep(Duration::from_millis(100));
            let first = Running::listen(&root, lock.as_ref()).unwrap();
            drop(lock);
            asked(&first);
            assert_eq!(first.take(), [Start::default()]);
            assert!(later.join().unwrap());
        });
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch("private");
        // A launcher with the same number left this file.
        let half = root.join(format!("{FILE}.{}", std::process::id()));
        fs::write(&half, "").unwrap();
        fs::set_permissions(&half, fs::Permissions::from_mode(0o666)).unwrap();
        let running = opened(&root);
        let mode = fs::metadata(root.join(FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let Place { token, proof, .. } = &running.place;
        assert_eq!((token.len(), proof.len()), (32, 32));
        assert_ne!(token, proof);
    }
}
