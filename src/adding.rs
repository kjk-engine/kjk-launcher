//! What the add sheet shows about an archive or folder before it changes
//! anything: whether the mod updates one in the profile, the warnings that
//! the add would bring, and why an archive cannot be added (section 6.4 of
//! `docs/mod-manager-plan.md` in kjk).

use crate::game_setup;
use crate::service::names::{quoted, Names};
use crate::service::view::{and_list, count, Inspection, Issue, Listing, ModRow};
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
    /// The file is no archive that kjk can add.
    NotAMod,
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

/// Reads a refusal of `inspect` or `add` for the file or folder `file`.
///
/// kjk gives most of these refusals the same code, so the launcher tells
/// them apart by kjk's own words. A message can also name the archive, such
/// as `/downloads/password-door.zip: invalid zip`, so the launcher looks
/// for the words of the error only after that name.
pub fn classify(refusal: &Refusal, file: &Path) -> Failure {
    let message = refusal.message.trim();
    match refusal.code.as_str() {
        "PATH_DENIED" => return Failure::Refused,
        "ARCHIVE_INVALID" => {}
        _ => return Failure::Other(refusal.sentence()),
    }
    if message.starts_with("kjk cannot read RAR archives") {
        return Failure::Rar(sentence(message));
    }
    if message.starts_with("the archive or folder has") {
        return Failure::TooBig(sentence(message));
    }
    if message.starts_with("mod.toml:") {
        return Failure::Other(
            "The mod's own file mod.toml has a mistake. Only the mod's author can correct it."
                .into(),
        );
    }
    if message.starts_with("the mod's ID") {
        return Failure::Other(
            "The mod's ID cannot be the name of a folder. Only the mod's author can correct it."
                .into(),
        );
    }
    let name = (file.file_name()).map(|name| name.to_string_lossy().into_owned());
    let after_name = (name.filter(|name| !name.is_empty()))
        .and_then(|name| message.rfind(&name).map(|at| at + name.len()));
    let error = match after_name {
        Some(at) => &message[at..],
        None => message.rsplit(": ").next().unwrap_or(message),
    };
    let error = error.to_lowercase();
    if error.contains("turned into a link") {
        Failure::Refused
    } else if error.contains("is not a .zip") {
        Failure::NotAMod
    } else if error.contains("password") || error.contains("encrypted") {
        Failure::Password
    } else {
        Failure::Damaged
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
            Failure::NotAMod => (
                "This is not a mod that kjk can add.",
                "You can add a .zip, .7z or .kjkmod file, or a folder.",
            ),
            Failure::WrongGame(game) => {
                let then = if has_profiles(game) {
                    format!("You can add it to your {} profile.", game_name(game))
                } else {
                    "kjk can only add mods for KOTOR and KOTOR II.".into()
                };
                return (format!("This mod is for {}.", game_name(game)), then);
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
            Failure::WrongGame(game) if has_profiles(game) => {
                Some((Remedy::OtherGame, format!("Add to {}", game_name(game))))
            }
            _ => None,
        }
    }
}

/// The name of the game with the key `game`.
pub fn game_name(game: &str) -> &'static str {
    match game {
        "tsl" => "KOTOR II",
        "ja" => "Jedi Academy",
        _ => "KOTOR",
    }
}

/// Whether the game with the key `game` has profiles that mods go into.
/// Jedi Academy has none.
pub fn has_profiles(game: &str) -> bool {
    matches!(game, "k1" | "tsl")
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

/// The sheet's title, such as `Add "New Mod"` or `Update "K1 Community
/// Patch" to 1.10.0`. With `restores`, kjk only puts missing files of the mod
/// back.
pub fn title(found: &Inspection, update: Option<&ModRow>, restores: bool) -> String {
    match (update, found.version()) {
        (Some(row), _) if restores => format!("Restore {}", quoted(row.title())),
        (Some(row), Some(version)) => format!("Update {} to {version}", quoted(row.title())),
        (Some(row), None) => format!("Update {}", quoted(row.title())),
        (None, _) => format!("Add {}", quoted(found.name())),
    }
}

/// The subtitle, such as `2.1 · KOTOR · Plain files · "enclave-2.1.zip"`.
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
    parts.extend(file.file_name().map(|name| quoted(&name.to_string_lossy())));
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

/// The sentence about a new mod that waits for Jedi Academy after its add,
/// when `issue` says so.
fn waits_words(found: &Inspection, issue: &Issue) -> Option<String> {
    if issue.code != game_setup::NEEDS || issue.paused.as_deref() != Some(found.id.as_str()) {
        return None;
    }
    let name = quoted(found.name());
    let off = (issue.fixes.iter()).any(|fix| game_setup::turns_academy_on(&fix.commands));
    if off {
        Some(format!("{name} needs Jedi Academy, which is off in this profile. kjk pauses the mod until you turn Jedi Academy on."))
    } else if issue.title().contains("needs Jedi Academy") {
        Some(format!("{name} needs Jedi Academy, and kjk cannot find it on this computer. kjk pauses the mod until you choose the folder of Jedi Academy."))
    } else {
        // The mod waits for a part that another mod adds.
        None
    }
}

/// What the dry run of an add said about the mod.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// The new warnings, or why kjk refused the dry run. It is empty when
    /// `waits` says everything.
    pub warnings: String,
    /// The sentence about a mod that waits for Jedi Academy after the add.
    pub waits: Option<String>,
    /// Whether the add only puts missing files of the mod back.
    pub restores: bool,
}

