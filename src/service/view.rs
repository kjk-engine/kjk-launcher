//! What the mod service reports, as the launcher reads it: the games and
//! their active profiles, every profile, the AI access mode and the newest
//! revisions. Every field has a default, so a newer service that adds
//! fields, or leaves one out, still reads.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The actor of the player's own changes.
pub const PERSON: &str = "You";

/// The game keys of the two games that have mods, in the order Play lists
/// them.
pub const GAMES: [&str; 2] = ["k1", "tsl"];

/// The service's state, as the replies to `status`, `profiles`, `access`
/// and `history` report it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// The newest revision.
    pub rev: u64,
    /// Whether kjk runs, by the service's last `status`.
    pub running: bool,
    /// The games that a running kjk plays, by the same `status`. It is empty
    /// while kjk shows its main menu, and with a service that does not
    /// send it.
    pub playing: Vec<Playing>,
    /// Each game with its active profile.
    pub games: Vec<GameLine>,
    pub profiles: Vec<Profile>,
    pub access: Option<Access>,
    /// The newest revisions, newest first.
    pub history: Vec<HistoryLine>,
    /// The mods of the profile that the Mods tab shows, with the window's
    /// own edits already in it while the service has not answered them.
    pub listing: Option<Listing>,
    /// The revision that the mod list shows. The launcher sends it with
    /// every edit, so that the service refuses an edit made on an old list.
    pub shown: u64,
    /// Whether every reply of the first refresh came in.
    pub loaded: bool,
    /// The service's last `state` message, from a service with the feature
    /// `state`.
    pub live: Option<Live>,
    /// Every mod in the library.
    pub library: Vec<LibraryEntry>,
    /// The plans that wait for the player, and the ones the service still
    /// keeps after they were decided.
    pub plans: Vec<Plan>,
}

impl View {
    /// The line of `game` (`k1` or `tsl`).
    pub fn game(&self, game: &str) -> Option<&GameLine> {
        self.games.iter().find(|line| line.game == game)
    }

    /// The profiles of `game`, in the service's order.
    pub fn profiles_of<'a>(&'a self, game: &'a str) -> impl Iterator<Item = &'a Profile> + 'a {
        self.profiles.iter().filter(move |p| p.game == game)
    }

    /// The slugs of the games' active profiles.
    pub fn active_slugs(&self) -> Vec<String> {
        self.games
            .iter()
            .filter_map(|line| line.active.clone())
            .collect()
    }

    /// The library entry of `key` (`<id>@<version>`).
    pub fn entry(&self, key: &str) -> Option<&LibraryEntry> {
        self.library.iter().find(|entry| entry.key() == key)
    }

    /// The name of the profile `slug`.
    pub fn profile_name(&self, slug: &str) -> Option<&str> {
        (self.profiles.iter())
            .find(|p| p.slug == slug)
            .map(|p| p.name.as_str())
    }

    /// The problems and warnings of every active profile together.
    pub fn issues(&self) -> Issues {
        let mut issues = Issues::default();
        for health in self.games.iter().filter_map(|line| line.health.as_ref()) {
            issues.problems += health.problems;
            issues.warnings += health.warnings;
        }
        issues
    }
}

/// A game that a running kjk plays, in the reply to `status`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Playing {
    /// The game key, `k1` or `tsl`.
    pub game: String,
    /// The name of the profile that the game plays.
    pub name: Option<String>,
}

/// One game in the reply to `status`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct GameLine {
    /// `k1` or `tsl`.
    pub game: String,
    /// The active profile's slug.
    pub active: Option<String>,
    /// The active profile's name.
    pub name: Option<String>,
    pub health: Option<Health>,
}

/// A profile's health, as one line and as counts.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Health {
    /// `ready`, or `cant_start` when the game itself cannot load.
    pub state: String,
    pub problems: usize,
    pub warnings: usize,
    /// The mods that problems pause.
    pub paused: Vec<String>,
    /// The line to show, such as `Ready · 2 warnings`.
    pub line: String,
}

impl Health {
    pub fn cant_start(&self) -> bool {
        self.state == "cant_start"
    }
}

/// One profile in the reply to `profiles`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub slug: String,
    pub name: String,
    pub game: String,
    pub active: bool,
    pub locked: bool,
    /// How many mods the profile lists, on or off.
    pub mods: usize,
}

