//! What the add sheet shows about an archive or folder before it changes
//! anything: whether the mod updates one in the profile, the warnings that
//! the add would bring, and why an archive cannot be added (section 6.4 of
//! `docs/mod-manager-plan.md` in kjk).

use crate::service::view::{count, Inspection, Issue, Listing, ModRow};
use crate::service::Refusal;
use serde_json::{json, Value};
use std::path::Path;

/// Why an archive or folder cannot be added.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    /// The archive tries to write outside its folder (`PATH_DENIED`).
    Refused,
    /// The archive is larger than kjk's limits. The sentence names them.
    TooBig(String),
    /// A password locks the archive.
    Password,
    /// kjk cannot read RAR archives yet. The sentence is kjk's own.
    Rar(String),
    /// kjk cannot read the archive.
    Damaged,
    /// The mod is for the other game, by its key (`k1` or `tsl`).
    WrongGame(String),
    /// Any other refusal, with kjk's sentence.
    Other(String),
}

/// What the player can do on a failure card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remedy {
    /// Choose a folder instead, after unpacking the archive.
    ChooseFolder,
    /// Switch to the other game and add the mod there.
    OtherGame,
}

/// Reads a refusal of `inspect` or `add`.
pub fn classify(refusal: &Refusal) -> Failure {
    let message = refusal.message.trim();
    let lower = message.to_lowercase();
    match refusal.code.as_str() {
        "PATH_DENIED" => Failure::Refused,
        "ARCHIVE_INVALID" if lower.contains("the archive or folder has") => {
            Failure::TooBig(sentence(message))
        }
        "ARCHIVE_INVALID" if lower.contains("password") || lower.contains("encrypted") => {
            Failure::Password
        }
        "ARCHIVE_INVALID" if lower.contains("rar") => Failure::Rar(sentence(message)),
        "ARCHIVE_INVALID" => Failure::Damaged,
        _ => Failure::Other(sentence(message)),
    }
}

/// `text` as a sentence: a capital first letter and a full stop. The name
/// kjk stays in small letters.
pub fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.starts_with("kjk ") {
        return format!(
            "{text}{}",
            if text.ends_with(['.', '!', '?']) {
                ""
            } else {
                "."
            }
        );
    }
    let mut chars = text.chars();
    let mut out: String = chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

impl Failure {
    /// The card's two lines: what went wrong, and what to do.
    pub fn lines(&self) -> (String, String) {
        let (what, then) = match self {
            Failure::Refused => (
                "This archive tries to write outside its folder, so kjk blocked it.",
                "kjk added nothing from it.",
            ),
            Failure::TooBig(why) => {
                return ("This archive is too large for kjk.".into(), why.clone())
            }
            Failure::Password => (
                "A password locks this archive.",
                "Unpack the archive yourself, then add the folder.",
            ),
            Failure::Rar(why) => return ("kjk cannot read this archive.".into(), why.clone()),
            Failure::Damaged => (
                "This archive is damaged.",
                "Download it again from the author's page.",
            ),
            Failure::WrongGame(game) => {
                return (
                    format!("This mod targets {}.", game_name(game)),
                    format!("You can add it to a {} profile instead.", game_name(game)),
                )
            }
            Failure::Other(why) => return ("kjk cannot add this mod.".into(), why.clone()),
        };
        (what.into(), then.into())
    }

    /// The card's button, if it has one.
    pub fn remedy(&self) -> Option<(Remedy, String)> {
        match self {
            Failure::Password | Failure::Rar(_) => {
                Some((Remedy::ChooseFolder, "Choose folder".into()))
            }
            Failure::WrongGame(game) => {
                Some((Remedy::OtherGame, format!("Add to {}", game_name(game))))
            }
            _ => None,
        }
    }
}

/// "KOTOR" or "KOTOR II" for a game key.
pub fn game_name(game: &str) -> &'static str {
    match game {
        "tsl" => "KOTOR II",
        _ => "KOTOR",
    }
}

