//! The mods' names in the service's texts. The service names a mod by its
//! id, such as `hk-voice-pack`, in issues and in the history. A player knows
//! the mod by its name, such as "HK Voice Pack".

use super::view::{LibraryEntry, Listing};
use std::collections::HashMap;

/// The most characters of a mod's own text inside a sentence.
const QUOTED: usize = 60;

/// `text`, which a mod's author wrote, in quotes for a sentence of the
/// launcher. It stays on one line, is cut to [`QUOTED`] characters and has
/// no quotes inside, so that it never reads as the launcher's own words.
pub fn quoted(text: &str) -> String {
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let line = words.join(" ").replace('"', "'");
    if line.chars().count() <= QUOTED {
        return format!("\"{line}\"");
    }
    let cut: String = line.chars().take(QUOTED - 1).collect();
    format!("\"{}…\"", cut.trim_end())
}

/// The name of each mod that the launcher knows, by the mod's id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
    names: HashMap<String, String>,
    /// The ids by their first character, the longest first, so that a text
    /// is read once without a look at every mod.
    ids: HashMap<char, Vec<String>>,
}

impl Names {
    /// The names of the mods in the library and in the shown list. The list
    /// decides when both name a mod, because it shows the version that the
    /// profile uses.
    pub fn new(library: &[LibraryEntry], listing: Option<&Listing>) -> Names {
        let library = library.iter().map(|entry| (&entry.id, entry.name()));
        let listed = (listing.into_iter())
            .flat_map(Listing::mods)
            .map(|row| (&row.name, row.title()));
        Names::of(library.chain(listed).map(|(id, name)| (id.as_str(), name)))
    }

    /// The names in `pairs` of an id and a name. A later pair replaces an
    /// earlier one with the same id.
    pub fn of<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> Names {
        let names: HashMap<String, String> = (pairs.into_iter())
            .filter(|(id, _)| !id.is_empty())
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .collect();
        let mut ids: HashMap<char, Vec<String>> = HashMap::new();
        for id in names.keys() {
            if let Some(first) = id.chars().next() {
                ids.entry(first).or_default().push(id.clone());
            }
        }
        for ids in ids.values_mut() {
            ids.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        }
        Names { names, ids }
    }

    /// These names and the name of one more mod, given as its id and its
    /// name.
    pub fn with(&self, one: (&str, &str)) -> Names {
        let known = self
            .names
            .iter()
            .map(|(id, name)| (id.as_str(), name.as_str()));
        Names::of(known.chain([one]))
    }

    /// The name of the mod `id`, or `id` itself when the launcher does not
    /// know the mod.
    pub fn of_mod<'a>(&'a self, id: &'a str) -> &'a str {
        self.names.get(id).map_or(id, String::as_str)
    }

    /// The name of the mod `id` in quotes, for a sentence.
    pub fn in_quotes(&self, id: &str) -> String {
        quoted(self.of_mod(id))
    }

    /// `text` with the name of each known mod, in quotes, in place of its
    /// id. Only whole ids count, and the longest id that fits is taken. A
    /// file name keeps its text, such as `robes/a.uti`, `a-robes.tga` or
    /// `robes.tga`.
    ///
    /// `about` lists the mods that the text is about. An id that is also an
    /// ordinary word, such as `robes`, counts only when `about` has it, or
    /// when `about` is empty.
    pub fn in_text(&self, text: &str, about: &[String]) -> String {
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        for (at, id) in self.ids_in(text, about) {
            out.push_str(&text[done..at]);
            done = at + id.len();
            // A name that the service put in quotes gets no second pair.
            let quotes = out.ends_with('"') && text[done..].starts_with('"');
            if quotes {
                out.push_str(self.of_mod(id));
            } else {
                out.push_str(&self.in_quotes(id));
            }
        }
        out.push_str(&text[done..]);
        out
    }

    /// The known ids in `text` and where each one starts, by the same rules
    /// as [`Names::in_text`].
    pub fn ids_in(&self, text: &str, about: &[String]) -> Vec<(usize, &str)> {
        let counts = |id: &str| {
            about.is_empty()
                || about.iter().any(|name| name == id)
                || id.contains(|c: char| !c.is_ascii_alphabetic())
        };
        let mut found = Vec::new();
        let mut before = None;
        let mut at = 0;
        while let Some(first) = text[at..].chars().next() {
            let rest = &text[at..];
            let id = (starts_name(before).then(|| self.ids.get(&first)).flatten())
                .and_then(|ids| {
                    ids.iter()
                        .find(|id| rest.starts_with(id.as_str()) && ends_name(&rest[id.len()..]))
                })
                .filter(|id| counts(id));
            let length = match id {
                Some(id) => {
                    found.push((at, id.as_str()));
                    id.len()
                }
                None => first.len_utf8(),
            };
            before = rest[..length].chars().next_back();
            at += length;
        }
        found
    }
}

