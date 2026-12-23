//! The launcher's link to kjk's mod service, `kjk mod serve` (sections 5.3
//! and 5.5 of `docs/mod-manager-plan.md` in kjk).
//!
//! The launcher starts `kjk mod serve` from the kjk version selected for
//! Play. The service speaks JSON, one message per line, on its standard
//! input and output. It first writes a `hello` message with its protocol
//! version. The launcher answers with its own `hello`, which names it as the
//! launcher, so every change the launcher sends counts as the player's.
//! After that the service answers each request with a `reply`, and writes a
//! `change` message whenever any program changes the mods.
//!
//! A thread reads the service's lines and wakes the window only when a line
//! arrives, so an idle launcher never asks the service on a timer. A
//! service that exits is started again, up to three times within one
//! minute. After that the client stops and waits for the player.

pub mod check;
pub mod names;
pub mod view;

use crate::helper::{self, Ender, Kind, Program, Signal};
use names::Names;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, ExitStatus, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use view::{
    Access, Change, GameLine, HistoryLine, Issue, Library, Listing, Mode, Playing, Profile, View,
};

/// The protocol versions this launcher knows.
pub const PROTOCOLS: [u32; 1] = [1];

/// What the launcher tells the player when the service refused an edit
/// with `REV_CONFLICT`.
pub const CONFLICT: &str =
    "Another program changed the mods first, so the launcher did not make your change and loaded the new list.";

/// The code of a refusal that the launcher makes itself, when the service
/// stopped before it answered a query.
pub const STOPPED: &str = "SERVICE_STOPPED";

/// The first release of kjk with the mod service.
pub const SERVICE_SINCE: &str = "0.26.0";

/// How many times the launcher starts a stopped service again within
/// `RESTART_WINDOW`, before it waits for the player.
pub const RESTARTS: usize = 3;
pub const RESTART_WINDOW: Duration = Duration::from_secs(60);

/// How long the service may take to write its `hello`. The tests use the
/// same time, because a stand-in service started while other tests run can
/// take more than two seconds to say hello on a Mac.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a service that the launcher stops may take to end before it
/// is killed.
const STOP_GRACE: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 2 });

/// How long a service that is killed can take until it is gone.
const END_WAIT: Duration = Duration::from_secs(1);

/// How long it can take until a service that the launcher stops is gone.
pub const STOPS_IN: Duration = STOP_GRACE.saturating_add(END_WAIT);

/// How many lines of the service's error output the report keeps.
const LOG_LINES: usize = 40;

/// How many revisions the launcher asks for.
const HISTORY: usize = 50;

/// Wakes the window, so that it reads the service's new lines.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// The kjk version whose service the launcher wants.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// The kjk program, run as `<program> mod serve`.
    pub program: PathBuf,
    /// The folder the service starts in.
    pub dir: PathBuf,
    /// The version as a player reads it, such as "kjk 0.27.0".
    pub title: String,
    /// Whether the launcher may start the program. A kjk that cannot even
    /// report its game folders is too old for `mod serve`, so the launcher
    /// does not start it at all.
    pub may_start: bool,
}

/// Where the link to the service is.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// No kjk version is selected, or the launcher has not started the
    /// service of the selected one yet.
    Idle,
    /// The service started and the handshake is not done yet.
    Starting,
    /// The handshake is done, and the service answers.
    Ready,
    /// The selected kjk has no mod service that this launcher can use.
    Unsupported(Unsupported),
    /// The service refused the launcher's `hello`, for the reason given.
    Refused(String),
    /// The service stopped `RESTARTS` times within `RESTART_WINDOW`.
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsupported {
    /// The kjk version has no `mod serve`.
    NoService,
    /// The service speaks a protocol this launcher does not know.
    Protocol(u32),
}

/// The service's first message.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Hello {
    pub protocol: u32,
    /// The kjk version, such as `0.27.0`.
    pub kjk: String,
    pub rev: u64,
    /// The kjk folder that the service manages.
    pub root: PathBuf,
    /// What the service can do beyond protocol 1, such as `state`.
    pub features: Vec<String>,
}

impl Hello {
    pub fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|f| f == feature)
    }
}

/// What a request asked, so that its reply finds its place.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    Hello,
    Status,
    Profiles,
    Access,
    History,
    /// The mods of the active profile of the game that Mods shows.
    List,
    Library,
    /// The plans that wait for the player.
    Pending,
    /// A change from the launcher, such as another active profile. It is
    /// also the `end` of a batch.
    Apply,
    /// The `begin` of a batch and each of its `run` lines.
    Batch,
    /// The player's change to the AI access mode or to Pause AI.
    AccessChange,
    /// A request whose answer a part of the window waits for.
    Query(Query),
}

impl Ask {
    /// Whether the request is part of a refresh.
    fn refreshes(self) -> bool {
        matches!(
            self,
            Ask::Status
                | Ask::Profiles
                | Ask::Access
                | Ask::History
                | Ask::List
                | Ask::Library
                | Ask::Pending
        )
    }
}

/// A request whose answer a part of the window waits for. Each kind has at
/// most one request out: a new one replaces the old one, whose answer the
/// client then drops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Query {
    /// What an archive or folder holds (`inspect`).
    Inspect,
    /// What a change would do (`apply` with `dry_run`).
    DryRun,
    /// The adds of the add sheet, as one revision.
    Add,
    /// The player's answer to a plan (`approve` or `reject`).
    Decide,
    /// A read or a change of the mods folders (`folders`).
    Folders,
    /// Why kjk reports an issue (`explain`).
    Explain,
    /// The mods whose shipped file names match a search (`files`).
    Files,
    /// Writing a profile to a `.kjkprofile` file (`profile_export`).
    ProfileExport,
    /// Importing a `.kjkprofile` file as a new profile (`profile_import`).
    ProfileImport,
    /// The full check with the game's files (`check`).
    Check,
    /// The mods that the player and their AIs made (`my_mods`).
    MyMods,
    /// The fields that two mods set to different values (`patch_values`).
    PatchValues,
    /// Making a patch of two mods (`apply` with the command `patch`).
    Patch,
}

