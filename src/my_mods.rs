//! The mods that the player and their AIs made, which Create shows as
//! cards. This module reads the answer of kjk's mod service to `my_mods` and
//! writes the words of a card. `ui::create` draws the cards.
//!
//! The name, the makers and the errors of a mod come from the mod's own
//! files. They can be long, or have any signs in them. Every function here
//! that returns such text returns one line of a limited length.

use crate::adding::game_name;
use crate::kjk_report::Game;
use crate::service::names::one_line;
use crate::service::view::{actor_name, and_list};
use serde::Deserialize;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// The most characters of a mod's own text that the launcher shows. A card
/// has room for less, and the hover text shows this much.
pub const LONGEST: usize = 160;

/// The most makers of a mod that the launcher reads.
const MAKERS: usize = 20;

/// The maker of a mod that the player made without an AI.
const YOU: &str = "You";

/// The maker of a mod that an AI made without its name.
const AN_AI: &str = "An AI";

/// One folder of My mods.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MyMod {
    /// The mod's ID, or the name of a folder that kjk cannot read. Two
    /// folders can have the same ID.
    pub id: String,
    pub folder: PathBuf,
    /// `k1`, `tsl` or `ja`. It is `None` for a folder that kjk cannot read.
    pub game: Option<String>,
    /// The template of `kjk mod new` that the mod was made from.
    pub template: Option<String>,
    /// The slugs of the profiles that have the mod.
    pub used_by: Vec<String>,
    /// The file of the mod's picture, once kjk made one.
    pub picture: Option<PathBuf>,
    untrusted_metadata: Written,
}

/// What the mod's author wrote, and why kjk cannot read the mod.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Written {
    name: Option<String>,
    authors: Vec<String>,
    error: Option<String>,
}

/// The mods in `answer`, the service's answer to `my_mods`. An entry with
/// another shape is left out.
pub fn read(answer: &Value) -> Vec<MyMod> {
    (answer.as_array().into_iter().flatten())
        .filter_map(|entry| MyMod::deserialize(entry).ok())
        .filter(|one| !one.folder.as_os_str().is_empty())
        .map(MyMod::shortened)
        .collect()
}

/// Whether `a` and `b` are one folder. kjk names the folder of a mod in My
/// mods from the folder of the profiles, with `..` in it. The launcher looks
/// only at the names, and not at the disk.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    let plain = |path: &Path| {
        let mut out = PathBuf::new();
        for part in path.components() {
            match part {
                Component::ParentDir => {
                    out.pop();
                }
                Component::CurDir => {}
                other => out.push(other),
            }
        }
        out
    };
    plain(a) == plain(b)
}

/// The folder of My mods. The mods say where it is. Without one, it is in
/// kjk's folder `root`.
pub fn home(mods: &[MyMod], root: &Path) -> PathBuf {
    (mods.first().and_then(|one| one.folder.parent()))
        .map_or_else(|| root.join("studio").join("projects"), Path::to_path_buf)
}

impl MyMod {
    /// The mod with short texts of its author, so that the window does not
    /// read long ones on every frame.
    fn shortened(mut self) -> MyMod {
        let written = &mut self.untrusted_metadata;
        let name = one_line(written.name.as_deref().unwrap_or(""), LONGEST);
        written.name = Some(name).filter(|name| !name.is_empty());
        written.authors = (written.authors.iter().take(MAKERS))
            .map(|author| one_line(author, LONGEST))
            .filter(|author| !author.is_empty())
            .collect();
        written.error = (written.error.as_deref()).map(|error| problem(error, &self.folder));
        self.id = one_line(&self.id, LONGEST);
        self
    }

    /// The mod's name, or its ID when it has no name.
    pub fn name(&self) -> &str {
        (self.untrusted_metadata.name.as_deref()).unwrap_or(&self.id)
    }

    /// Why kjk cannot read the mod, as a sentence, or `None` for a mod that
    /// it can read.
    pub fn error(&self) -> Option<&str> {
        self.untrusted_metadata.error.as_deref()
    }