/// The other game's key.
pub fn other_game(game: &str) -> &'static str {
    if game == "tsl" {
        "k1"
    } else {
        "tsl"
    }
}

/// The game that the inspected mod is for, when it is not `game`.
pub fn wrong_game(found: &Inspection, game: &str) -> Option<String> {
    found.game.clone().filter(|for_game| for_game != game)
}

/// The mod in the profile that the inspected mod updates: the one whose
/// layer has the mod's ID as its name. kjk keeps its position, options,
/// pin and group.
pub fn updates<'a>(found: &Inspection, listing: &'a Listing) -> Option<&'a ModRow> {
    listing.mods().find(|row| row.name == found.id)
}

/// The sheet's title, such as "Add New Mod" or "Update K1 Community Patch
/// to 1.10.0".
pub fn title(found: &Inspection, update: Option<&ModRow>) -> String {
    match (update, found.version()) {
        (Some(row), Some(version)) => format!("Update {} to {version}", row.title()),
        (Some(row), None) => format!("Update {}", row.title()),
        (None, _) => format!("Add {}", found.name()),
    }
}

/// The subtitle, such as "2.1 · KOTOR · Plain files · enclave-2.1.zip".
pub fn subtitle(found: &Inspection, file: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.extend(found.version().map(str::to_string));
    parts.extend(
        found
            .game
            .as_deref()
            .map(|game| game_name(game).to_string()),
    );
    parts.push(found.kind_words().to_string());
    parts.extend(
        file.file_name()
            .map(|name| name.to_string_lossy().into_owned()),
    );
    parts.join(" · ")
}

/// The `add` command for `file`, with the install option the player
/// picked, at the end of the list.
pub fn add_command(file: &Path, option: Option<&str>) -> Value {
    let mut command = json!({ "cmd": "add", "path": file, "at": "end" });
    if let Some(option) = option {
        command["option"] = json!(option);
    }
    command
}

/// What the dry run of an add says about the load position: "No new
/// warnings." or "1 new warning." with the first warning's title.
pub fn new_warnings(added: &[Issue]) -> String {
    match added.first() {
        None => "No new warnings.".into(),
        Some(first) if first.title().is_empty() => {
            format!("{}.", count(added.len(), "new warning"))
        }
        Some(first) => format!(
            "{}. {}",
            count(added.len(), "new warning"),
            sentence(first.title())
        ),
    }
}