impl Query {
    /// Whether the request makes a revision. Such a request goes in the
    /// same line as the player's edits, one at a time.
    fn makes_revision(self) -> bool {
        matches!(
            self,
            Query::Add | Query::Decide | Query::ProfileImport | Query::Patch
        )
    }
}

/// The service's answer to a query: its result, or its refusal.
pub type Answer = Result<Value, Refusal>;

/// A request that the service refused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Refusal {
    /// The stable code, such as `PATH_DENIED`.
    pub code: String,
    /// The service's sentence.
    pub message: String,
    pub hint: Option<String>,
}

impl Refusal {
    /// Whether kjk refused to move the library, because the files of the
    /// profiles' mods are not in the old folder.
    pub fn library_missing(&self) -> bool {
        self.code == "LIBRARY_MISSING"
    }

    pub(crate) fn new(code: &str, message: &str) -> Refusal {
        Refusal {
            code: code.into(),
            message: message.into(),
            hint: None,
        }
    }

    /// The refusal in the message `reply`. A `REV_CONFLICT` gets the
    /// launcher's own sentence.
    fn read(reply: &Value) -> Refusal {
        let text = |key: &str| reply.get(key).and_then(Value::as_str).map(str::to_string);
        let mut refusal = Refusal {
            code: text("error_code").unwrap_or_default(),
            message: text("message")
                .unwrap_or_else(|| "The mod service refused the request.".into()),
            hint: text("hint"),
        };
        if refusal.conflict() {
            refusal.message = CONFLICT.into();
        }
        refusal
    }

    /// The sentence for the player. An error of the computer's file system
    /// says nothing to a player, so the launcher says what happened instead.
    /// The report has the message. Any other refusal is about something that
    /// the player chose, such as a folder, so kjk's own words stay.
    pub fn sentence(&self) -> String {
        let message = self.message.trim();
        if self.code != "IO" && !message.contains("(os error") {
            return crate::adding::sentence(message);
        }
        let error = |numbers: [u32; 2]| {
            (numbers.iter()).any(|number| message.contains(&format!("(os error {number})")))
        };
        // The first number is the error on macOS and Linux, and the second
        // one is the error on Windows.
        if error([28, 112]) {
            "The disk is full.".into()
        } else if error([13, 5]) {
            "This computer did not allow kjk to read or change one of its files.".into()
        } else {
            "kjk could not read or write one of its files.".into()
        }
    }

    /// As [`Refusal::sentence`], with the names of the mods in place of their
    /// ids. `about` lists the mods that the sentence is about (see
    /// [`Names::in_text`]).
    pub fn sentence_with(&self, names: &Names, about: &[String]) -> String {
        // An id at the start of the sentence gets no capital letter first.
        let message = names.in_text(&self.message, Some(about));
        Refusal {
            message,
            ..self.clone()
        }
        .sentence()
    }

    /// Whether another program changed the mods first.
    pub fn conflict(&self) -> bool {
        self.code == "REV_CONFLICT"
    }

    /// Whether the service stopped before it answered.
    pub fn stopped(&self) -> bool {
        self.code == STOPPED
    }
}

/// How far a long request has come, from the service's `progress` messages.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Progress {
    /// `unpack`, `copy` or `check`.
    pub stage: String,
    pub done: u64,
    pub total: u64,
}

/// One edit of the player, which the service applies as one revision.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Commands as JSON, such as `{"cmd": "enable", "name": "k1cp"}`.
    Commands(Vec<Value>),
    /// Text commands, such as the commands of an issue's fix. They go
    /// between `begin` and `end`.
    Lines(Vec<String>),
}

impl Edit {
    /// The part of the game that the edit turns on or off, such as `ja`,
    /// and whether it is on after the edit.
    fn part(&self) -> Option<(String, bool)> {
        let Edit::Commands(commands) = self else {
            return None;
        };
        let command = (commands.iter()).find(|command| command["cmd"] == "foundation")?;
        Some((command["part"].as_str()?.into(), command["on"].as_bool()?))
    }
}

/// What a change of the launcher that turned a part of the game on or off
/// did to the mods of `profile`.
#[derive(Clone, Debug, PartialEq)]
pub struct PartSwitch {
    pub profile: String,
    /// `ja`, `override` or `workshop`.
    pub part: String,
    pub on: bool,
    /// How many mods kjk pauses because of the change, and how many paused
    /// mods load again after it.
    pub pauses: usize,
    pub resumes: usize,
}

/// What the Mods tab lists: the profile `profile` of a game, or its active one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ListOf {
    game: String,
    profile: Option<String>,
}

impl ListOf {
    /// The target of a request about it.
    fn target(&self) -> Value {
        match &self.profile {
            Some(slug) => json!({ "profile": slug }),
            None => json!({ "game": self.game }),
        }
    }
}

/// A request that makes a revision, while it waits for the requests before
/// it. It goes with the revision that the answer to the last one named.
struct Waiting {
    /// The request. For an edit, it holds only the profile to change, which
    /// is the profile that the list showed when the player made the edit.
    request: Value,
    what: Making,
}

enum Making {
    Edit(Edit),
    Query(Query),
}

impl Waiting {
    fn is_edit(&self) -> bool {
        matches!(self.what, Making::Edit(_))
    }

    fn is_query(&self, query: Query) -> bool {
        matches!(self.what, Making::Query(waiting) if waiting == query)
    }
}

/// What the reading threads tell the client.
enum Event {
    Line(String),
    /// The service ended, with how it ended.
    Ended(Option<ExitStatus>),
}

/// One run of the service.
struct Run {
    program: Ender,
    stdin: Option<ChildStdin>,
    events: mpsc::Receiver<Event>,
    started: Instant,
    /// Whether the service wrote its `hello`.
    said_hello: bool,
}