/// The player's choices for AIs, in the reply to `access`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Access {
    pub mode: Mode,
    /// Whether the player paused AI changes.
    pub paused: bool,
}

/// The three AI access modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Allow,
    Ask,
    Off,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Allow, Mode::Ask, Mode::Off];

    /// The word the service takes in `access`.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Allow => "allow",
            Mode::Ask => "ask",
            Mode::Off => "off",
        }
    }

    /// The button's label.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Allow => "Allow",
            Mode::Ask => "Ask first",
            Mode::Off => "Off",
        }
    }

    /// The sentence under the buttons.
    pub fn sentence(self) -> &'static str {
        match self {
            Mode::Allow => "Your AI changes mods and tells you.",
            Mode::Ask => "Your AI asks before changing mods.",
            Mode::Off => "Your AI reads mods only.",
        }
    }
}

/// One revision in the reply to `history`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct HistoryLine {
    pub rev: u64,
    /// Seconds since the Unix epoch.
    pub time: u64,
    pub actor: String,
    /// Whether an AI made the change.
    pub ai: bool,
    /// The slugs of the profiles the revision changed. The service of kjk's
    /// M2 does not list them yet, and then the revision counts for every
    /// active profile.
    pub profiles: Option<Vec<String>>,
    /// The AI session that made the change, such as `mcp-3`.
    pub session: Option<String>,
    /// The plan that the player approved, for a change that waited.
    pub plan: Option<String>,
    pub approved_by: Option<String>,
    /// The revision that an undo took back, or that a redo applied again,
    /// once the service names them. Until then the launcher reads the
    /// summary.
    pub undo_of: Option<u64>,
    pub redo_of: Option<u64>,
    /// The mods that the change touched, once the service names them.
    pub mods: Option<Vec<String>>,
    /// The summary, which can name a mod's files, so the service marks it
    /// as written by others.
    pub untrusted_metadata: Value,
}

impl HistoryLine {
    /// The service's summary of the change, such as `disable k1cp`.
    pub fn summary(&self) -> &str {
        self.untrusted_metadata
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    /// Whether someone other than the player made the change. kjk cannot
    /// tell a person at the command line from an AI, so every actor but
    /// "You" counts.
    pub fn by_others(&self) -> bool {
        self.actor != PERSON
    }

    /// Whether the revision changed one of `profiles`. A revision that does
    /// not list its profiles counts for all of them.
    pub fn touches(&self, profile: &str) -> bool {
        self.profiles
            .as_ref()
            .is_none_or(|changed| changed.iter().any(|p| p == profile))
    }
}

/// The reply to `list`: the mods of one profile in load order, with its
/// health and its issues.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Listing {
    /// The profile's slug.
    pub profile: String,
    pub name: String,
    /// `k1` or `tsl`.
    pub game: String,
    pub locked: bool,
    /// The revision that the service read the profile at.
    pub rev: u64,
    /// Every layer of the profile in load order: the parts of the game
    /// first, then the mods. A mod lower in the list loads later and
    /// replaces files of the mods above it.
    pub mods: Vec<ModRow>,
    pub health: Health,
    pub issues: Vec<Issue>,
    /// The profile's groups. kjk's M2 service does not send them yet, and
    /// then the list shows no groups.
    pub groups: Option<Vec<Group>>,
}

impl Listing {
    /// The mods in load order, without the parts of the game.
    pub fn mods(&self) -> impl Iterator<Item = &ModRow> {
        self.mods.iter().filter(|row| !row.foundation())
    }

    /// The mod named `name`.
    pub fn find(&self, name: &str) -> Option<&ModRow> {
        self.mods.iter().find(|row| row.name == name)
    }

    /// The group of the mod `name`.
    pub fn group_of(&self, name: &str) -> Option<&str> {
        let groups = self.groups.as_deref()?;
        groups
            .iter()
            .find(|group| group.mods.iter().any(|m| m == name))
            .map(|group| group.name.as_str())
    }
}

