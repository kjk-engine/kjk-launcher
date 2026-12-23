//! What the launcher says after `kjk mod try` and `kjk mod pack` ended. Both
//! commands answer with one JSON object, also when they failed.

use crate::adding::sentence;
use crate::command::End;
use crate::my_mods::{first_problem, problem};
use crate::service::names::quoted;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A sentence for the player about a command that ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    /// Whether kjk did what the player wanted.
    pub done: bool,
    pub words: String,
    pub show: Option<Show>,
}

/// A button that opens a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Show {
    pub button: &'static str,
    pub folder: PathBuf,
}

/// What to say after the trial of the mod `name` in `folder`, or `None` when
/// the game ended as it should.
pub fn after_trial(end: &End, name: &str, folder: &Path) -> Option<Said> {
    let (why, log) = match end {
        End::Answer(answer) if answer["ok"] == true => {
            let failure = answer["failure"].as_str()?;
            let log = answer["log_files"][0].as_str().map(PathBuf::from);
            // Without a log the game did not start, and kjk's reason is only
            // that the mod has mistakes. The first mistake says more.
            let issues = answer["untrusted_metadata"]["issues"].as_array();
            let issues = issues.into_iter().flatten().filter_map(Value::as_str);
            let mistake = first_problem(issues, folder).filter(|_| log.is_none());
            (mistake.unwrap_or_else(|| problem(failure, folder)), log)
        }
        other => (other_reason(other, folder)?, None),
    };
    Some(Said {
        done: false,
        words: format!("Trying {} did not work. {why}", quoted(name)),
        show: log.as_deref().and_then(Path::parent).map(|folder| Show {
            button: "Open log folder",
            folder: folder.to_path_buf(),
        }),
    })
}

/// What to say after kjk packed the mod `name` in `folder`, or did not.
pub fn after_pack(end: &End, name: &str, folder: &Path) -> Option<Said> {
    let name = quoted(name);
    if let End::Answer(answer) = end {
        let file = answer["output"]
            .as_str()
            .filter(|_| answer["status"] == "ok");
        if let Some(file) = file.map(Path::new) {
            return Some(Said {
                done: true,
                words: format!("Packed {name}. The file is {}.", file.display()),
                show: file.parent().map(|folder| Show {
                    button: "Show file",
                    folder: folder.to_path_buf(),
                }),
            });
        }
    }
    let why = other_reason(end, folder)?;
    Some(Said {
        done: false,
        words: format!("kjk could not pack {name}. {why}"),
        show: None,
    })
}

/// Why a command did not work, or `None` when the launcher stopped it.
fn other_reason(end: &End, folder: &Path) -> Option<String> {
    const NO_ANSWER: &str = "kjk ended without an answer.";
    Some(match end {
        End::Stopped => return None,
        End::TooLong => "kjk took too long, so the launcher stopped it.".into(),
        End::NotStarted(why) => format!("kjk could not start. {}", sentence(why)),
        End::NoAnswer => NO_ANSWER.into(),
        End::Answer(answer) => {
            let errors = answer["diagnostics"].as_array().into_iter().flatten();
            let mut errors = errors.filter(|one| one["severity"] == "error");
            let first = errors.next().and_then(|one| one["message"].as_str());
            let words = first.or_else(|| answer["message"].as_str());
            words.map_or_else(|| NO_ANSWER.into(), |words| problem(words, folder))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FOLDER: &str = "/kjk/studio/projects/red-saber";

    fn trial(end: End) -> Option<Said> {
        after_trial(&end, "Red \"Saber\"", Path::new(FOLDER))
    }

    fn pack(end: End) -> Option<Said> {
        after_pack(&end, "Red \"Saber\"", Path::new(FOLDER))
    }

    /// An answer of `kjk mod try`, with `change` made to it.
    fn tried(change: impl FnOnce(&mut Value)) -> End {
        let mut answer = json!({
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
        change(&mut answer);
        End::Answer(answer)
    }

    #[test]
    fn a_trial_that_ended_well_or_was_stopped_needs_no_words() {
        assert_eq!(trial(tried(|_| {})), None);
        // A warning about the mod is no reason for a notice.
        let warned = tried(|answer| {
            answer["untrusted_metadata"]["issues"] = json!(["a.toml: no such model"]);
        });
        assert_eq!(trial(warned), None);
        assert_eq!(trial(End::Stopped), None);
        assert_eq!(pack(End::Stopped), None);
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
        assert!(!said.done);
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
    fn a_packed_mod_says_where_its_file_is() {
        let file = "/kjk/studio/projects/red-saber-0.1.0.kjkmod";
        let said = pack(End::Answer(json!({
            "bytes": 1401,
            "converted": [],
            "entries": 3,
            "mod_id": "red-saber",
            "output": file,
            "schema_version": 1,
            "status": "ok",
            "version": "0.1.0",
            "warnings": [],
        })));
        let said = said.unwrap();
        assert!(said.done);
        assert_eq!(
            said.words,
            format!("Packed \"Red 'Saber'\". The file is {file}.")
        );
        let folder = PathBuf::from("/kjk/studio/projects");
        let button = "Show file";
        assert_eq!(said.show, Some(Show { button, folder }));
    }

    #[test]
    fn a_failed_pack_names_the_file_and_the_line() {
        let answer = |message: &str| {
            End::Answer(json!({
                "diagnostics": [
                    { "code": "KJK-W001", "message": "A warning.", "severity": "warning" },
                    { "code": "KJK-M004", "hint": "Correct it.", "message": message, "severity": "error" },
                ],
                "schema_version": 1,
                "status": "error",
            }))
        };
        for (message, sentence) in [
            (
                "models/w_1.kjkmdl.toml: line 92: unclosed array, expected `]`",
                "Line 92 of models/w_1.kjkmdl.toml has a mistake (unclosed array, expected `]`).",
            ),
            (
                "/kjk/studio/projects/red-saber/mod.toml: invalid mod.toml syntax: TOML parse error at line 1, column 6\n  |\n1 | id = \"x\n  |      ^\ninvalid basic string\n",
                "Line 1 of mod.toml has a mistake (invalid basic string).",
            ),
        ] {
            let said = pack(answer(message)).unwrap();
            let words = format!("kjk could not pack \"Red 'Saber'\". {sentence}");
            assert_eq!((said.done, said.words), (false, words));
        }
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
                End::Answer(refused),
                "This works only with mods for KOTOR and KOTOR II.",
            ),
            (End::Answer(json!({})), "kjk ended without an answer."),
            (End::NoAnswer, "kjk ended without an answer."),
            (
                End::NotStarted("no such file".into()),
                "kjk could not start. No such file.",
            ),
            (
                End::TooLong,
                "kjk took too long, so the launcher stopped it.",
            ),
        ] {
            for said in [trial(end.clone()), pack(end)] {
                let said = said.unwrap();
                assert!(said.words.ends_with(reason), "{}", said.words);
                assert_eq!((said.done, said.show), (false, None));
            }
        }
    }
}