    /// The name of the mod's game, for the tag on its picture.
    pub fn game_tag(&self) -> Option<&'static str> {
        self.game.as_deref().map(game_name)
    }

    /// Whether the page shows the mod while it shows only the mods for
    /// `game`. It shows every mod while `game` is `None`.
    pub fn shows_for(&self, game: Option<Game>) -> bool {
        game.is_none_or(|game| self.game.as_deref() == Some(game.key()))
    }

    /// Who made the mod, such as "By you" or "By Claude and 1 more".
    pub fn maker(&self) -> Option<String> {
        first_and_more("By", &self.makers())
    }

    fn makers(&self) -> Vec<&str> {
        (self.untrusted_metadata.authors.iter())
            .map(|author| match author.as_str() {
                YOU => "you",
                AN_AI => "an AI",
                other => actor_name(other),
            })
            .collect()
    }

    /// The profiles that have the mod, such as "In Restored and fixed and 1
    /// more". `profile` names a profile by its slug.
    pub fn place(&self, profile: impl Fn(&str) -> String) -> String {
        first_and_more("In", &self.profiles(profile)).unwrap_or_else(|| "In no profile".into())
    }

    fn profiles(&self, profile: impl Fn(&str) -> String) -> Vec<String> {
        (self.used_by.iter())
            .map(|slug| one_line(&profile(slug), LONGEST))
            .collect()
    }

    /// Every maker and every profile, for the hover text and for screen
    /// readers.
    pub fn in_full(&self, profile: impl Fn(&str) -> String) -> String {
        let makers = self.makers();
        let place = match self.profiles(profile).as_slice() {
            [] => "In no profile".to_string(),
            profiles => format!("In {}", and_list(profiles)),
        };
        if makers.is_empty() {
            return place;
        }
        format!("By {} · {place}", and_list(&makers))
    }
}

/// `word` and the first of `names`, with how many more there are, or `None`
/// without a name.
fn first_and_more<T: AsRef<str>>(word: &str, names: &[T]) -> Option<String> {
    let (first, rest) = names.split_first()?;
    let first = first.as_ref();
    Some(match rest.len() {
        0 => format!("{word} {first}"),
        more => format!("{word} {first} and {more} more"),
    })
}

/// kjk's words for a mistake in a mod, as a sentence that names the file
/// and the line when kjk does. `folder` is the mod's folder, which the
/// sentence leaves out.
pub fn problem(words: &str, folder: &Path) -> String {
    let words = without_folder(words, folder);
    let Some((file, rest)) = words.split_once(": ").filter(|(file, _)| is_file(file)) else {
        return crate::adding::sentence(&one_line(&words, LONGEST));
    };
    let (line, reason) = match toml_mistake(rest) {
        Some((line, reason)) => (Some(line), reason),
        None => match numbered(rest) {
            Some((line, reason)) => (Some(line), reason),
            None => (None, rest),
        },
    };
    let file = one_line(file, LONGEST);
    let place = match line {
        Some(line) => format!("Line {line} of {file} has a mistake"),
        None => format!("{file} has a mistake"),
    };
    let reason = one_line(reason, LONGEST);
    let reason = reason.trim_end_matches('.');
    if reason.is_empty() {
        format!("{place}.")
    } else {
        format!("{place} ({reason}).")
    }
}

/// The first mistake in `found`, which is what kjk found in the mod in
/// `folder`. kjk splits the words about one mistake into lines, and only the
/// first of these lines names the file.
pub fn first_problem<'a>(
    found: impl IntoIterator<Item = &'a str>,
    folder: &Path,
) -> Option<String> {
    let mut lines = found.into_iter().map(|line| without_folder(line, folder));
    let mut first = lines.next()?;
    let names_file = |line: &String| line.split_once(": ").is_some_and(|(file, _)| is_file(file));
    for line in lines.take_while(|line| !names_file(line)) {
        first.push('\n');
        first.push_str(&line);
    }
    Some(problem(&first, folder))
}

/// `words` with the names of files in `folder` as they are inside it. kjk
/// names such a file with all of its folders, or from the mod's folder on.
fn without_folder(words: &str, folder: &Path) -> String {
    let Some(name) = folder.file_name().map(|name| name.to_string_lossy()) else {
        return words.to_string();
    };
    let folder = folder.to_string_lossy();
    ["/", "\\"].iter().fold(words.to_string(), |words, slash| {
        let words = words.replace(&format!("{folder}{slash}"), "");
        match words.strip_prefix(&format!("{name}{slash}")) {
            Some(inside) => inside.to_string(),
            None => words,
        }
    })
}