/// One layer of a profile in the reply to `list`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ModRow {
    /// The layer's name, which the commands use, such as `k1cp`.
    pub name: String,
    /// `install`, `override`, `workshop` and `movie_duels` are parts of the
    /// game. `mod_folder`, `tsl_patch` and `kjkmod` are mods.
    pub kind: String,
    pub enabled: bool,
    pub pinned: bool,
    /// The library entry, such as `k1cp@1.10.0`.
    pub library: Option<String>,
    /// The code of the problem that pauses the mod, such as `M109`.
    pub paused: Option<String>,
    /// The mod's folder or archive, its install option and its hidden
    /// files, which come from the mod, so the service marks them as written
    /// by others.
    pub untrusted_metadata: Value,
}

impl ModRow {
    /// Whether the layer is a part of the game rather than a mod.
    pub fn foundation(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "install" | "override" | "workshop" | "movie_duels"
        )
    }

    /// The name to show. The service sends a mod's own title when it has
    /// one, and kjk's M2 service sends only the layer's name.
    pub fn title(&self) -> &str {
        self.untrusted_metadata
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.trim().is_empty())
            .unwrap_or(&self.name)
    }

    /// Whether the mod is one of the player's own mods in My mods
    /// (`<kjk>/studio/projects/`).
    pub fn mine(&self) -> bool {
        self.untrusted_metadata
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|path| path.replace('\\', "/").contains("studio/projects/"))
    }
}

/// One issue of a profile in the reply to `list`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Issue {
    /// The stable code, such as `M202`.
    pub code: String,
    /// `problem` or `warning`.
    pub severity: String,
    /// The layer names the issue is about.
    pub mods: Vec<String>,
    /// The layer that kjk pauses, for a problem.
    pub paused: Option<String>,
    /// How many files the issue names in all, when the service sends
    /// `pair_warnings`.
    pub file_count: Option<usize>,
    pub fixes: Vec<Fix>,
    /// The title, the body, the files, the path and the error, which can
    /// quote a mod's text.
    pub untrusted_metadata: Value,
}

/// The codes of the warnings where one mod replaces another mod's files or
/// records.
pub const REPLACES: [&str; 4] = ["M201", "M202", "M207", "M208"];

impl Issue {
    pub fn is_problem(&self) -> bool {
        self.severity == "problem" || (self.severity.is_empty() && self.code.starts_with("M1"))
    }

    /// The sentence that says what kjk found.
    pub fn title(&self) -> &str {
        self.untrusted_metadata
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    /// The second line of the issue's card, when the service sends one.
    pub fn body(&self) -> Option<&str> {
        text_of(&self.untrusted_metadata, "body")
    }

    /// The files that the issue names. Older services send only `file`.
    pub fn files(&self) -> Vec<&str> {
        if let Some(files) = self
            .untrusted_metadata
            .get("files")
            .and_then(Value::as_array)
        {
            let list: Vec<&str> = files
                .iter()
                .filter_map(Value::as_str)
                .filter(|file| !file.trim().is_empty())
                .collect();
            if !list.is_empty() {
                return list;
            }
        }
        text_of(&self.untrusted_metadata, "file")
            .into_iter()
            .collect()
    }

    /// How many files the issue names in all.
    pub fn file_count(&self) -> usize {
        self.file_count.unwrap_or_else(|| self.files().len())
    }

    /// The folder or file path on this computer, when the service sends it
    /// separately from the issue text.
    pub fn path(&self) -> Option<&str> {
        text_of(&self.untrusted_metadata, "path")
    }

    /// The raw error text from a mod's file or installer, when present.
    pub fn error(&self) -> Option<&str> {
        text_of(&self.untrusted_metadata, "error")
    }

    /// Whether one of the issue's mods replaces files of another one.
    pub fn replaces(&self) -> bool {
        REPLACES.contains(&self.code.as_str()) && self.mods.len() >= 2
    }
}

/// A fix of an issue: a button's label and the text commands it runs as
/// one revision.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Fix {
    pub label: String,
    pub commands: Vec<String>,
}

/// A named group of mods (`[[manager.groups]]` in the profile).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Group {
    pub name: String,
    /// The layer names in the group.
    pub mods: Vec<String>,
}

/// A `change` message: a new revision, from any program.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Change {
    pub rev: u64,
    pub actor: String,
    pub ai: bool,
    /// The slugs of the changed profiles.
    pub profiles: Vec<String>,
    /// The slugs of the touched mods, when the service sends `touched_mods`.
    pub mods: Vec<String>,
}

