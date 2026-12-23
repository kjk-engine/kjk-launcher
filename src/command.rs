//! Commands of kjk that run beside the launcher's window. The trial of a mod
//! prints one JSON object when it ends. `crate::helper` starts and ends the
//! programs.

use crate::helper::{Ender, Kind, Program};
use serde_json::Value;
use std::io::Read;
use std::process::{ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The most bytes of an answer that the launcher reads. The answer to a trial
/// has the messages of the game in it.
const LONGEST_ANSWER: u64 = 4 * 1024 * 1024;

/// How often a thread looks whether its command ended.
const TICK: Duration = Duration::from_millis(50);

/// How long the launcher waits for the last words of a command that ended.
const PATIENCE: Duration = Duration::from_secs(3);

/// How a command ended.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    /// The command printed the JSON object `said`. A command that failed
    /// prints one too.
    Answer {
        said: Value,
        /// Whether the command ended with the exit code 0.
        worked: bool,
    },
    /// The command ended without an object that the launcher can read.
    NoAnswer,
    /// The command could not start, for this reason.
    NotStarted(String),
    /// The launcher did not start the command, for this reason.
    NotNow(String),
    /// The command took too long, so the launcher stopped it.
    TooLong,
}

/// What the launcher asks of a command from another thread.
#[derive(Default)]
struct Asked {
    /// Whether the command has to stop, because it takes too long.
    stop: bool,
    /// The program, from its start on.
    program: Option<Ender>,
}

type Shared = Arc<Mutex<Asked>>;

fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Asked> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A command that opens a game and ends with it. The game goes on when nobody
/// has this any more.
pub struct Running {
    shared: Shared,
    end: Receiver<End>,
}