/// Whether `text` is the name of a file, such as `rules/balance.toml`. A
/// text with a space is a sentence.
fn is_file(text: &str) -> bool {
    let last = text.rsplit(['/', '\\']).next().unwrap_or(text);
    let Some((stem, ending)) = last.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && ending.starts_with(|c: char| c.is_ascii_alphabetic())
        && ending.chars().all(|c| c.is_ascii_alphanumeric())
        && !text.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '`'))
}

/// The line and the reason in "line 92: unclosed array".
fn numbered(words: &str) -> Option<(&str, &str)> {
    let (line, reason) = words.strip_prefix("line ")?.split_once(": ")?;
    line.chars()
        .all(|c| c.is_ascii_digit())
        .then_some((line, reason))
}

/// The line and the reason in the error of a TOML file. The error shows the
/// line of the file with a `^` below the mistake, and the reason follows
/// the `^`. The service puts all of it on one line.
fn toml_mistake(words: &str) -> Option<(&str, &str)> {
    let (_, rest) = words.split_once("TOML parse error at line ")?;
    let digits = rest.find(|c: char| !c.is_ascii_digit())?;
    let line = (digits > 0).then(|| &rest[..digits])?;
    let mut lines = rest.lines();
    let pointer = |line: &str| {
        let line = line.trim_start().trim_start_matches('|').trim();
        !line.is_empty() && line.chars().all(|c| c == '^')
    };
    let reason = if lines.any(pointer) {
        lines.find(|line| !line.trim().is_empty())
    } else {
        rest.rfind('^').map(|at| &rest[at + 1..])
    };
    Some((line, reason.unwrap_or("").trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The mod of an entry of the service's answer with `change` made to it.
    fn entry(change: impl FnOnce(&mut Value)) -> MyMod {
        let mut entry = json!({
            "id": "kylo-saber",
            "folder": "/kjk/studio/projects/kylo-saber",
            "game": "k1",
            "version": "0.1.0",
            "template": "saber",
            "studio": false,
            "used_by": [],
            "picture": null,
            "untrusted_metadata": {
                "untrusted": true,
                "name": "Kylo Ren's Lightsaber",
                "authors": ["Claude"],
                "description": "Adds a lightsaber.",
            },
        });
        change(&mut entry);
        read(&json!([entry])).remove(0)
    }

    fn profile(slug: &str) -> String {
        match slug {
            "k1cp" => "Restored and fixed".into(),
            "test" => "Test".into(),
            other => other.into(),
        }
    }

    #[test]
    fn a_card_names_the_makers_and_the_profiles() {
        // The makers, the profiles, the card's two parts, and all of it.
        let cases = [
            (
                json!(["Claude"]),
                json!(["k1cp"]),
                Some("By Claude"),
                "In Restored and fixed",
                "By Claude · In Restored and fixed",
            ),
            (
                json!(["claude-code"]),
                json!(["k1cp", "test"]),
                Some("By Claude Code"),
                "In Restored and fixed and 1 more",
                "By Claude Code · In Restored and fixed and Test",
            ),
            (
                json!(["You"]),
                json!([]),
                Some("By you"),
                "In no profile",
                "By you · In no profile",
            ),
            (
                json!(["An AI"]),
                json!([]),
                Some("By an AI"),
                "In no profile",
                "By an AI · In no profile",
            ),
            (
                json!(["You", "Claude", " "]),
                json!(["test", "gone", "k1cp"]),
                Some("By you and 1 more"),
                "In Test and 2 more",
                "By you and Claude · In Test, gone and Restored and fixed",
            ),
            (json!([]), json!([]), None, "In no profile", "In no profile"),
        ];
        for (authors, used_by, maker, place, full) in cases {
            let one = entry(|entry| {
                entry["untrusted_metadata"]["authors"] = authors.clone();
                entry["used_by"] = used_by;
            });
            assert_eq!(one.maker().as_deref(), maker, "{authors}");
            assert_eq!(one.place(profile), place, "{authors}");
            assert_eq!(one.in_full(profile), full, "{authors}");
        }
    }

    #[test]
    fn text_of_the_author_is_one_line_with_a_limit() {
        let long = "x".repeat(100_000);
        let one = entry(|entry| {
            entry["untrusted_metadata"]["name"] = json!(format!("A\nname\t{long}"));
            entry["untrusted_metadata"]["authors"] = json!([long]);
        });
        assert!(one.name().starts_with("A name xxx"));
        let texts = [
            one.name().to_string(),
            one.maker().unwrap(),
            one.in_full(profile),
        ];
        for text in texts {
            assert!(text.chars().count() < 2 * LONGEST, "{}", text.len());
            assert!(text.contains('…') && !text.contains('\n'));
        }
        let nameless = entry(|entry| entry["untrusted_metadata"]["name"] = json!(" \n"));
        assert_eq!(nameless.name(), "kylo-saber");
    }

    #[test]
    fn the_filter_shows_a_mod_for_its_game_and_every_mod_under_all() {
        let filters = [None, Some(Game::K1), Some(Game::Tsl)];
        let cases = [
            (json!("k1"), [true, true, false], Some("KOTOR")),
            (json!("tsl"), [true, false, true], Some("KOTOR II")),
            (json!("ja"), [true, false, false], Some("Jedi Academy")),
            (Value::Null, [true, false, false], None),
        ];
        for (game, shown, tag) in cases {
            let one = entry(|entry| entry["game"] = game.clone());
            assert_eq!(filters.map(|filter| one.shows_for(filter)), shown, "{game}");
            assert_eq!(one.game_tag(), tag);
        }
    }

    #[test]
    fn an_entry_with_another_shape_is_left_out() {
        let answer = json!([
            { "id": "a", "folder": "/mods/a", "new_key": 1, "untrusted_metadata": { "new": {} } },
            { "id": "b", "folder": "/mods/b", "used_by": "all" },
            { "id": "c" },
            "d",
        ]);
        let ids: Vec<String> = read(&answer).into_iter().map(|one| one.id).collect();
        assert_eq!(ids, ["a"]);
        assert!(read(&json!({ "mods": [] })).is_empty());
    }

    #[test]
    fn the_folder_of_my_mods_is_where_the_mods_are() {
        let root = Path::new("/kjk");
        assert_eq!(home(&[], root), Path::new("/kjk/studio/projects"));
        let moved = entry(|entry| entry["folder"] = json!("/other/place/kylo-saber"));
        assert_eq!(home(&[moved], root), Path::new("/other/place"));
    }

    #[test]
    fn a_folder_named_from_the_profiles_is_the_same_folder() {
        let one = Path::new("/kjk/studio/projects/one");
        for (other, same) in [
            ("/kjk/profiles/../studio/projects/one", true),
            ("/kjk/./studio/projects/one/", true),
            ("/kjk/profiles/../studio/projects/two", false),
            ("/kjk/studio/projects", false),
        ] {
            assert_eq!(same_folder(one, Path::new(other)), same, "{other}");
        }
    }

    #[test]
    fn a_problem_names_the_file_and_the_line() {
        // These are answers of kjk, except for the last three.
        let cases = [
            (
                "/mods/one/mod.toml: invalid mod.toml syntax: TOML parse error at line 1, column 8   | 1 | id = \"x   |        ^ invalid basic string, expected `\"` ",
                "Line 1 of mod.toml has a mistake (invalid basic string, expected `\"`).",
            ),
            (
                "/mods/one/mod.toml: invalid mod.toml syntax: TOML parse error at line 1, column 8\n  |\n1 | id = \"x^\n  |        ^^\ninvalid basic string, expected `\"`\n",
                "Line 1 of mod.toml has a mistake (invalid basic string, expected `\"`).",
            ),
            (
                "models/w_lghtsbr_152.kjkmdl.toml: line 92: unclosed array, expected `]`",
                "Line 92 of models/w_lghtsbr_152.kjkmdl.toml has a mistake (unclosed array, expected `]`).",
            ),
            (
                "/mods/one/rules/balance.toml: unknown rule path `run.speed`",
                "rules/balance.toml has a mistake (unknown rule path `run.speed`).",
            ),
            (
                "the mod has no item to draw.",
                "The mod has no item to draw.",
            ),
            (
                "The game ended with an error (exit status: 101).",
                "The game ended with an error (exit status: 101).",
            ),
            (
                "/mods/one\\rules\\balance.toml: TOML parse error at line 12, column 1",
                "Line 12 of rules\\balance.toml has a mistake.",
            ),
            ("mod.toml: ", "mod.toml has a mistake."),
            ("See evil.com: click here", "See evil.com: click here."),
        ];
        for (words, sentence) in cases {
            assert_eq!(problem(words, Path::new("/mods/one")), sentence, "{words}");
        }
        let long = format!("a.toml: {}", "word ".repeat(9000));
        assert!(problem(&long, Path::new("")).chars().count() < 2 * LONGEST);
    }
}