/// A `state` message: what changed outside the revisions. The service
/// sends one after each change of these fields.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Live {
    pub running: bool,
    pub playing: Vec<Playing>,
    pub access: Access,
    /// The plans that wait for the player, oldest first.
    pub waiting: Vec<String>,
    /// The programs connected to the service now.
    pub clients: Vec<Connected>,
    pub folders: Folders,
}

impl Live {
    /// The connected AIs.
    pub fn ais(&self) -> impl Iterator<Item = &Connected> {
        self.clients.iter().filter(|client| client.kind == "ai")
    }
}

/// A program connected to the service: the launcher or an AI.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Connected {
    pub id: String,
    /// `launcher` or `ai`.
    pub kind: String,
    /// The actor's name, such as "Claude Code".
    pub name: String,
    pub session: Option<String>,
    /// Seconds since the Unix epoch.
    pub since: u64,
}

/// The mods folders, in a `state` message and in the reply to `folders`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Folders {
    pub library: PathBuf,
    pub default_library: PathBuf,
    pub downloads: PathBuf,
    /// Whether kjk keeps a copy of each archive that the player adds.
    pub keep_downloads: bool,
}

/// One mod in the library, in the reply to `library`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LibraryEntry {
    pub id: String,
    pub version: String,
    /// The layer kind it becomes, such as `tsl_patch`.
    pub layer_kind: String,
    pub game: Option<String>,
    pub files: u64,
    pub bytes: u64,
    /// Seconds since the Unix epoch.
    pub added: u64,
    /// The slugs of the profiles that use it.
    pub used_by: Vec<String>,
    /// The name, the archive it came from and the install options, which
    /// come from the mod.
    pub untrusted_metadata: Value,
}

impl LibraryEntry {
    /// The name that commands use, `<id>@<version>`.
    pub fn key(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }

    pub fn name(&self) -> &str {
        text_of(&self.untrusted_metadata, "name").unwrap_or(&self.id)
    }

    /// The archive or folder the mod came from.
    pub fn source(&self) -> Option<&str> {
        text_of(&self.untrusted_metadata, "source")
    }

    pub fn options(&self) -> Vec<ModOption> {
        options_of(&self.untrusted_metadata)
    }
}

/// An install option of a patcher mod.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ModOption {
    pub name: String,
    pub description: Option<String>,
}

/// The reply to `inspect`: what an archive or folder holds, before it is
/// added.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Inspection {
    /// `kjk_mod`, `packed`, `tsl_patch` or `plain_files`.
    pub kind: String,
    pub id: String,
    pub game: Option<String>,
    pub files: u64,
    pub bytes: u64,
    /// The name, the version, the archive's name and the install options.
    pub untrusted_metadata: Value,
}

impl Inspection {
    pub fn name(&self) -> &str {
        text_of(&self.untrusted_metadata, "name").unwrap_or(&self.id)
    }

    pub fn version(&self) -> Option<&str> {
        text_of(&self.untrusted_metadata, "version")
    }

    pub fn options(&self) -> Vec<ModOption> {
        options_of(&self.untrusted_metadata)
    }

    /// The kind as a player reads it.
    pub fn kind_words(&self) -> &'static str {
        match self.kind.as_str() {
            "kjk_mod" => "kjk mod",
            "packed" => "Packed kjk mod",
            "tsl_patch" => "Patcher",
            _ => "Plain files",
        }
    }
}

/// A plan that waits for the player's approval, in the reply to `pending`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub plan_id: String,
    /// `waiting`, `approved`, `rejected`, `stale` or `expired`.
    pub status: String,
    /// `ask_first`, or `saves_need_mod` when saves need a mod it removes.
    pub reason: String,
    pub created: u64,
    pub expires: u64,
    pub actor: String,
    pub session: Option<String>,
    pub profile: Option<String>,
    pub expect_rev: u64,
    pub predicted: Predicted,
    pub saves_count: Option<usize>,
    /// The summary, the commands and the newest save's name.
    pub untrusted_metadata: Value,
}

