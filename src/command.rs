//! Commands of kjk that run beside the launcher's window, such as a trial of
//! a mod. Each one runs on a thread of its own and prints one JSON object
//! when it ends. The launcher can stop a command with every program that the
//! command started.

use serde_json::Value;
use std::io::Read;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, Signal, System};

/// The most bytes of an answer that the launcher reads. The answer to a trial
/// has the messages of the game in it.
const LONGEST_ANSWER: u64 = 4 * 1024 * 1024;

/// How often a thread looks whether its command ended.
const TICK: Duration = Duration::from_millis(50);

/// How long the launcher waits for the last words of a command that ended,
/// and for a command that it stops while it closes.
const PATIENCE: Duration = Duration::from_secs(3);

/// How a command ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    /// The command printed this JSON object. A command that failed prints
    /// one too.
    Answer(Value),
    /// The command ended without an object that the launcher can read.
    NoAnswer,
    /// The command could not start, for this reason.
    NotStarted(String),
    /// The command took too long, so the launcher stopped it.
    TooLong,
    /// The launcher stopped the command.
    Stopped,
}

/// A command that runs.
pub struct Running {
    stop: Arc<AtomicBool>,
    end: Receiver<End>,
}

impl Running {
    /// Starts `command`, and stops it when it takes longer than `limit`.
    /// `wake` runs once the command ended.
    pub fn start(
        command: Command,
        limit: Option<Duration>,
        wake: impl FnOnce() + Send + 'static,
    ) -> Running {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, end) = mpsc::channel();
        let asked = stop.clone();
        std::thread::spawn(move || {
            let _ = tx.send(run(command, limit, &asked));
            wake();
        });
        Running { stop, end }
    }

    /// How the command ended, or `None` while it runs.
    pub fn end(&self) -> Option<End> {
        match self.end.try_recv() {
            Ok(end) => Some(end),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(End::NoAnswer),
        }
    }

    /// Asks the thread to stop the command. `end` says when it did.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Stops the command and waits until it is gone.
    pub fn stop_now(&self) {
        self.stop();
        let _ = self.end.recv_timeout(PATIENCE);
    }
}

fn run(mut command: Command, limit: Option<Duration>, stop: &AtomicBool) -> End {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::run::no_window(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return End::NotStarted(error.to_string()),
    };
    let words = child.stdout.take().map(read);
    let started = Instant::now();
    loop {
        if matches!(child.try_wait(), Ok(Some(_))) {
            let words = words.and_then(|words| words.recv_timeout(PATIENCE).ok());
            return words.as_deref().map_or(End::NoAnswer, answer);
        }
        if stop.load(Ordering::Relaxed) {
            stop_all(&mut child);
            return End::Stopped;
        }
        if limit.is_some_and(|limit| started.elapsed() > limit) {
            stop_all(&mut child);
            return End::TooLong;
        }
        std::thread::sleep(TICK);
    }
}

/// Reads the words of a command on another thread. It goes on reading after
/// `LONGEST_ANSWER` and forgets the rest, because a command that nobody reads
/// waits and never ends.
fn read(mut from: ChildStdout) -> Receiver<Vec<u8>> {
    let (tx, words) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = (&mut from).take(LONGEST_ANSWER).read_to_end(&mut text);
        let _ = tx.send(text);
        let _ = std::io::copy(&mut from, &mut std::io::sink());
    });
    words
}

fn answer(words: &[u8]) -> End {
    match serde_json::from_slice(words) {
        Ok(value @ Value::Object(_)) => End::Answer(value),
        _ => End::NoAnswer,
    }
}

/// Stops `root` and every program that it started. kjk draws pictures in a
/// second process, which goes on when only the first one ends.
fn stop_all(root: &mut Child) {
    let mut family = vec![Pid::from_u32(root.id())];
    if let Ok(mut system) = System::new() {
        // A held program starts no other one. Windows cannot hold a program,
        // so a second round finds what the first one missed.
        for _ in 0..2 {
            let known = family.len();
            hold(&mut system, &mut family);
            while hold(&mut system, &mut family) {}
            for pid in &family[known..] {
                if let Some(process) = system.process(*pid) {
                    process.kill();
                }
            }
            let _ = root.kill();
        }
    }
    let _ = root.kill();
    let _ = root.wait();
}