impl Running {
    /// Starts `command` on a thread of its own, once `before` allows it. An
    /// error of `before` says why the command cannot start now. `wake` runs
    /// once the command ended.
    pub fn start_game(
        command: Command,
        before: impl FnOnce() -> Result<(), String> + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> Running {
        let shared = Shared::default();
        let (tx, end) = mpsc::channel();
        let asked = shared.clone();
        std::thread::spawn(move || {
            let end = match before() {
                Ok(()) => run(command, &asked),
                Err(why) => End::NotNow(why),
            };
            let _ = tx.send(end);
            wake();
        });
        Running { shared, end }
    }

    /// How the command ended, or `None` while it runs.
    pub fn end(&self) -> Option<End> {
        match self.end.try_recv() {
            Ok(end) => Some(end),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(End::NoAnswer),
        }
    }

    /// Stops the command and every program that it started, because it takes
    /// too long. Does not wait: `end` says when they are gone.
    pub fn give_up(&self) {
        let mut asked = lock(&self.shared);
        asked.stop = true;
        if let Some(program) = &asked.program {
            program.end();
        }
    }

    /// The number of the program, while it runs.
    pub fn number(&self) -> Option<u32> {
        let program = lock(&self.shared).program.clone()?;
        (!program.gone().given()).then_some(program.number)
    }
}

fn run(mut command: Command, shared: &Shared) -> End {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    match output(command, Kind::Game, None, shared) {
        Err(end) => end,
        Ok((words, worked)) => match serde_json::from_slice(&words) {
            Ok(said @ Value::Object(_)) => End::Answer { said, worked },
            _ => End::NoAnswer,
        },
    }
}

/// What the helper `command` printed when it ended with the exit code 0
/// within `limit`.
pub fn text_of(command: Command, limit: Duration) -> Option<String> {
    let shared = Shared::default();
    match output(command, Kind::Helper, Some(limit), &shared) {
        Ok((words, true)) => String::from_utf8(words).ok(),
        _ => None,
    }
}

/// Runs `command` to its end. Returns what it printed and whether it ended
/// with the exit code 0, or how it ended without that.
fn output(
    command: Command,
    kind: Kind,
    limit: Option<Duration>,
    shared: &Shared,
) -> Result<(Vec<u8>, bool), End> {
    let stopped = || lock(shared).stop;
    if stopped() {
        return Err(End::TooLong);
    }
    let started = Instant::now();
    let mut program =
        Program::start(command, kind).map_err(|error| End::NotStarted(error.to_string()))?;
    lock(shared).program = Some(program.ender());
    let words = program.child.stdout.take().map(read);
    let status = loop {
        let status = program.ended();
        let late = limit.is_some_and(|limit| started.elapsed() > limit);
        if stopped() || (late && status.is_none()) {
            program.end();
            return Err(End::TooLong);
        }
        if let Some(status) = status {
            break status;
        }
        std::thread::sleep(TICK);
    };
    // A program that the command started can still have its output open.
    let ended = Instant::now();
    while let Some(words) = &words {
        match words.recv_timeout(TICK) {
            Ok(words) => return Ok((words, status.success())),
            Err(_) if ended.elapsed() > PATIENCE => break,
            Err(_) if stopped() => return Err(End::TooLong),
            Err(_) => {}
        }
    }
    Err(End::NoAnswer)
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::helper::tests::{family, goes, number_file, number_in, runs, shell, FAMILIES};
    use serde_json::json;
    use std::path::Path;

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

    /// Runs `command` as a game that can start at once.
    fn game(command: Command) -> Running {
        Running::start_game(command, || Ok(()), || {})
    }

    #[test]
    fn a_command_ends_with_its_answer_or_with_the_reason_for_none() {
        let long = r#"i=0; while [ $i -lt 700 ]; do printf '%8192s' x; i=$((i+1)); done"#;
        let answer = |said: Value, worked| End::Answer { said, worked };
        let cases = [
            (r#"echo '{"a": 1}'"#, answer(json!({ "a": 1 }), true)),
            // A failed command says why in the same way.
            (
                r#"echo '{"failure": "no"}'; echo words >&2; exit 2"#,
                answer(json!({ "failure": "no" }), false),
            ),
            ("echo words", End::NoAnswer),
            ("echo '[1]'", End::NoAnswer),
            ("exit 1", End::NoAnswer),
            (long, End::NoAnswer),
        ];
        for (script, end) in cases {
            let (tx, woken) = mpsc::channel();
            let wake = move || {
                let _ = tx.send(());
            };
            let running = Running::start_game(shell(script), || Ok(()), wake);
            assert_eq!(wait(&running), end, "{script}");
            assert!(woken.recv_timeout(PATIENCE).is_ok(), "the window sleeps on");
        }
        let nowhere = wait(&game(Command::new("/no/such/kjk")));
        assert!(matches!(nowhere, End::NotStarted(why) if !why.is_empty()));
    }

    /// Runs a command until the launcher stops it. The command writes the
    /// number of its last program into the file, and this returns the number.
    type Stops = fn(Command, &Path) -> String;

    #[test]
    fn a_stopped_command_takes_the_programs_that_it_started_along() {
        let ways: [(&str, Stops); 2] = [
            ("give-up", |command, file| {
                let running = game(command);
                let last = number_in(file);
                assert!(runs(&last));
                running.give_up();
                assert_eq!(wait(&running), End::TooLong);
                last
            }),
            ("late", |command, file| {
                assert_eq!(text_of(command, Duration::from_secs(2)), None);
                number_in(file)
            }),
        ];
        for (name, stop) in ways {
            // The program of the third one ends by itself.
            for (kind, script) in &FAMILIES[..2] {
                let what = format!("command-{name}-{kind}");
                let file = number_file(&what);
                let last = stop(family(script, &file), &file);
                goes(&last, &what);
            }
        }
    }

    #[test]
    fn a_program_that_keeps_the_output_open_ends_with_its_command() {
        let file = number_file("command-output");
        let mut command = shell(FAMILIES[2].1);
        command.arg("sh").arg(&file).stdout(Stdio::piped());
        let started = Instant::now();
        assert_eq!(text_of(command, PATIENCE).as_deref(), Some(""));
        assert!(started.elapsed() < PATIENCE, "it waited for the output");
        goes(&number_in(&file), "the output");
    }

    #[test]
    fn a_command_has_a_number_while_it_runs() {
        let running = game(shell("sleep 600"));
        while running.number().is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(running.end(), None);
        running.give_up();
        assert_eq!(wait(&running), End::TooLong);
        assert_eq!(running.number(), None);
    }

    #[test]
    fn a_command_that_stops_before_its_start_never_starts() {
        let file = number_file("command-early");
        let (go, wait_for) = mpsc::channel::<()>();
        let before = move || {
            let _ = wait_for.recv();
            Ok(())
        };
        let running = Running::start_game(family("echo 1 > \"$1\"", &file), before, || {});
        running.give_up();
        go.send(()).unwrap();
        assert_eq!(wait(&running), End::TooLong);
        assert!(!file.exists());
        let refused = Running::start_game(shell("exit 0"), || Err("Not now.".into()), || {});
        assert_eq!(wait(&refused), End::NotNow("Not now.".into()));
    }

    #[test]
    fn a_game_goes_on_when_nobody_waits_for_it() {
        let file = number_file("command-game");
        let running = game(family(FAMILIES[0].1, &file));
        let last = number_in(&file);
        drop(running);
        std::thread::sleep(4 * TICK);
        assert!(runs(&last));
        let ended = Command::new("kill").arg(&last).status();
        assert!(ended.unwrap().success());
    }
}
