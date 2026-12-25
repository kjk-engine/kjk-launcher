//! What the launcher says after `kjk mod try` ended. The command answers with
//! one JSON object, also when the trial failed.

use crate::adding::sentence;
use crate::command::End;
use crate::my_mods::{first_problem, problem};
use crate::service::names::quoted;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A sentence for the player about a program that did not do what the player
/// wanted.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub words: String,
    pub show: Option<Show>,
}

/// The button that opens the folder with a log.
pub const LOG_FOLDER: &str = "Open log folder";

/// A button that opens a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Show {
    pub button: &'static str,
    pub folder: PathBuf,
}

impl Show {
    /// A button that opens the folder with `file`, or `None` when kjk names
    /// the file without its folder.
    pub fn folder_of(button: &'static str, file: &Path) -> Option<Show> {
        let folder = file.parent()?;
        (!folder.as_os_str().is_empty()).then(|| Show {
            button,
            folder: folder.to_path_buf(),
        })
    }
}

/// What to say after the trial of the mod `name` in `folder`, or `None` when
/// the game ended as it should.
pub fn after_trial(end: &End, name: &str, folder: &Path) -> Option<Said> {
    // An older kjk answers `"ok": true` also when the trial failed, and a newer
    // one answers `"ok": false`. `failure` says why in both.
    let ended = match end {
        End::Answer { said, .. } => said["failure"].as_str().map(|failure| (said, failure)),
        _ => None,
    };
    let (why, log) = match (ended, end) {
        (None, End::Answer { said, worked: true }) if said["ok"] == true => return None,
        (Some((answer, failure)), _) => {
            let log = answer["log_files"][0].as_str().map(PathBuf::from);
            // Without a log the game did not start, and kjk's reason is only
            // that the mod has mistakes. The first mistake says more.
            let issues = answer["untrusted_metadata"]["issues"].as_array();
            let issues = issues.into_iter().flatten().filter_map(Value::as_str);
            let mistake = first_problem(issues, folder).filter(|_| log.is_none());
            (mistake.unwrap_or_else(|| problem(failure, folder)), log)
        }
        (None, _) => (other_reason(end, folder), None),
    };
    Some(Said {
        words: format!("Trying {} did not work. {why}", quoted(name)),
        show: log.and_then(|log| Show::folder_of(LOG_FOLDER, &log)),
    })
}