impl Plan {
    /// The plan's commands as the service wrote them.
    pub fn commands(&self) -> Vec<Value> {
        (self.untrusted_metadata.get("commands"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub fn waiting(&self) -> bool {
        self.status == "waiting"
    }
}

/// What a change would do, as its dry run answered.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Predicted {
    pub health: Option<Health>,
    pub issues_added: Vec<Issue>,
    pub issues_solved: Vec<Issue>,
}

/// The text field `key` of `metadata`, unless it is empty.
fn text_of<'a>(metadata: &'a Value, key: &str) -> Option<&'a str> {
    (metadata.get(key).and_then(Value::as_str)).filter(|text| !text.trim().is_empty())
}

fn options_of(metadata: &Value) -> Vec<ModOption> {
    (metadata.get("options").cloned())
        .and_then(|options| serde_json::from_value(options).ok())
        .unwrap_or_default()
}

/// The problems and warnings of the active profiles together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Issues {
    pub problems: usize,
    pub warnings: usize,
}

impl Issues {
    /// "1 problem · 2 warnings", or `None` when there is neither.
    pub fn words(self) -> Option<String> {
        let parts: Vec<String> = [(self.problems, "problem"), (self.warnings, "warning")]
            .into_iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, word)| count(n, word))
            .collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// "1 change" or "3 changes".
pub fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// The revisions that someone other than the player made to one of
/// `profiles` after the player last saw that profile (`seen`), oldest
/// first. A profile that the player never saw counts from revision 0.
pub fn unseen(
    history: &[HistoryLine],
    seen: &BTreeMap<String, u64>,
    profiles: &[String],
) -> Vec<HistoryLine> {
    let mut lines: Vec<HistoryLine> = history
        .iter()
        .filter(|line| line.by_others())
        .filter(|line| {
            profiles
                .iter()
                .any(|p| line.touches(p) && line.rev > seen.get(p).copied().unwrap_or(0))
        })
        .cloned()
        .collect();
    lines.sort_by_key(|line| line.rev);
    lines
}