/// The launcher's link to the mod service of one kjk version at a time.
pub struct Client {
    wake: Wake,
    target: Option<Target>,
    run: Option<Run>,
    state: State,
    /// When the launcher started a stopped service again by itself.
    restarts: Vec<Instant>,
    /// Whether a restart happened that the window has not told yet.
    restarted: bool,
    next_id: u64,
    asked: HashMap<u64, Ask>,
    /// How many replies of the running refresh are still out, and whether
    /// another refresh waits for them.
    refreshing: usize,
    refresh_again: bool,
    hello: Option<Hello>,
    view: View,
    /// The changes that arrived since the window last took them.
    changes: Vec<Change>,
    /// The refusals of the launcher's own requests, as sentences.
    errors: Vec<String>,
    /// The newest patch of the launcher that the window has not asked for, and
    /// the revision that made it.
    made_patch: Option<(u64, String)>,
    /// Whether the service refused an edit with `REV_CONFLICT` since the
    /// window last asked.
    conflict: bool,
    /// What the Mods tab lists.
    list_of: Option<ListOf>,
    /// What the newest request for a list was about.
    list_asked: Option<ListOf>,
    /// The edits and the other requests that make a revision, while they
    /// wait to be sent. Each one goes when the service has answered the one
    /// before it, with the revision that answer named.
    outbox: VecDeque<Waiting>,
    /// Whether one of them is out and not answered yet.
    sending: bool,
    /// Why a request of the open batch failed.
    batch_error: Option<String>,
    /// Whether a change of the launcher waits for the next start of kjk.
    applies_on_next_start: bool,
    /// The part of the game that the edit that is out turns on or off, and
    /// what the applied ones of these edits did, oldest first.
    switching: Option<(String, bool)>,
    switched: Vec<PartSwitch>,
    /// The service's lines on its standard error, newest last.
    log: Arc<Mutex<VecDeque<String>>>,
    /// How the last run ended.
    last_end: Option<String>,
    /// How many runs the client started, for the tests.
    starts: usize,
    /// The newest request of each query, and the answers that came in.
    queries: HashMap<Query, u64>,
    answers: HashMap<Query, Answer>,
    /// The newest `progress` message of each request that is out.
    progress: HashMap<u64, Progress>,
    /// The services that the client stopped and that may still run.
    ending: Vec<Signal>,
    /// The full checks that the client asked for.
    checks: check::Checks,
    /// The library folder that the service named last.
    library: Option<PathBuf>,
}

impl Client {
    pub fn new(wake: Wake) -> Client {
        Client {
            wake,
            target: None,
            run: None,
            state: State::Idle,
            restarts: Vec::new(),
            restarted: false,
            next_id: 1,
            asked: HashMap::new(),
            refreshing: 0,
            refresh_again: false,
            hello: None,
            view: View::default(),
            changes: Vec::new(),
            errors: Vec::new(),
            made_patch: None,
            conflict: false,
            list_of: None,
            list_asked: None,
            outbox: VecDeque::new(),
            sending: false,
            batch_error: None,
            applies_on_next_start: false,
            switching: None,
            switched: Vec::new(),
            log: Arc::new(Mutex::new(VecDeque::new())),
            last_end: None,
            starts: 0,
            queries: HashMap::new(),
            answers: HashMap::new(),
            progress: HashMap::new(),
            ending: Vec::new(),
            checks: check::Checks::default(),
            library: None,
        }
    }