/// The issues that a dry run's reply adds.
pub fn issues_added(reply: &Value) -> Vec<Issue> {
    (reply.get("issues_added").cloned())
        .and_then(|issues| serde_json::from_value(issues).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(code: &str, message: &str) -> Refusal {
        Refusal {
            code: code.into(),
            message: message.into(),
            hint: None,
        }
    }

    #[test]
    fn refusals_read_as_failure_cards() {
        let rar = "kjk cannot read RAR archives yet. Unpack the archive with another program, and then add the folder.";
        let cases = [
            (refusal("PATH_DENIED", "x escapes"), Failure::Refused, None),
            (
                refusal(
                    "ARCHIVE_INVALID",
                    "the archive or folder has more than 9 files and folders",
                ),
                Failure::TooBig("The archive or folder has more than 9 files and folders.".into()),
                None,
            ),
            (
                refusal("ARCHIVE_INVALID", "the archive needs a password"),
                Failure::Password,
                Some(Remedy::ChooseFolder),
            ),
            (
                refusal("ARCHIVE_INVALID", rar),
                Failure::Rar(rar.into()),
                Some(Remedy::ChooseFolder),
            ),
            (
                refusal("ARCHIVE_INVALID", "bad zip"),
                Failure::Damaged,
                None,
            ),
            (
                refusal("IO", "disk full"),
                Failure::Other("Disk full.".into()),
                None,
            ),
        ];
        for (refusal, failure, remedy) in cases {
            let found = classify(&refusal);
            assert_eq!(found, failure, "{refusal:?}");
            assert_eq!(found.remedy().map(|(r, _)| r), remedy, "{refusal:?}");
            let (what, then) = found.lines();
            assert!(what.ends_with('.') && then.ends_with('.'), "{what} {then}");
        }
        let wrong = Failure::WrongGame("tsl".into());
        assert_eq!(wrong.lines().0, "This mod targets KOTOR II.");
        assert_eq!(wrong.remedy().unwrap().1, "Add to KOTOR II");
    }

    fn found(id: &str, game: Option<&str>, version: Option<&str>) -> Inspection {
        Inspection {
            kind: "plain_files".into(),
            id: id.into(),
            game: game.map(str::to_string),
            untrusted_metadata: json!({ "name": "Dantooine Enclave Expansion", "version": version }),
            ..Inspection::default()
        }
    }

    #[test]
    fn an_archive_with_a_mod_of_the_profile_updates_it() {
        let listing = Listing {
            mods: vec![
                ModRow {
                    name: "install".into(),
                    kind: "install".into(),
                    ..ModRow::default()
                },
                ModRow {
                    name: "enclave".into(),
                    kind: "mod_folder".into(),
                    ..ModRow::default()
                },
            ],
            ..Listing::default()
        };
        let cases = [
            (
                found("enclave", None, Some("2.1")),
                Some("enclave"),
                "Update enclave to 2.1",
            ),
            (
                found("enclave", None, None),
                Some("enclave"),
                "Update enclave",
            ),
            (
                found("install", None, None),
                None,
                "Add Dantooine Enclave Expansion",
            ),
            (
                found("other", None, Some("1")),
                None,
                "Add Dantooine Enclave Expansion",
            ),
        ];
        for (found, update, sheet_title) in cases {
            let row = updates(&found, &listing);
            assert_eq!(row.map(|r| r.name.as_str()), update);
            assert_eq!(title(&found, row), sheet_title);
        }
    }

    #[test]
    fn the_subtitle_names_version_game_kind_and_file() {
        let file = Path::new("/d/dantooine-enclave-2.1.zip");
        let cases = [
            (
                found("e", Some("k1"), Some("2.1")),
                "2.1 · KOTOR · Plain files · dantooine-enclave-2.1.zip",
            ),
            (
                found("e", None, None),
                "Plain files · dantooine-enclave-2.1.zip",
            ),
        ];
        for (found, expected) in cases {
            assert_eq!(subtitle(&found, file), expected);
        }
        assert_eq!(
            wrong_game(&found("e", Some("tsl"), None), "k1").as_deref(),
            Some("tsl")
        );
        assert_eq!(wrong_game(&found("e", Some("k1"), None), "k1"), None);
        assert_eq!(wrong_game(&found("e", None, None), "k1"), None);
    }

    #[test]
    fn a_dry_run_names_its_new_warnings() {
        let issue = |title: &str| Issue {
            untrusted_metadata: json!({ "title": title }),
            ..Issue::default()
        };
        let cases = [
            (vec![], "No new warnings."),
            (
                vec![issue(
                    "KOTOR 1 Restoration's changes to Vandar's conversation are lost",
                )],
                "1 new warning. KOTOR 1 Restoration's changes to Vandar's conversation are lost.",
            ),
            (vec![issue(""), issue("")], "2 new warnings."),
        ];
        for (added, words) in cases {
            assert_eq!(new_warnings(&added), words);
        }
        let reply = json!({ "issues_added": [{ "code": "M202" }] });
        assert_eq!(issues_added(&reply)[0].code, "M202");
        let command = add_command(Path::new("/d/a.zip"), Some("Full install"));
        assert_eq!(command["option"], "Full install");
        assert_eq!(add_command(Path::new("/d/a.zip"), None).get("option"), None);
    }
}