/// "Claude Code made 3 changes while the launcher was closed." The actors
/// are named in the order of their first change.
pub fn catch_up_sentence(lines: &[HistoryLine]) -> String {
    let mut actors: Vec<&str> = Vec::new();
    for line in lines {
        if !actors.contains(&line.actor.as_str()) {
            actors.push(&line.actor);
        }
    }
    let names = match actors.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    format!(
        "{names} made {} while the launcher was closed.",
        count(lines.len(), "change")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(rev: u64, actor: &str, profiles: Option<&[&str]>) -> HistoryLine {
        HistoryLine {
            rev,
            actor: actor.into(),
            profiles: profiles.map(|p| p.iter().map(|s| s.to_string()).collect()),
            ..HistoryLine::default()
        }
    }

    #[test]
    fn unseen_changes_are_others_changes_after_the_last_seen_revision() {
        let history = vec![
            line(9, "Claude Code", Some(&["restored"])),
            line(8, "You", Some(&["restored"])),
            line(7, "Claude Code", Some(&["default-tsl"])),
            line(6, "Codex", None),
            line(4, "Claude Code", Some(&["restored"])),
        ];
        let seen = BTreeMap::from([("restored".to_string(), 5)]);
        let cases: [(&[&str], &[u64]); 3] = [
            (&["restored"], &[6, 9]),
            (&["default-tsl"], &[6, 7]),
            (&["restored", "default-tsl"], &[6, 7, 9]),
        ];
        for (profiles, expected) in cases {
            let profiles: Vec<String> = profiles.iter().map(|p| p.to_string()).collect();
            let revs: Vec<u64> = unseen(&history, &seen, &profiles)
                .iter()
                .map(|l| l.rev)
                .collect();
            assert_eq!(revs, expected, "{profiles:?}");
        }
    }

    #[test]
    fn the_catch_up_sentence_names_each_actor_once() {
        let cases: [(&[&str], &str); 4] = [
            (
                &["Claude Code"],
                "Claude Code made 1 change while the launcher was closed.",
            ),
            (
                &["Claude Code", "Claude Code", "Claude Code"],
                "Claude Code made 3 changes while the launcher was closed.",
            ),
            (
                &["Claude Code", "Codex", "Claude Code"],
                "Claude Code and Codex made 3 changes while the launcher was closed.",
            ),
            (
                &["Claude Code", "Codex", "Command line"],
                "Claude Code, Codex and Command line made 3 changes while the launcher was closed.",
            ),
        ];
        for (actors, expected) in cases {
            let lines: Vec<HistoryLine> = (actors.iter().enumerate())
                .map(|(i, actor)| line(i as u64 + 1, actor, None))
                .collect();
            assert_eq!(catch_up_sentence(&lines), expected);
        }
    }

    #[test]
    fn issues_name_problems_and_warnings() {
        let cases = [
            (0, 0, None),
            (0, 1, Some("1 warning")),
            (0, 2, Some("2 warnings")),
            (1, 2, Some("1 problem · 2 warnings")),
            (3, 0, Some("3 problems")),
        ];
        for (problems, warnings, expected) in cases {
            let issues = Issues { problems, warnings };
            assert_eq!(issues.words().as_deref(), expected);
        }
    }

    #[test]
    fn reads_the_m2_service_replies() {
        let status = r#"{"rev":12,"running":true,"games":[
            {"game":"k1","active":"restored","name":"Restored and fixed",
             "health":{"state":"ready","problems":0,"warnings":2,"paused":[],
                       "install_check":"current","line":"Ready · 2 warnings"}},
            {"game":"tsl","active":null,"name":null,"health":null}],
            "playing":[{"game":"k1","profile":"restored","name":"Restored and fixed",
                        "since":1766130000}]}"#;
        let status: serde_json::Value = serde_json::from_str(status).unwrap();
        let games: Vec<GameLine> = serde_json::from_value(status["games"].clone()).unwrap();
        assert_eq!(games[0].health.as_ref().unwrap().line, "Ready · 2 warnings");
        assert_eq!(games[1].active, None);
        let playing: Vec<Playing> = serde_json::from_value(status["playing"].clone()).unwrap();
        let expected = Playing {
            game: "k1".into(),
            name: Some("Restored and fixed".into()),
        };
        assert_eq!(playing, [expected]);
        let access: Access = serde_json::from_str(r#"{"mode":"ask","paused":true}"#).unwrap();
        assert_eq!(
            access,
            Access {
                mode: Mode::Ask,
                paused: true
            }
        );
        let history = r#"[{"rev":3,"time":1,"actor":"Claude Code","ai":true,"session":"s",
            "untrusted_metadata":{"untrusted":true,"summary":"disable k1cp"}}]"#;
        let history: Vec<HistoryLine> = serde_json::from_str(history).unwrap();
        assert_eq!(history[0].summary(), "disable k1cp");
        assert!(history[0].touches("any") && history[0].by_others());
    }

    #[test]
    fn reads_pair_warnings_issue_bodies_and_touched_mods() {
        let pair: Issue = serde_json::from_str(
            r#"{"code":"M202","severity":"warning","mods":["a","b"],"file_count":3,
                "untrusted_metadata":{"title":"b replaces 3 files of a",
                "body":"Both mods ship these files.","file":"one.dlg",
                "files":["one.dlg","two.dlg","three.dlg"],
                "path":"/mods/a","error":"bad ini"}}"#,
        )
        .unwrap();
        assert_eq!(pair.file_count(), 3);
        assert_eq!(pair.files(), ["one.dlg", "two.dlg", "three.dlg"]);
        assert_eq!(pair.body(), Some("Both mods ship these files."));
        assert_eq!(pair.path(), Some("/mods/a"));
        assert_eq!(pair.error(), Some("bad ini"));

        let legacy: Issue = serde_json::from_str(
            r#"{"code":"M202","severity":"warning","mods":["a","b"],
                "untrusted_metadata":{"title":"old","file":"only.dlg"}}"#,
        )
        .unwrap();
        assert_eq!(legacy.file_count(), 1);
        assert_eq!(legacy.files(), ["only.dlg"]);
        assert_eq!(legacy.body(), None);

        let change: Change = serde_json::from_str(
            r#"{"rev":5,"actor":"Claude Code","ai":true,"profiles":["restored"],"mods":["k1cp"]}"#,
        )
        .unwrap();
        assert_eq!(change.mods, ["k1cp"]);
    }
}