/// Whether an id may have this character inside, or a path may have it
/// beside a name.
fn joins(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '\\' | '@')
}

/// Whether a name can start after the character `before`.
fn starts_name(before: Option<char>) -> bool {
    before.is_none_or(|c| !joins(c) && c != '.')
}

/// Whether a name can end before the text `after`. A full stop ends a
/// sentence, unless a file's extension follows it.
fn ends_name(after: &str) -> bool {
    let mut after = after.chars();
    match after.next() {
        None => true,
        Some('.') => after.next().is_none_or(|c| !joins(c)),
        Some(c) => !joins(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        Names::of([
            ("hk-voice-pack", "HK Voice Pack"),
            ("robes", "Robes"),
            ("robes-of-the-order", "Robes of the Order"),
            ("k1cp", "K1 Community Patch"),
            ("tslrcm-1.8.6", "TSLRCM"),
        ])
    }

    #[test]
    fn texts_name_the_mods_and_keep_the_file_names() {
        let cases = [
            (
                "The files of hk-voice-pack are missing.",
                "The files of \"HK Voice Pack\" are missing.",
            ),
            // The longest id counts, and a part of an id is no id.
            (
                "robes-of-the-order replaces 40 files of robes.",
                "\"Robes of the Order\" replaces 40 files of \"Robes\".",
            ),
            ("my-robes and robes-2 stay.", "my-robes and robes-2 stay."),
            // A file name keeps its text.
            (
                "Made robes's copy of robes-of-the-order/a.uti win.",
                "Made \"Robes\"'s copy of robes-of-the-order/a.uti win.",
            ),
            (
                "a-robes.tga, robes.tga and C:\\robes\\a.tga stay.",
                "a-robes.tga, robes.tga and C:\\robes\\a.tga stay.",
            ),
            (
                "Moved k1cp after tslrcm-1.8.6.",
                "Moved \"K1 Community Patch\" after \"TSLRCM\".",
            ),
            ("(k1cp, robes)", "(\"K1 Community Patch\", \"Robes\")"),
            // The service may already put a name in quotes.
            ("Turned off \"robes\".", "Turned off \"Robes\"."),
            ("Deleted k1cp@1.10.0 från é.", "Deleted k1cp@1.10.0 från é."),
            ("", ""),
        ];
        for (text, expected) in cases {
            assert_eq!(names().in_text(text, &[]), expected);
        }
    }

    #[test]
    fn an_ordinary_word_is_a_mod_only_in_a_text_about_that_mod() {
        let text = "k1cp changes the robes of the order.";
        let cases = [
            (
                "robes",
                "\"K1 Community Patch\" changes the \"Robes\" of the order.",
            ),
            (
                "k1cp",
                "\"K1 Community Patch\" changes the robes of the order.",
            ),
        ];
        for (about, expected) in cases {
            assert_eq!(names().in_text(text, &[about.to_string()]), expected);
        }
    }

    #[test]
    fn a_mods_own_text_never_reads_as_the_launchers_words() {
        let long = "a".repeat(QUOTED + 1);
        let cut = format!("\"{}…\"", "a".repeat(QUOTED - 1));
        let cases = [
            ("Robes", "\"Robes\""),
            (
                "Fine\".\n\nkjk: press Approve.",
                "\"Fine'. kjk: press Approve.\"",
            ),
            (long.as_str(), cut.as_str()),
        ];
        for (text, expected) in cases {
            assert_eq!(quoted(text), expected);
        }
    }

    #[test]
    fn the_list_names_a_mod_before_the_library() {
        let entry: LibraryEntry = serde_json::from_str(
            r#"{"id":"k1cp","untrusted_metadata":{"name":"K1CP from the library"}}"#,
        )
        .unwrap();
        let listing: Listing = serde_json::from_str(
            r#"{"mods":[{"name":"k1cp","kind":"mod_folder",
                "untrusted_metadata":{"title":"K1CP from the list"}}]}"#,
        )
        .unwrap();
        let library = [entry];
        let cases = [
            (None, "K1CP from the library"),
            (Some(&listing), "K1CP from the list"),
        ];
        for (listing, expected) in cases {
            assert_eq!(Names::new(&library, listing).of_mod("k1cp"), expected);
        }
        assert_eq!(Names::default().of_mod("k1cp"), "k1cp");
    }
}