    /// Whether the service has `feature`.
    pub fn has(&self, feature: &str) -> bool {
        self.hello.as_ref().is_some_and(|hello| hello.has(feature))
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn hello(&self) -> Option<&Hello> {
        self.hello.as_ref()
    }

    pub fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    pub fn is_ready(&self) -> bool {
        self.state == State::Ready
    }

    /// Whether the client waits for the handshake or for a refresh, so that
    /// a picture of the window waits too.
    pub fn settling(&self) -> bool {
        self.state == State::Starting || (self.is_ready() && !self.view.loaded)
    }

    /// How long until the client must look at a service that has not said
    /// hello, so that the window wakes then.
    pub fn next_check(&self) -> Option<Duration> {
        let run = self.run.as_ref().filter(|run| !run.said_hello)?;
        Some(HELLO_TIMEOUT.saturating_sub(run.started.elapsed()))
    }

    /// Wants the service of `target`, or no service. The old service stops
    /// and the new one starts when the target changes. The same target
    /// changes nothing.
    pub fn want(&mut self, target: Option<Target>) {
        if self.target == target {
            return;
        }
        self.stop();
        self.restarts.clear();
        self.target = target;
        match &self.target {
            None => self.state = State::Idle,
            Some(target) if !target.may_start => {
                self.state = State::Unsupported(Unsupported::NoService);
            }
            Some(_) => self.start(),
        }
    }

    /// Starts the service again after the player pressed Restart.
    pub fn restart(&mut self) {
        self.stop();
        self.restarts.clear();
        if self.target.as_ref().is_some_and(|target| target.may_start) {
            self.start();
        }
    }

    /// Stops the service and forgets what it said. The target stays, so
    /// the next `want` of the same target does nothing; call `want(None)`
    /// first to start it again later.
    pub fn stop(&mut self) {
        if let Some(run) = self.run.take() {
            let Run { program, stdin, .. } = run;
            // The end of its input stops the service by itself. One that
            // does not stop in time is killed.
            drop(stdin);
            let gone = program.gone();
            self.ending.retain(|ending| !ending.given());
            self.ending.push(gone.clone());
            std::thread::spawn(move || {
                if !gone.wait(STOP_GRACE) {
                    program.end();
                }
            });
        }
        self.state = State::Idle;
        self.forget();
    }

    /// Forgets what the service said and the edits that wait for it. A new
    /// run of the service starts from nothing.
    fn forget(&mut self) {
        self.asked.clear();
        self.refreshing = 0;
        self.refresh_again = false;
        self.hello = None;
        self.view = View::default();
        self.sending = false;
        self.batch_error = None;
        // A query that waited when the service stopped fails, so that the
        // part of the window that waits for it stops waiting.
        let stopped = Refusal::new(STOPPED, "The mod service stopped before it answered.");
        self.fail_waiting(&stopped);
        for (query, _) in self.queries.drain() {
            self.answers.insert(query, Err(stopped.clone()));
        }
        self.progress.clear();
        self.checks.answered(false);
        self.library = None;
    }

    /// Drops everything in the outbox. The queries in it fail with `why`.
    fn fail_waiting(&mut self, why: &Refusal) {
        for waiting in self.outbox.drain(..) {
            if let Making::Query(query) = waiting.what {
                self.answers.insert(query, Err(why.clone()));
            }
        }
    }

    /// Stops the service and waits until it ended. The launcher does so
    /// before it exits, so that no service stays behind.
    pub fn shut_down(&mut self) {
        self.want(None);
        helper::wait_for_all(&self.ending, STOPS_IN);
        self.ending.clear();
    }

    /// The signals of the stopped services that still run. An action that
    /// moves or removes the service's files waits for them, because Windows
    /// cannot move or remove a running program.
    pub fn ending(&self) -> &[Signal] {
        &self.ending
    }

    fn start(&mut self) {
        let Some(target) = self.target.clone() else {
            return;
        };
        self.forget();
        self.starts += 1;
        // Each run has its own error lines, so that a run that ends late
        // never writes into the next one's.
        self.log = Arc::new(Mutex::new(VecDeque::new()));
        match spawn(&target, self.wake.clone(), self.log.clone()) {
            Ok(run) => {
                self.run = Some(run);
                self.state = State::Starting;
            }
            Err(why) => {
                self.last_end = Some(why);
                self.ended(false);
            }
        }
    }

    /// Reads what the service said since the last call. The window calls
    /// it on every frame. It never waits.
    pub fn poll(&mut self) {
        while let Some(run) = &self.run {
            let event = match run.events.try_recv() {
                Ok(event) => event,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => Event::Ended(None),
            };
            match event {
                Event::Line(line) => self.line(&line),
                Event::Ended(status) => {
                    let said_hello = run.said_hello;
                    self.last_end = Some(describe_end(status));
                    self.run = None;
                    self.ended(said_hello);
                }
            }
        }
        let silent = self
            .run
            .as_ref()
            .is_some_and(|run| !run.said_hello && run.started.elapsed() >= HELLO_TIMEOUT);
        if silent {
            self.stop();
            self.last_end = Some(format!(
                "The mod service did not answer within {} seconds.",
                HELLO_TIMEOUT.as_secs()
            ));
            self.ended(false);
        }
    }

    /// The service ended without the launcher asking. A kjk without `mod
    /// serve` says so before any hello. Any other end counts as a stop, and
    /// the client starts the service again unless it stopped too often.
    fn ended(&mut self, said_hello: bool) {
        if !said_hello && self.no_service() {
            self.state = State::Unsupported(Unsupported::NoService);
            return;
        }
        if matches!(self.state, State::Unsupported(_) | State::Refused(_)) {
            return;
        }
        let now = Instant::now();
        self.restarts
            .retain(|at| now.duration_since(*at) < RESTART_WINDOW);
        if self.restarts.len() >= RESTARTS {
            self.state = State::Stopped;
            return;
        }
        self.restarts.push(now);
        self.restarted = true;
        self.start();
    }

    /// Whether the last run's error output is a kjk that does not know the
    /// command `mod serve`: the command-line parser's refusal, or exit code
    /// 2 with nothing said.
    fn no_service(&self) -> bool {
        let log = self.log_text();
        let parser = ["unrecognized subcommand", "unexpected argument", "Usage:"]
            .iter()
            .any(|words| log.contains(words));
        let silent_refusal = log.trim().is_empty() && self.last_end.as_deref() == Some(EXIT_2);
        parser || silent_refusal
    }

    fn log_text(&self) -> String {
        self.log
            .lock()
            .map(|log| log.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    fn line(&mut self, line: &str) {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            push_log(&self.log, line);
            return;
        };
        match message.get("type").and_then(Value::as_str) {
            Some("hello") => self.said_hello(message),
            Some("reply") => self.reply(&message),
            Some("change") => {
                let change: Change = serde_json::from_value(message).unwrap_or_default();
                self.view.rev = self.view.rev.max(change.rev);
                self.changes.push(change);
                self.refresh();
            }
            Some("progress") => {
                if let Some(id) = message.get("id").and_then(Value::as_u64) {
                    self.progress.insert(id, read(Some(&message)));
                }
            }
            Some("state") => self.live(read::<view::Live>(Some(&message))),
            _ => push_log(&self.log, line),
        }
    }

    /// A `state` message: kjk started or stopped, the access changed, a
    /// plan waits, or a program connected. A change to the waiting plans
    /// refreshes, which asks for the plans again.
    fn live(&mut self, live: view::Live) {
        let waiting_before = (self.view.live.as_ref()).map(|before| before.waiting.clone());
        self.view.running = live.running;
        self.view.playing = live.playing.clone();
        self.view.access = Some(live.access);
        let plans_changed = waiting_before.as_ref() != Some(&live.waiting);
        self.library_is(&live.folders.library);
        self.view.live = Some(live);
        if plans_changed {
            self.refresh();
        }
    }

    /// The service named the library folder `library`. When that is another
    /// folder than before, the library moved, also when another program
    /// moved it. The full checks are old then, so the list loads again.
    fn library_is(&mut self, library: &Path) {
        if library.as_os_str().is_empty() {
            return;
        }
        let before = self.library.replace(library.to_path_buf());
        if before.is_some_and(|before| before != library) {
            self.checks.library_changed();
            self.refresh();
        }
    }

    fn said_hello(&mut self, message: Value) {
        let hello: Hello = serde_json::from_value(message).unwrap_or_default();
        if let Some(run) = &mut self.run {
            run.said_hello = true;
        }
        if !PROTOCOLS.contains(&hello.protocol) {
            self.stop();
            self.state = State::Unsupported(Unsupported::Protocol(hello.protocol));
            return;
        }
        self.view.rev = hello.rev;
        self.hello = Some(hello);
        // The launcher's requests count as the player's, with the actor
        // "You".
        self.ask(
            Ask::Hello,
            json!({ "op": "hello", "client": "launcher", "actor": view::PERSON }),
        );
    }

    fn reply(&mut self, message: &Value) {
        let Some(ask) =
            (message.get("id").and_then(Value::as_u64)).and_then(|id| self.asked.remove(&id))
        else {
            return;
        };
        let refresh = ask.refreshes();
        if refresh {
            self.refreshing = self.refreshing.saturating_sub(1);
        }
        let ok = message.get("ok").and_then(Value::as_bool) == Some(true);
        let result = message.get("result").cloned().unwrap_or(Value::Null);
        if let Ask::Query(query) = ask {
            self.answered(query, message, ok, result);
            return;
        }
        if !ok {
            let refusal = self.refused(message);
            match ask {
                Ask::Hello => {
                    self.stop();
                    self.state = State::Refused(refusal.sentence());
                    return;
                }
                // A game without an active profile has no list, and neither
                // has a profile that kjk cannot read. The Mods tab says so
                // itself, so this is no notice.
                Ask::List => {
                    // The answer about the game that Mods showed before says
                    // nothing about the game that it shows now.
                    if self.list_asked == self.list_of {
                        self.view.listing = None;
                        self.view.list_refused = true;
                    }
                }
                // The batch's `end` fails too, and says why then.
                Ask::Batch => {
                    let why = refusal.sentence_with(&self.view.names, &[]);
                    self.batch_error.get_or_insert(why);
                }
                Ask::Apply => self.edit_refused(refusal),
                _ => self.errors.push(refusal.sentence()),
            }
        } else {
            match ask {
                Ask::Hello => {
                    self.state = State::Ready;
                    self.refresh();
                }
                Ask::Status => {
                    self.view.rev = result.get("rev").and_then(Value::as_u64).unwrap_or(0);
                    // A service with `state` messages says when kjk starts
                    // and stops, so its last message counts.
                    if self.view.live.is_none() {
                        self.view.running =
                            result.get("running").and_then(Value::as_bool) == Some(true);
                        self.view.playing = read::<Vec<Playing>>(result.get("playing"));
                    }
                    self.view.games = read::<Vec<GameLine>>(result.get("games"));
                }
                Ask::Profiles => self.view.profiles = read::<Vec<Profile>>(Some(&result)),
                Ask::Access if self.view.live.is_some() => {}
                Ask::Access | Ask::AccessChange => {
                    self.view.access = Some(read::<Access>(Some(&result)));
                }
                Ask::History => {
                    let mut history = read::<Vec<HistoryLine>>(Some(&result));
                    for line in &mut history {
                        line.name_mods(&self.view.names);
                        line.name_items(&self.view.items);
                    }
                    self.view.history = history;
                }
                // A list that does not read is left out, so that the window
                // never shows an empty list in its place.
                Ask::List => match serde_json::from_value::<Listing>(result) {
                    Ok(listing) => self.listed(listing),
                    Err(why) => push_log(&self.log, &format!("The list did not read: {why}")),
                },
                Ask::Library => {
                    self.view.library = Arc::new(Library::new(read(Some(&result))));
                    self.name_mods();
                }
                Ask::Pending => {
                    let mut plans = read::<Vec<view::Plan>>(Some(&result));
                    for plan in &mut plans {
                        self.view.name_issues(&mut plan.predicted.issues_added);
                        self.view.name_issues(&mut plan.predicted.issues_solved);
                    }
                    self.view.plans = plans;
                }
                Ask::Batch | Ask::Query(_) => {}
                Ask::Apply => self.edit_applied(&result),
            }
        }
        if refresh && self.refreshing == 0 {
            self.view.loaded = true;
            if std::mem::take(&mut self.refresh_again) {
                self.refresh();
            }
        }
    }

    /// The answer to a query. Only the newest request of each kind counts.
    /// An add that the service applied counts as an edit, so the list shows
    /// its revision and loads again. After a conflict everything loads
    /// again, so that the player can press the same button once more.
    fn answered(&mut self, query: Query, message: &Value, ok: bool, result: Value) {
        let id = message.get("id").and_then(Value::as_u64);
        self.progress.retain(|out, _| Some(*out) != id);
        let answer = if ok {
            Ok(result)
        } else {
            Err(self.refused(message))
        };
        if query.makes_revision() {
            self.sending = false;
            match &answer {
                Ok(result) => {
                    if result.get("restored").is_some() {
                        self.checks.library_changed();
                    }
                    self.made_revision(result);
                }
                Err(refusal) => self.after_refusal(refusal),
            }
        } else if query == Query::Check {
            self.checks.answered(ok);
            if ok {
                // The check may have found new issues, so the list loads
                // again. After a check that failed kjk keeps the old ones.
                self.refresh();
            }
        } else if let (Query::Folders, Ok(result)) = (query, &answer) {
            let folders = read::<view::Folders>(Some(result));
            self.library_is(&folders.library);
            // The next `state` message comes only a moment later, and
            // Settings shows the folders of the last one.
            if let Some(live) = &mut self.view.live {
                live.folders = folders;
            }
        }
        if self.queries.get(&query).copied() != id {
            return;
        }
        self.queries.remove(&query);
        self.answers.insert(query, answer);
    }

    /// Reads a refusal, and writes it to the log for the report.
    fn refused(&self, message: &Value) -> Refusal {
        let refusal = Refusal::read(message);
        let line = format!("Refused with {}: {}", refusal.code, refusal.message);
        push_log(&self.log, &line);
        refusal
    }

    /// What happens to the requests that wait behind a refused one. After a
    /// conflict they are dropped, because they were made on an old list.
    /// After another refusal the next one goes.
    fn after_refusal(&mut self, refusal: &Refusal) {
        if refusal.conflict() {
            self.fail_waiting(refusal);
        }
        self.go_on();
    }

    /// Sends the next request that makes a revision. When none waits,
    /// everything loads again, because a list that comes while a request is
    /// out is left out. That holds also after a refusal: the list on screen
    /// may show an edit that kjk refused.
    fn go_on(&mut self) {
        self.send_next();
        if !self.editing() {
            self.refresh();
        }
    }

    /// Sends one request and remembers what it asked. Returns its ID, or
    /// `None` when no service runs.
    fn ask(&mut self, ask: Ask, mut request: Value) -> Option<u64> {
        let stdin = self.run.as_mut().and_then(|run| run.stdin.as_mut())?;
        let id = self.next_id;
        self.next_id += 1;
        request["id"] = json!(id);
        // A service that went away ends its run, which the next poll reads.
        writeln!(stdin, "{request}")
            .and_then(|()| stdin.flush())
            .ok()?;
        self.asked.insert(id, ask);
        Some(id)
    }

    /// Sends `request` as the newest query of its kind. The answer of an
    /// older one of the same kind is dropped. A query that makes a revision
    /// waits for the player's edits, and a second one is left out while the
    /// first has no answer, so that a double-click adds a mod only once.
    pub fn query(&mut self, query: Query, request: Value) {
        if query.makes_revision() && self.asking(query) {
            return;
        }
        self.answers.remove(&query);
        if !self.is_ready() {
            let refusal = Refusal::new(STOPPED, "The mod service is not running.");
            self.answers.insert(query, Err(refusal));
            return;
        }
        if query.makes_revision() {
            self.outbox.push_back(Waiting {
                request,
                what: Making::Query(query),
            });
            self.send_next();
            return;
        }
        self.send_query(query, request);
    }

    fn send_query(&mut self, query: Query, request: Value) {
        match self.ask(Ask::Query(query), request) {
            Some(id) => {
                self.queries.insert(query, id);
            }
            // The service went away, which the next poll reads.
            None => {
                let refusal = Refusal::new(STOPPED, "The mod service is not running.");
                self.answers.insert(query, Err(refusal));
            }
        }
    }

    /// Forgets the query, so that its answer is dropped when it comes.
    pub fn cancel(&mut self, query: Query) {
        self.outbox.retain(|waiting| !waiting.is_query(query));
        if let Some(id) = self.queries.remove(&query) {
            self.progress.remove(&id);
        }
        self.answers.remove(&query);
    }

    /// Whether a query of this kind has no answer yet.
    pub fn asking(&self, query: Query) -> bool {
        self.queries.contains_key(&query)
            || self.outbox.iter().any(|waiting| waiting.is_query(query))
    }

    /// The answer of the query, once it came. The window takes it once.
    pub fn take_answer(&mut self, query: Query) -> Option<Answer> {
        self.answers.remove(&query)
    }

    /// How far the query has come, from its `progress` messages.
    pub fn progress_of(&self, query: Query) -> Option<&Progress> {
        self.progress.get(self.queries.get(&query)?)
    }

    /// Sends the `apply` of `commands` to `target` (`{"profile": slug}` or
    /// `{"game": key}`) as a query. [`Query::DryRun`] asks only what the
    /// commands would do.
    pub fn apply_query(&mut self, query: Query, target: Value, commands: Vec<Value>) {
        let mut request = target;
        request["op"] = json!("apply");
        request["commands"] = json!(commands);
        if query == Query::DryRun {
            request["dry_run"] = json!(true);
        }
        self.query(query, request);
    }

    /// Whether kjk runs the full check of the shown profile now.
    pub fn checking(&self) -> bool {
        (self.view.listing.as_ref()).is_some_and(|listing| self.checks.running(&listing.profile))
    }

    /// Asks for the full check of the shown profile, when `check` says that
    /// it is due. Returns how long until the client must look again. An
    /// older service has no such check.
    pub fn check_shown(&mut self, now: Instant) -> Option<Duration> {
        if !self.is_ready() || !self.has("check") || self.asking(Query::Check) || self.editing() {
            return None;
        }
        let listing = self.view.listing.clone()?;
        let (profile, rev) = (listing.profile.as_str(), listing.rev);
        match (self.checks).next(profile, rev, listing.health.check_needed(), now) {
            check::Next::Nothing => None,
            check::Next::Wait(wait) => Some(wait),
            check::Next::Ask => {
                self.checks.asked(profile, rev);
                let mut request = self.list_target();
                request["op"] = json!("check");
                self.query(Query::Check, request);
                None
            }
        }
    }

    /// Asks again for everything, after the player chose the folder of a
    /// game. The full check runs once more when kjk says that it is old.
    pub fn game_folder_changed(&mut self) {
        self.checks.game_folder_changed();
        self.refresh();
    }

    /// The issues in the field `key` of the answer to a dry run, with the
    /// mods' names in place of their ids. `adding` is the id and the name of
    /// the mod that the player adds, which no list has yet.
    pub fn issues_in(&self, answer: &Value, key: &str, adding: (&str, &str)) -> Vec<Issue> {
        let mut issues = read::<Vec<Issue>>(answer.get(key));
        let names = self.view.names.with(adding);
        for issue in &mut issues {
            issue.name_mods(&names);
        }
        issues
    }

    /// Reads the names of the mods again, after a new list or a new library.
    fn name_mods(&mut self) {
        self.view.names = Names::new(&self.view.library, self.view.listing.as_deref());
    }

    /// Asks again for the games, the profiles, the access mode and the
    /// history. A refresh that runs already is followed by one more. The
    /// library and the list come before the history and the plans, whose
    /// texts name mods.
    pub fn refresh(&mut self) {
        if !self.is_ready() {
            return;
        }
        if self.refreshing > 0 {
            self.refresh_again = true;
            return;
        }
        let mut asks = vec![
            (Ask::Status, json!({ "op": "status" })),
            (Ask::Profiles, json!({ "op": "profiles" })),
            (Ask::Access, json!({ "op": "access" })),
            (Ask::Library, json!({ "op": "library" })),
        ];
        if self.list_of.is_some() {
            let mut request = self.list_target();
            request["op"] = json!("list");
            asks.push((Ask::List, request));
        }
        self.list_asked = self.list_of.clone();
        asks.extend([
            (Ask::History, json!({ "op": "history", "count": HISTORY })),
            (Ask::Pending, json!({ "op": "pending" })),
        ]);
        for (ask, request) in asks {
            self.refreshing += 1;
            self.ask(ask, request);
        }
    }

    /// Whether a refresh waits for answers.
    pub fn refreshing(&self) -> bool {
        self.refreshing > 0
    }

    /// Lists the mods of `profile` from now on, or those of the active profile
    /// of `game` (`k1` or `tsl`) when it is `None`. Showing a profile does not
    /// make it the active one.
    pub fn show(&mut self, game: &str, profile: Option<&str>) {
        let of = ListOf {
            game: game.to_string(),
            profile: profile.map(str::to_string),
        };
        if self.list_of.as_ref() == Some(&of) {
            return;
        }
        self.view.opened = of.profile.clone().map(|slug| (of.game.clone(), slug));
        self.list_of = Some(of);
        // The profile that the player opened can become the active one. The
        // list on screen stays then.
        let shown = self.view.shown_in(game);
        let same = |listing: &Arc<Listing>| Some(&listing.profile) == shown.as_ref();
        if !self.view.listing.as_ref().is_some_and(same) {
            self.view.listing = None;
            self.view.list_refused = false;
            self.view.shown = 0;
        }
        self.refresh();
    }

    /// A new list from the service. A list of another game or profile than
    /// the one that Mods shows now was asked for before the player switched,
    /// so it is left out. While the player's edits are out, the list
    /// stays as the window shows it, and the refresh after the last answer
    /// brings the service's list. A list older than the one shown is a
    /// refresh that started before an edit, and it is left out too.
    fn listed(&mut self, mut listing: Listing) {
        self.view.items.learn(&listing);
        if self.editing() || self.list_asked != self.list_of {
            return;
        }
        let same_profile =
            (self.view.listing.as_ref()).is_some_and(|shown| shown.profile == listing.profile);
        if same_profile && listing.rev < self.view.shown {
            return;
        }
        if !self.has("game_setup") {
            listing.setup = None;
        }
        self.view.shown = listing.rev;
        self.view.names = Names::new(&self.view.library, Some(&listing));
        self.view.name_issues(&mut listing.issues);
        self.view.listing = Some(Arc::new(listing));
        self.view.list_refused = false;
    }

    /// Whether an edit of the player, or another request that makes a
    /// revision, waits for the service's answer.
    pub fn editing(&self) -> bool {
        self.sending || !self.outbox.is_empty()
    }

    /// The revision the window shows: the list's, or the newest revision
    /// when no list shows.
    fn expect_rev(&self) -> u64 {
        if self.view.listing.is_some() {
            self.view.shown
        } else {
            self.view.rev
        }
    }

    /// Makes `slug` the active profile of its game, as the player.
    pub fn use_profile(&mut self, slug: &str) {
        let command = json!({ "cmd": "profile_use", "slug": slug });
        self.edit(Edit::Commands(vec![command]), |_| {});
    }

    /// Sends `edit` as the player, as one revision. `local` makes the same
    /// change in the list the window shows, so that the window shows it at
    /// once. Edits go one at a time, each with the revision that the answer
    /// to the one before it named. The service refuses an edit when another
    /// program changed the mods since that revision.
    pub fn edit(&mut self, edit: Edit, local: impl FnOnce(&mut Listing)) {
        if !self.is_ready() {
            return;
        }
        if let Some(listing) = self.view.listing.as_mut() {
            local(Arc::make_mut(listing));
        }
        self.outbox.push_back(Waiting {
            request: self.edit_target(),
            what: Making::Edit(edit),
        });
        self.send_next();
    }

    /// Whether an undo or a restore can go now. It cannot while another
    /// change is on its way, or while the history lacks the newest change,
    /// because it would then take back a change that the player did not
    /// mean.
    pub fn can_undo(&self) -> bool {
        self.is_ready() && !self.editing() && self.view.history_current()
    }

    /// Sends the next waiting request that makes a revision, unless one is
    /// out.
    fn send_next(&mut self) {
        if self.sending {
            return;
        }
        let Some(Waiting { mut request, what }) = self.outbox.pop_front() else {
            return;
        };
        let expect_rev = match &what {
            Making::Edit(_) => self.expect_rev(),
            Making::Query(_) => self.view.rev.max(self.view.shown),
        };
        request["expect_rev"] = json!(expect_rev);
        self.sending = true;
        let edit = match what {
            Making::Edit(edit) => edit,
            Making::Query(query) => {
                self.send_query(query, request);
                self.sending = self.queries.contains_key(&query);
                return;
            }
        };
        self.switching = edit.part();
        match edit {
            Edit::Commands(commands) => {
                request["op"] = json!("apply");
                request["commands"] = json!(commands);
                self.ask(Ask::Apply, request);
            }
            Edit::Lines(lines) => {
                self.batch_error = None;
                request["op"] = json!("begin");
                self.ask(Ask::Batch, request);
                for line in lines {
                    self.ask(Ask::Batch, json!({ "op": "run", "line": line }));
                }
                self.ask(Ask::Apply, json!({ "op": "end" }));
            }
        }
        // A request that could not be written ends the run, and the next
        // poll starts the service again.
        if !self.asked.values().any(|ask| *ask == Ask::Apply) {
            self.sending = false;
        }
    }

    /// The profile an edit changes: the one the list shows, or else the one
    /// that Mods waits for. The service needs one when both games have an
    /// active profile.
    fn edit_target(&self) -> Value {
        match &self.view.listing {
            Some(listing) => json!({ "profile": listing.profile }),
            None => self.list_target(),
        }
    }

    /// The target of a request about what the Mods tab lists.
    fn list_target(&self) -> Value {
        (self.list_of.as_ref()).map_or_else(|| json!({}), ListOf::target)
    }

    /// The service applied an edit: the list shows its revision now, and
    /// the next edit goes.
    fn edit_applied(&mut self, result: &Value) {
        self.sending = false;
        self.applies_on_next_start =
            result.get("applies_on_next_start").and_then(Value::as_bool) == Some(true);
        if let Some((part, on)) = self.switching.take() {
            let mods = |key: &str| (result.get(key).and_then(Value::as_array)).map_or(0, Vec::len);
            let profile = result.get("profile").and_then(Value::as_str);
            self.switched.push(PartSwitch {
                profile: profile.unwrap_or_default().to_string(),
                part,
                on,
                pauses: mods("pauses"),
                resumes: mods("resumes"),
            });
        }
        self.made_revision(result);
    }

    /// A request of the launcher made the revision that `result` names.
    /// The list shows it, the next edit goes with it, and the list loads
    /// again once no edit is out.
    fn made_revision(&mut self, result: &Value) {
        if let Some(rev) = result.get("rev").and_then(Value::as_u64) {
            self.view.shown = self.view.shown.max(rev);
            self.view.rev = self.view.rev.max(rev);
            // Only the result of `patch` has `replaces`.
            let made = (result.pointer("/results/0")).filter(|made| made.get("replaces").is_some());
            if let Some(name) = made.and_then(|made| made["mod"].as_str()) {
                self.made_patch = Some((rev, name.to_string()));
            }
        }
        self.go_on();
    }

    /// The service refused an edit. The edits after it were made on a list
    /// that did not happen, so they are dropped, and the list loads again.
    fn edit_refused(&mut self, refusal: Refusal) {
        self.sending = false;
        let why_batch = self.batch_error.take();
        self.outbox.retain(|waiting| !waiting.is_edit());
        self.after_refusal(&refusal);
        if refusal.conflict() {
            self.conflict = true;
        } else {
            let why = || refusal.sentence_with(&self.view.names, &[]);
            self.errors.push(why_batch.unwrap_or_else(why));
        }
    }

    /// Picks the AI access mode, as the player.
    pub fn set_mode(&mut self, mode: Mode) {
        self.ask(
            Ask::AccessChange,
            json!({ "op": "access", "change": mode.word() }),
        );
    }

    /// Turns Pause AI on or off, as the player.
    pub fn set_paused(&mut self, paused: bool) {
        let change = if paused { "pause" } else { "resume" };
        self.ask(
            Ask::AccessChange,
            json!({ "op": "access", "change": change }),
        );
    }

    /// Whether the launcher started the service again by itself since the
    /// last call.
    pub fn take_restarted(&mut self) -> bool {
        std::mem::take(&mut self.restarted)
    }

    /// The patch that a request of the launcher made since the last call, once
    /// `listing` has it.
    pub fn take_made_patch(&mut self, listing: &Listing) -> Option<String> {
        let made = &mut self.made_patch;
        Some(made.take_if(|(rev, _)| listing.rev >= *rev)?.1)
    }

    /// The refusals of the launcher's requests since the last call.
    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }

    /// Whether the service refused an edit with `REV_CONFLICT` since the
    /// last call. The client has asked for the new list already.
    pub fn take_conflict(&mut self) -> bool {
        std::mem::take(&mut self.conflict)
    }

    /// The changes that arrived since the last call.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Whether a change of the launcher came back since the last call
    /// with the word that it waits for the next start of kjk.
    pub fn take_applies_on_next_start(&mut self) -> bool {
        std::mem::take(&mut self.applies_on_next_start)
    }

    /// What the changes did that turned a part of the game on or off and
    /// that the service applied since the last call.
    pub fn take_switches(&mut self) -> Vec<PartSwitch> {
        std::mem::take(&mut self.switched)
    }

    /// A report for a chat or a bug report: the version, the program, how
    /// the service ended, and its last error lines.
    pub fn report(&self) -> String {
        let mut text = String::from("kjk mod service report\n");
        if let Some(target) = &self.target {
            text.push_str(&format!("Version: {}\n", target.title));
            text.push_str(&format!("Program: {}\n", target.program.display()));
        }
        text.push_str(&format!(
            "The launcher started the service {}.\n",
            view::count(self.starts, "time")
        ));
        if let Some(end) = &self.last_end {
            text.push_str(&format!("The last run ended like this: {end}\n"));
        }
        let log = self.log_text();
        if !log.trim().is_empty() {
            text.push_str("The service's last error lines:\n");
            text.push_str(&log);
            text.push('\n');
        }
        text
    }

    /// How many runs the client started.
    pub fn starts(&self) -> usize {
        self.starts
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// How a run ends with exit code 2, the code of a command that kjk's
/// command-line parser refuses.
const EXIT_2: &str = "The service exited with code 2.";

fn describe_end(status: Option<ExitStatus>) -> String {
    match status.and_then(|status| status.code()) {
        Some(2) => EXIT_2.to_string(),
        Some(code) => format!("The service exited with code {code}."),
        None => "The service ended without an exit code.".to_string(),
    }
}

/// `value` read as `T`, or `T`'s default when it does not read.
fn read<T: for<'de> Deserialize<'de> + Default>(value: Option<&Value>) -> T {
    value
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

fn push_log(log: &Mutex<VecDeque<String>>, line: &str) {
    if let Ok(mut log) = log.lock() {
        log.push_back(names::plain(line));
        while log.len() > LOG_LINES {
            log.pop_front();
        }
    }
}

/// Starts `<program> mod serve` with threads that read its output.
fn spawn(target: &Target, wake: Wake, log: Arc<Mutex<VecDeque<String>>>) -> Result<Run, String> {
    let mut command = Command::new(&target.program);
    command
        .args(["mod", "serve"])
        .envs(crate::config::kjk_env())
        .current_dir(existing(&target.dir))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut program = Program::start(command, Kind::Helper).map_err(|e| {
        format!(
            "The launcher could not start {}: {e}",
            target.program.display()
        )
    })?;
    let ender = program.ender();
    let stdin = program.child.stdin.take();
    let stdout = program.child.stdout.take();
    let stderr = program.child.stderr.take();
    let (tx, events) = mpsc::channel();
    if let Some(stderr) = stderr {
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                push_log(&log, &line);
            }
        });
    }
    std::thread::spawn(move || {
        if let Some(stdout) = stdout {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(Event::Line(line)).is_ok() {
                    wake();
                }
            }
        }
        // A service without output says nothing more, so it has to end.
        let status = program.wait(STOP_GRACE).or_else(|| program.end());
        // The error output may still be on its way when the service ends.
        std::thread::sleep(Duration::from_millis(50));
        let _ = tx.send(Event::Ended(status));
        wake();
    });
    Ok(Run {
        program: ender,
        stdin,
        events,
        started: Instant::now(),
        said_hello: false,
    })
}

/// The folder itself, or the current folder when it is gone.
fn existing(dir: &Path) -> &Path {
    if dir.is_dir() {
        dir
    } else {
        Path::new(".")
    }
}

#[cfg(all(test, unix))]
mod tests;