/// Why a command did not work that does not say it in `failure`.
fn other_reason(end: &End, folder: &Path) -> String {
    const NO_ANSWER: &str = "kjk ended without an answer.";
    match end {
        End::TooLong => "kjk took too long, so the launcher stopped it.".into(),
        End::NotStarted(why) => format!("kjk could not start. {}", sentence(why)),
        End::NotNow(why) => why.clone(),
        End::NoAnswer => NO_ANSWER.into(),
        End::Answer { said: answer, .. } => {
            let words = answer["message"].as_str();
            words.map_or_else(|| NO_ANSWER.into(), |words| problem(words, folder))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FOLDER: &str = "/kjk/studio/projects/red-saber";

    fn trial(end: End) -> Option<Said> {
        after_trial(&end, "Red \"Saber\"", Path::new(FOLDER))
    }

    fn answer(said: Value, worked: bool) -> End {
        End::Answer { said, worked }
    }

    /// An answer of `kjk mod try`, with `change` made to it.
    fn tried(change: impl FnOnce(&mut Value)) -> End {
        let mut said = json!({
            "failure": null,
            "game": "k1",
            "log_files": ["/kjk/mods/trials/17-red-saber/log.txt"],
            "log_left_out": 0,
            "mod": "red-saber",
            "notes": [],
            "ok": true,
            "pictures": [],
            "tried": "The game started with the lightsaber.",
            "untrusted_metadata": {
                "issues": [], "log": [], "said": [], "shown": [], "untrusted": true,
            },
        });
        change(&mut said);
        let worked = said["failure"].is_null();
        answer(said, worked)
    }

    #[test]
    fn a_trial_that_ended_well_needs_no_words() {
        assert_eq!(trial(tried(|_| {})), None);
        // A warning about the mod is no reason for a notice.
        let warned = tried(|answer| {
            answer["untrusted_metadata"]["issues"] = json!(["a.toml: no such model"]);
        });
        assert_eq!(trial(warned), None);
    }

    #[test]
    fn a_failed_trial_says_why_and_shows_its_log() {
        let crash = tried(|answer| {
            answer["failure"] = json!("The game ended with an error (exit status: 101).");
            answer["untrusted_metadata"]["issues"] = json!(["a.toml: no such model"]);
        });
        let said = trial(crash).unwrap();
        assert_eq!(
            said.words,
            "Trying \"Red 'Saber'\" did not work. The game ended with an error (exit status: 101)."
        );
        let folder = PathBuf::from("/kjk/mods/trials/17-red-saber");
        let button = "Open log folder";
        assert_eq!(said.show, Some(Show { button, folder }));
    }

    #[test]
    fn a_failed_trial_reads_the_same_from_an_older_and_a_newer_kjk() {
        let failed = |ok: bool, worked: bool| {
            let End::Answer { mut said, .. } = tried(|_| {}) else {
                unreachable!()
            };
            said["ok"] = json!(ok);
            said["failure"] = json!("The game did not open.");
            trial(answer(said, worked)).unwrap()
        };
        let newer = failed(false, false);
        assert_eq!(
            newer.words,
            "Trying \"Red 'Saber'\" did not work. The game did not open."
        );
        assert!(newer.show.is_some());
        assert_eq!(failed(true, false), newer);
        assert_eq!(failed(true, true), newer);
        // An error without a reason is still an error.
        let End::Answer { said, .. } = tried(|_| {}) else {
            unreachable!()
        };
        assert!(trial(answer(said, false)).is_some());
    }

    #[test]
    fn a_trial_that_never_started_names_the_first_mistake() {
        // The answers of kjk to three mistakes.
        let cases = [
            (
                json!(["red-saber/models/w_1.kjkmdl.toml: line 47: unclosed array, expected `]`"]),
                "Line 47 of models/w_1.kjkmdl.toml has a mistake (unclosed array, expected `]`).",
            ),
            (
                json!([
                    format!("{FOLDER}/rules/bad.toml: rulebook override parse error: TOML parse error at line 2, column 5"),
                    "  |",
                    "2 | x = ",
                    "  |     ^",
                    "string values must be quoted, expected literal string",
                    format!("{FOLDER}/rules/worse.toml: unknown rule path `run.speed`"),
                ]),
                "Line 2 of rules/bad.toml has a mistake (string values must be quoted, expected literal string).",
            ),
            (
                json!([
                    format!("{FOLDER}/rules/balance.toml: unknown rule path `run.speed`"),
                    format!("{FOLDER}/rules/other.toml: unknown rule path `jump.height`"),
                ]),
                "rules/balance.toml has a mistake (unknown rule path `run.speed`).",
            ),
        ];
        for (issues, sentence) in cases {
            let end = tried(|answer| {
                answer["failure"] = json!("Correct what kjk mod check found, and try again.");
                answer["log_files"] = json!([]);
                answer["untrusted_metadata"]["issues"] = issues;
            });
            let said = trial(end).unwrap();
            let words = format!("Trying \"Red 'Saber'\" did not work. {sentence}");
            assert_eq!((said.words, said.show), (words, None));
        }
    }

    #[test]
    fn a_log_without_a_folder_has_no_button() {
        let failed = tried(|answer| {
            answer["failure"] = json!("The game did not open.");
            answer["log_files"] = json!(["log.txt"]);
        });
        assert_eq!(trial(failed).unwrap().show, None);
    }

    #[test]
    fn a_command_without_a_usable_answer_says_so() {
        let refused = json!({
            "error_code": "BAD_REQUEST",
            "message": "This works only with mods for KOTOR and KOTOR II.",
            "ok": false,
        });
        for (end, reason) in [
            (
                answer(refused, false),
                "This works only with mods for KOTOR and KOTOR II.",
            ),
            (answer(json!({}), true), "kjk ended without an answer."),
            (answer(json!({}), false), "kjk ended without an answer."),
            (End::NoAnswer, "kjk ended without an answer."),
            (
                End::NotNow("A game is already open. Close it first.".into()),
                " A game is already open. Close it first.",
            ),
            (
                End::NotStarted("no such file".into()),
                "kjk could not start. No such file.",
            ),
            (
                End::TooLong,
                "kjk took too long, so the launcher stopped it.",
            ),
        ] {
            let said = trial(end).unwrap();
            assert!(said.words.ends_with(reason), "{}", said.words);
            assert_eq!(said.show, None);
        }
    }
}