/// Holds every program of `family` and adds the ones that they started.
/// Returns whether there were any.
fn hold(system: &mut System, family: &mut Vec<Pid>) -> bool {
    let nothing_else = ProcessRefreshKind::nothing();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, nothing_else);
    let known = family.len();
    let mut next = 0;
    while next < family.len() {
        let parent = family[next];
        if let Some(process) = system.process(parent) {
            process.kill_with(Signal::Stop);
        }
        for (pid, process) in system.processes() {
            if process.parent() == Some(parent) && !family.contains(pid) {
                family.push(*pid);
            }
        }
        next += 1;
    }
    family.len() > known
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    fn wait(running: &Running) -> End {
        let started = Instant::now();
        loop {
            if let Some(end) = running.end() {
                return end;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "it never ends");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn end_of(command: Command, limit: Option<Duration>) -> End {
        let (tx, woken) = mpsc::channel();
        let end = wait(&Running::start(command, limit, move || {
            let _ = tx.send(());
        }));
        assert!(woken.recv_timeout(PATIENCE).is_ok(), "the window sleeps on");
        end
    }

    #[test]
    fn a_command_ends_with_its_answer_or_with_the_reason_for_none() {
        let long = r#"i=0; while [ $i -lt 700 ]; do printf '%8192s' x; i=$((i+1)); done"#;
        let cases = [
            (r#"echo '{"a": 1}'"#, End::Answer(json!({ "a": 1 }))),
            // A failed command says why in the same way.
            (
                r#"echo '{"failure": "no"}'; echo words >&2; exit 2"#,
                End::Answer(json!({ "failure": "no" })),
            ),
            ("echo words", End::NoAnswer),
            ("echo '[1]'", End::NoAnswer),
            ("exit 1", End::NoAnswer),
            (long, End::NoAnswer),
        ];
        for (script, end) in cases {
            assert_eq!(end_of(shell(script), None), end, "{script}");
        }
        let nowhere = end_of(Command::new("/no/such/kjk"), None);
        assert!(matches!(nowhere, End::NotStarted(why) if !why.is_empty()));
    }

    /// Whether the process with the number in `file` runs.
    fn runs(file: &PathBuf) -> bool {
        let pid = std::fs::read_to_string(file).unwrap();
        let ps = Command::new("ps").args(["-p", pid.trim()]).output();
        ps.unwrap().status.success()
    }

    /// A way to stop a command.
    type Stop = fn(&Running);

    #[test]
    fn a_stopped_command_takes_the_programs_that_it_started_along() {
        let limit = Some(Duration::from_millis(700));
        let ways: [(&str, Option<Duration>, Stop, End); 2] = [
            ("stop", None, Running::stop, End::Stopped),
            ("late", limit, |_| {}, End::TooLong),
        ];
        for (name, limit, stop, end) in ways {
            let file = std::env::temp_dir().join(format!(
                "kjk-launcher-command-{name}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_file(&file);
            // A program that a program started, as the game of a trial is.
            let script = format!(
                "sh -c 'sleep 600 & echo $! > \"{}\"; wait'; echo '{{}}'",
                file.display()
            );
            let running = Running::start(shell(&script), limit, || {});
            let there = || std::fs::read_to_string(&file).is_ok_and(|pid| pid.ends_with('\n'));
            while !there() {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(runs(&file), "{name}");
            stop(&running);
            assert_eq!(wait(&running), end, "{name}");
            // The system forgets a program a moment after its end.
            let stopped = Instant::now();
            while runs(&file) {
                let early = stopped.elapsed() < PATIENCE;
                assert!(early, "{name}: the game goes on");
                std::thread::sleep(TICK);
            }
            let _ = std::fs::remove_file(&file);
        }
    }

    #[test]
    fn stop_now_waits_until_the_command_is_gone() {
        let running = Running::start(shell("sleep 600"), None, || {});
        let started = Instant::now();
        running.stop_now();
        assert!(started.elapsed() < PATIENCE);
        assert_eq!(running.end(), Some(End::NoAnswer), "the thread ended");
    }
}