impl Outcome {
    /// `added` are the issues that the add brings, and `restored` are the
    /// mods whose missing files it puts back.
    pub fn new(found: &Inspection, mut added: Vec<Issue>, restored: &[String]) -> Outcome {
        let waits = added.iter().find_map(|issue| waits_words(found, issue));
        added.retain(|issue| waits_words(found, issue).is_none());
        let silent = waits.is_some() && added.is_empty();
        Outcome {
            warnings: if silent {
                String::new()
            } else {
                new_warnings(&added)
            },
            waits,
            restores: !restored.is_empty(),
        }
    }

    pub fn refused(refusal: &Refusal) -> Outcome {
        Outcome {
            warnings: refusal.sentence(),
            ..Outcome::default()
        }
    }
}

/// The mods whose missing files the add in `reply` puts back, or did.
pub fn restored(reply: &Value) -> Vec<String> {
    (reply.get("restored").cloned())
        .and_then(|mods| serde_json::from_value(mods).ok())
        .unwrap_or_default()
}

/// The notice after kjk put the missing files of `mods` back, or `None`
/// without any.
pub fn restored_words(mods: &[String], names: &Names) -> Option<String> {
    let names: Vec<String> = mods.iter().map(|id| names.in_quotes(id)).collect();
    (!names.is_empty()).then(|| format!("kjk put the missing files of {} back.", and_list(&names)))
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
        let author =
            |what: &str| Failure::Other(format!("{what} Only the mod's author can correct it."));
        let file = Path::new("/d/password-rar.zip");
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
                refusal("ARCHIVE_INVALID", "/d/password-rar.zip: this archive needs a password"),
                Failure::Password,
                Some(Remedy::ChooseFolder),
            ),
            // A refusal that does not name the file as the launcher does.
            (
                refusal("ARCHIVE_INVALID", "/private/x.7z: the file is encrypted"),
                Failure::Password,
                Some(Remedy::ChooseFolder),
            ),
            // The words are only in the file's own name.
            (
                refusal("ARCHIVE_INVALID", "/d/password-rar.zip: invalid Zip archive"),
                Failure::Damaged,
                None,
            ),
            (
                refusal(
                    "ARCHIVE_INVALID",
                    "/d/password-rar.zip turned into a link after kjk checked it, so kjk did not read it",
                ),
                Failure::Refused,
                None,
            ),
            (
                refusal(
                    "ARCHIVE_INVALID",
                    "/d/password-rar.zip is not a .zip, .7z or .kjkmod file or a folder",
                ),
                Failure::NotAMod,
                None,
            ),
            (
                refusal("ARCHIVE_INVALID", "mod.toml: expected `=` at line 3"),
                author("The mod's own file mod.toml has a mistake."),
                None,
            ),
            (
                refusal(
                    "ARCHIVE_INVALID",
                    "the mod's ID \"a:b\" cannot name a folder on every system, so kjk cannot add it",
                ),
                author("The mod's ID cannot be the name of a folder."),
                None,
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
                refusal("IO", "/d/a: No space left on device (os error 28)"),
                Failure::Other("The disk is full.".into()),
                None,
            ),
        ];
        for (refusal, failure, remedy) in cases {
            let found = classify(&refusal, file);
            assert_eq!(found, failure, "{refusal:?}");
            assert_eq!(found.remedy().map(|(r, _)| r), remedy, "{refusal:?}");
            let (what, then) = found.lines();
            assert!(what.ends_with('.') && then.ends_with('.'), "{what} {then}");
        }
        let wrong = Failure::WrongGame("tsl".into());
        assert_eq!(wrong.lines().0, "This mod is for KOTOR II.");
        assert_eq!(wrong.remedy().unwrap().1, "Add to KOTOR II");
        let none = Failure::WrongGame("ja".into());
        assert_eq!(none.lines().0, "This mod is for Jedi Academy.");
        assert_eq!(none.remedy(), None, "Jedi Academy has no profile");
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
                false,
                "Update \"enclave\" to 2.1",
            ),
            (
                found("enclave", None, None),
                Some("enclave"),
                false,
                "Update \"enclave\"",
            ),
            // kjk already has this version, but its files are missing.
            (
                found("enclave", None, Some("2.1")),
                Some("enclave"),
                true,
                "Restore \"enclave\"",
            ),
            (
                found("install", None, None),
                None,
                false,
                "Add \"Dantooine Enclave Expansion\"",
            ),
            (
                found("other", None, Some("1")),
                None,
                false,
                "Add \"Dantooine Enclave Expansion\"",
            ),
        ];
        for (found, update, restores, sheet_title) in cases {
            let row = updates(&found, &listing);
            assert_eq!(row.map(|r| r.name.as_str()), update);
            assert_eq!(title(&found, row, restores), sheet_title);
        }
    }

    #[test]
    fn the_subtitle_names_version_game_kind_and_file() {
        let file = Path::new("/d/dantooine-enclave-2.1.zip");
        let cases = [
            (
                found("e", Some("k1"), Some("2.1")),
                "2.1 · KOTOR · Plain files · \"dantooine-enclave-2.1.zip\"",
            ),
            (
                found("e", None, None),
                "Plain files · \"dantooine-enclave-2.1.zip\"",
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

    /// The answers of kjk about a new mod that needs Jedi Academy.
    #[test]
    fn a_dry_run_says_that_a_new_mod_waits_for_jedi_academy() {
        let found = Inspection {
            id: "sabers".into(),
            untrusted_metadata: json!({ "name": "Saber Forms Expanded" }),
            ..Inspection::default()
        };
        let pause = |code: &str, mod_id: &str, fix: &str, title: &str| -> Issue {
            serde_json::from_value(json!({
                "code": code,
                "severity": "problem",
                "mods": [mod_id],
                "paused": mod_id,
                "fixes": [{ "label": "Fix", "commands": [fix] }],
                "untrusted_metadata": { "title": title },
            }))
            .unwrap()
        };
        let off = pause("M103", "sabers", game_setup::ACADEMY_ON, "It is paused.");
        let missing = "\"Saber Forms Expanded\" needs Jedi Academy, and kjk cannot find it.";
        let missing = pause("M103", "sabers", "disable sabers", missing);
        let part = pause("M103", "sabers", "disable sabers", "It needs a part.");
        let other = pause("M103", "hilts", game_setup::ACADEMY_ON, "Hilts are paused.");
        let is_off = "\"Saber Forms Expanded\" needs Jedi Academy, which is off in this profile. kjk pauses the mod until you turn Jedi Academy on.";
        let is_missing = "\"Saber Forms Expanded\" needs Jedi Academy, and kjk cannot find it on this computer. kjk pauses the mod until you choose the folder of Jedi Academy.";
        let cases = [
            (vec![], Some("No new warnings."), None),
            (vec![off.clone()], None, Some(is_off)),
            (vec![missing], None, Some(is_missing)),
            (vec![part], Some("1 new warning. It needs a part."), None),
            // Another mod of the profile waits for it.
            (
                vec![other.clone()],
                Some("1 new warning. Hilts are paused."),
                None,
            ),
            (
                vec![off, other],
                Some("1 new warning. Hilts are paused."),
                Some(is_off),
            ),
        ];
        for (added, warnings, waits) in cases {
            let outcome = Outcome::new(&found, added, &[]);
            assert_eq!(outcome.warnings, warnings.unwrap_or_default());
            assert_eq!(outcome.waits.as_deref(), waits);
            assert!(!outcome.restores);
        }
    }

    #[test]
    fn an_add_names_the_mods_whose_files_kjk_put_back() {
        let names = Names::of([("hk-voice", "HK Voice"), ("robes", "Robes")]);
        let cases = [
            (json!({ "rev": 4 }), None),
            (
                json!({ "restored": ["hk-voice"] }),
                Some("kjk put the missing files of \"HK Voice\" back."),
            ),
            (
                json!({ "restored": ["hk-voice", "robes"] }),
                Some("kjk put the missing files of \"HK Voice\" and \"Robes\" back."),
            ),
        ];
        for (reply, words) in cases {
            let mods = restored(&reply);
            assert_eq!(restored_words(&mods, &names).as_deref(), words);
            let outcome = Outcome::new(&Inspection::default(), Vec::new(), &mods);
            assert_eq!(outcome.restores, words.is_some());
        }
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
        let command = add_command(Path::new("/d/a.zip"), Some("Full install"));
        assert_eq!(command["option"], "Full install");
        assert_eq!(add_command(Path::new("/d/a.zip"), None).get("option"), None);
    }
}
