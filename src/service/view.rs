//! What the mod service reports, as the launcher reads it: the games and
//! their active profiles, every profile, the AI access mode and the newest
//! revisions. Every field has a default, so a newer service that adds
//! fields, or leaves one out, still reads.

use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use super::names::{quoted, Names};
use crate::adding::game_name;

/// The actor of the player's own changes.
pub const PERSON: &str = "You";

/// The names that AI programs send, in lower case, and the names that
/// players know them by.
const KNOWN_AIS: [(&str, &str); 14] = [
    ("claude-code", "Claude Code"),
    ("claude code", "Claude Code"),
    ("claude", "Claude"),
    ("claude-ai", "Claude"),
    ("claude-desktop", "Claude"),
    ("codex", "Codex"),
    ("codex-cli", "Codex"),
    ("codex-mcp-client", "Codex"),
    ("gemini", "Gemini CLI"),
    ("gemini-cli", "Gemini CLI"),
    ("gemini-cli-mcp-client", "Gemini CLI"),
    ("cursor", "Cursor"),
    ("cursor-vscode", "Cursor"),
    ("cursor-agent", "Cursor"),
];

/// The name to show for the program or the person that `actor` names. The
/// launcher shows a known AI program by its name, and any other actor as
/// the service names it.
pub fn actor_name(actor: &str) -> &str {
    let lower = actor.trim().to_lowercase();
    (KNOWN_AIS.iter())
        .find(|(sent, _)| *sent == lower)
        .map_or(actor, |(_, name)| name)
}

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
    ///
    /// The list is behind an [`Arc`], so that the window can keep the list
    /// it drew last without a copy of its mods, and can tell by the pointer
    /// whether the list is still the same.
    pub listing: Option<Arc<Listing>>,
    /// The game and the slug of a profile that the Mods tab shows in place of
    /// the active one.
    pub opened: Option<(String, String)>,
    /// Whether kjk refused the list that the Mods tab asked for last.
    pub list_refused: bool,
    /// The revision that the mod list shows. The launcher sends it with
    /// every edit, so that the service refuses an edit made on an old list.
    pub shown: u64,
    /// Whether every reply of the first refresh came in.
    pub loaded: bool,
    /// The service's last `state` message, from a service with the feature
    /// `state`.
    pub live: Option<Live>,
    pub library: Arc<Library>,
    /// The names of the mods in the list and in the library.
    pub names: Names,
    /// The titles of the Steam Workshop items in every list that arrived.
    pub items: ItemTitles,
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

    /// The name of the profile `slug`.
    pub fn profile_name(&self, slug: &str) -> Option<&str> {
        (self.profiles.iter())
            .find(|p| p.slug == slug)
            .map(|p| p.name.as_str())
    }

    /// The name of the profile `slug` in quotes, for a sentence. Its game
    /// follows when another profile has the same name, because both games
    /// start with a profile that is called Default.
    pub fn profile_in_words(&self, slug: &str) -> String {
        let Some(name) = self.profile_name(slug) else {
            return quoted(slug);
        };
        let mut same = self.profiles.iter().filter(|p| p.name == name);
        let alone = same.nth(1).is_none();
        let game = (self.profiles.iter()).find(|p| p.slug == slug && !alone);
        match game {
            Some(profile) => format!("{} ({})", quoted(name), game_name(&profile.game)),
            None => quoted(name),
        }
    }

    /// The Steam Workshop item `id` in a sentence: its title in quotes, or
    /// its number when kjk does not know the title.
    pub fn item_in_words(&self, id: &str) -> String {
        match self.items.title_of(id) {
            Some(title) => quoted(title),
            None if id.chars().all(|c| c.is_ascii_digit()) => id.to_string(),
            None => quoted(id),
        }
    }

    /// Whether the profile `slug` is locked for a playthrough.
    pub fn locked(&self, slug: &str) -> bool {
        match &self.listing {
            Some(listing) if listing.profile == slug => listing.locked,
            _ => (self.profiles.iter()).any(|p| p.slug == slug && p.locked),
        }
    }

    /// The locked profiles in `slugs`, except those that the player chose
    /// to change anyway (`unlocked`). The launcher asks before a change to
    /// any of them.
    pub fn locked_of(&self, slugs: &[String], unlocked: &BTreeSet<String>) -> Vec<String> {
        (slugs.iter())
            .filter(|slug| self.locked(slug) && !unlocked.contains(*slug))
            .cloned()
            .collect()
    }

    /// The slug of the active profile of `game`.
    pub fn active(&self, game: &str) -> Option<&str> {
        self.game(game)?.active.as_deref()
    }

    /// The line of `game` with the profile that Mods shows: the one that the
    /// player opened, or else the active one.
    pub fn shown_line(&self, game: &str) -> Option<GameLine> {
        let line = self.game(game);
        let Some((_, slug)) = self.opened.as_ref().filter(|(of, _)| of == game) else {
            return line.cloned();
        };
        Some(GameLine {
            game: game.to_string(),
            active: Some(slug.clone()),
            name: self.profile_name(slug).map(str::to_string),
            // The list says it.
            health: None,
        })
    }

    /// The slug of the profile of `game` that Mods shows.
    pub fn shown_in(&self, game: &str) -> Option<String> {
        self.shown_line(game)?.active
    }

    /// Whether the history has the newest revision. While it does not, an
    /// undo would take back a change that the player does not see yet.
    pub fn history_current(&self) -> bool {
        (self.history.first()).is_some_and(|line| line.rev >= self.rev.max(self.shown))
    }

    /// What the health lines of the active profiles count, added up.
    pub fn counts(&self) -> Counts {
        let mut all = Counts::default();
        for health in self.games.iter().filter_map(|line| line.health.as_ref()) {
            let counts = health.counts();
            all.problems += counts.problems;
            all.warnings += counts.warnings;
            all.paused += counts.paused;
        }
        all
    }

    /// Puts the mods' names in place of their ids in the issues of
    /// `listing`.
    pub(super) fn name_issues(&self, issues: &mut [Issue]) {
        for issue in issues {
            issue.name_mods(&self.names);
        }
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
    /// The active profile's name. `None` with an active profile means that
    /// kjk cannot read the profile's file.
    pub name: Option<String>,
    pub health: Option<Health>,
}

impl GameLine {
    /// Whether kjk cannot read the file of the active profile.
    pub fn damaged(&self) -> bool {
        self.active.is_some() && self.name.is_none()
    }

    /// The words on a button that opens the game's profiles.
    pub fn profile_words(&self) -> &str {
        match &self.name {
            Some(name) => name,
            None if self.damaged() => "Damaged profile",
            None => "No profile",
        }
    }
}

/// A profile's health, as one line and as counts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Health {
    /// `ready`, or `cant_start` when the game itself cannot load.
    pub state: String,
    pub problems: usize,
    pub warnings: usize,
    /// The mods that problems pause.
    pub paused: Vec<String>,
    /// How current the last full check is: `current`, `old`, `missing` or
    /// `not_needed`. The full check reads the game's own files, and only it
    /// finds conflicts between mods and the game.
    pub install_check: String,
    /// The revision at which that check ran.
    pub install_check_rev: Option<u64>,
}

/// What a part of a health line means. The meaning decides its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    Ready,
    CantStart,
    Problems,
    Warnings,
    Paused,
}

/// A part of a health line, such as "2 warnings".
pub type Part = (Meaning, String);

/// What a health line counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// The problems of a profile in which kjk pauses no mod. When kjk
    /// pauses mods, the line counts those mods instead.
    pub problems: usize,
    pub warnings: usize,
    /// The mods that kjk pauses.
    pub paused: usize,
}

impl Counts {
    /// "2 warnings" and "1 mod paused", without the counts that are 0.
    pub fn parts(self) -> Vec<Part> {
        let words = [
            (
                Meaning::Problems,
                self.problems,
                count(self.problems, "problem"),
            ),
            (
                Meaning::Warnings,
                self.warnings,
                count(self.warnings, "warning"),
            ),
            (
                Meaning::Paused,
                self.paused,
                format!("{} paused", count(self.paused, "mod")),
            ),
        ];
        (words.into_iter())
            .filter(|(_, n, _)| *n > 0)
            .map(|(meaning, _, words)| (meaning, words))
            .collect()
    }
}

/// The words of a health line, such as "Ready · 2 warnings".
pub fn joined(parts: &[Part]) -> String {
    let words: Vec<&str> = parts.iter().map(|(_, words)| words.as_str()).collect();
    words.join(" · ")
}

impl Health {
    pub fn cant_start(&self) -> bool {
        self.state == "cant_start"
    }

    pub fn counts(&self) -> Counts {
        Counts {
            problems: if self.paused.is_empty() {
                self.problems
            } else {
                0
            },
            warnings: self.warnings,
            paused: self.paused.len(),
        }
    }

    /// The parts of the health line. The launcher makes them from the
    /// counts, because the line of an older kjk also names the revision of
    /// the last full check, which says nothing to a player.
    pub fn parts(&self) -> Vec<Part> {
        let state = if self.cant_start() {
            (Meaning::CantStart, "Can't start".to_string())
        } else {
            (Meaning::Ready, "Ready".to_string())
        };
        let mut parts = vec![state];
        parts.extend(self.counts().parts());
        parts
    }

    /// The health line, such as "Ready · 2 warnings".
    pub fn words(&self) -> String {
        joined(&self.parts())
    }

    /// Whether the last full check is missing, or ran before the profile's
    /// last change.
    pub fn check_needed(&self) -> bool {
        matches!(self.install_check.as_str(), "missing" | "old")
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

impl Access {
    /// Why an AI may only read now, or `None` when it may do more.
    pub fn only_reads(self) -> Option<&'static str> {
        match (self.mode, self.paused) {
            (Mode::Off, _) => Some("AI access is off"),
            (_, true) => Some("AI is paused"),
            _ => None,
        }
    }

    /// The sentence under the buttons.
    pub fn sentence(self) -> &'static str {
        match self.mode {
            Mode::Off => "Your AI only reads and checks mods.",
            _ if self.paused => "AI is paused. Your AI only reads and checks mods.",
            Mode::Allow => "Your AI changes mods and tells you.",
            Mode::Ask => "Your AI asks before changing mods.",
        }
    }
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
        summary_of(&self.untrusted_metadata)
    }

    /// Puts the mods' names in place of their ids in the summary. For a
    /// service that does not name the mods of a change, the ids in the
    /// summary are the change's mods.
    pub(super) fn name_mods(&mut self, names: &Names) {
        let about = self.mods.clone();
        let mods = self.mods.get_or_insert_with(|| {
            let found = names.ids_in(summary_of(&self.untrusted_metadata), None);
            found.iter().map(|(_, id)| id.to_string()).collect()
        });
        let metadata = &mut self.untrusted_metadata;
        name_mods(metadata, "summary", names, about.as_deref(), mods);
    }

    /// Puts the titles of the Steam Workshop items in place of their
    /// numbers, in a summary such as `Turned off the Steam Workshop item
    /// 1834631667.`
    pub(super) fn name_items(&mut self, items: &ItemTitles) {
        let Some(Value::String(text)) = self.untrusted_metadata.get_mut("summary") else {
            return;
        };
        if !text.contains("Steam Workshop item ") {
            return;
        }
        let named = text.split(' ').map(|word| {
            let id = word.trim_end_matches('.');
            match items.title_of(id) {
                Some(title) => word.replacen(id, &quoted(title), 1),
                None => word.to_string(),
            }
        });
        *text = named.collect::<Vec<_>>().join(" ");
    }

    /// Whether someone other than the player made the change. kjk cannot
    /// tell a person at the command line from an AI, so every actor but
    /// "You" counts.
    pub fn by_others(&self) -> bool {
        self.actor != PERSON
    }

    /// Whether the revision changed `profile` and no other profile. It also
    /// says so of a revision that does not list its profiles.
    pub fn only_in(&self, profile: &str) -> bool {
        self.only_among(&[profile])
    }

    /// Whether the revision changed only profiles that `profiles` lists. It
    /// also says so of a revision that does not list its profiles.
    pub fn only_among(&self, profiles: &[impl AsRef<str>]) -> bool {
        let listed = |slug: &String| profiles.iter().any(|profile| profile.as_ref() == slug);
        (self.profiles.as_ref())
            .is_none_or(|changed| !changed.is_empty() && changed.iter().all(listed))
    }

    /// Whether the revision changed `profile`. A revision that does
    /// not list its profiles counts for all of them.
    pub fn touches(&self, profile: &str) -> bool {
        self.profiles
            .as_ref()
            .is_none_or(|changed| changed.iter().any(|p| p == profile))
    }
}

/// The reply to `list`: the mods of one profile in load order, with its
/// health and its issues.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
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
    /// The parts of the game that the profile uses. Only a service with the
    /// feature `game_setup` sends them.
    pub setup: Option<Setup>,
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

    /// The group of each mod that is in one.
    pub fn group_names(&self) -> HashMap<&str, &str> {
        let groups = self.groups.as_deref().unwrap_or_default();
        (groups.iter())
            .flat_map(|group| (group.mods.iter()).map(|m| (m.as_str(), group.name.as_str())))
            .collect()
    }
}

/// The parts of the game that a profile uses (`setup` in the reply to
/// `list`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Setup {
    pub game: GameSetup,
    pub jedi_academy: AcademySetup,
    #[serde(rename = "override")]
    pub override_folder: OverrideSetup,
    pub workshop: WorkshopSetup,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GameSetup {
    /// The profile's own combat mode: `ja`, `advanced` or the ID of a mod.
    /// Without one, the game's settings choose the mode.
    pub combat_mode: Option<String>,
}

/// Jedi Academy in a profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AcademySetup {
    /// Whether the profile has Jedi Academy on. It can be on while kjk does
    /// not find Jedi Academy.
    pub on: bool,
    pub state: AcademyState,
    /// The mods that wait while Jedi Academy is off or missing. The service
    /// lists them while it is on, too.
    pub mods: Vec<String>,
}

/// Whether a session of the profile uses Jedi Academy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AcademyState {
    #[default]
    On,
    Off,
    /// kjk does not find Jedi Academy on this computer.
    #[serde(other)]
    Missing,
}

/// The game's Override folder in a profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct OverrideSetup {
    pub on: bool,
    pub files: usize,
}

/// The Steam Workshop in a profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WorkshopSetup {
    /// Whether the game reads Steam Workshop items. KOTOR does not.
    pub supported: bool,
    pub on: bool,
    /// The installed items in load order. The last one wins.
    pub items: Vec<WorkshopItem>,
}

/// The titles of the Steam Workshop items that the launcher knows, by the
/// item's number. Only the list of KOTOR II has items, but the history, an
/// undo and an AI's plan also name them while Mods shows KOTOR.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemTitles(HashMap<String, String>);

impl ItemTitles {
    /// Remembers the titles of the items in `listing`.
    pub(super) fn learn(&mut self, listing: &Listing) {
        let items = (listing.setup.iter()).flat_map(|setup| &setup.workshop.items);
        let known = items.filter_map(|item| Some((item.id.clone(), item.title.clone()?)));
        self.0.extend(known);
    }

    #[cfg(test)]
    pub fn of<'a>(titles: impl IntoIterator<Item = (&'a str, &'a str)>) -> ItemTitles {
        let titles = titles.into_iter();
        ItemTitles(
            titles
                .map(|(id, title)| (id.into(), title.into()))
                .collect(),
        )
    }

    /// The title of the item `id`, when kjk knows it.
    fn title_of(&self, id: &str) -> Option<&str> {
        self.0.get(id).map(String::as_str)
    }
}

/// One installed Steam Workshop item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WorkshopItem {
    pub id: String,
    /// The item's title, when kjk knows it.
    pub title: Option<String>,
    pub on: bool,
    /// Whether the game loads the item.
    pub loads: bool,
}

impl WorkshopItem {
    /// The words of the item's row.
    pub fn title(&self) -> String {
        match &self.title {
            Some(title) => title.clone(),
            None => format!("Workshop item {}", self.id),
        }
    }

    /// The item's page on Steam.
    pub fn page(&self) -> String {
        format!(
            "https://steamcommunity.com/sharedfiles/filedetails/?id={}",
            self.id
        )
    }
}

/// One layer of a profile in the reply to `list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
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
    /// Where the title comes from: `mod_toml` or `file_name`. An older kjk
    /// does not say it.
    pub title_from: Option<String>,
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

    /// Whether the folder of the mod is in kjk's own folder for My mods
    /// (`<kjk>/studio/projects/`). The player can choose another folder, which
    /// only the service knows.
    pub fn in_my_mods(&self) -> bool {
        self.untrusted_metadata
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|path| path.replace('\\', "/").contains("studio/projects/"))
    }
}

/// One issue of a profile in the reply to `list`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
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

    /// The fixes with a button, and what a press of it does. A fix whose
    /// choice this launcher cannot ask the player about has no button.
    pub fn presses(&self) -> Vec<(&Fix, Press)> {
        let press = |fix: &Fix| {
            if !fix.choose {
                return Some(Press::Run(fix.commands.clone()));
            }
            match (fix.commands.as_slice(), self.mods.as_slice()) {
                ([command], [one, other]) if command.starts_with("patch ") => {
                    Some(Press::Patch([one.clone(), other.clone()]))
                }
                _ => None,
            }
        };
        (self.fixes.iter())
            .filter_map(|fix| Some((fix, press(fix)?)))
            .collect()
    }

    /// Whether one of the issue's mods replaces files of another one.
    pub fn replaces(&self) -> bool {
        REPLACES.contains(&self.code.as_str()) && self.mods.len() >= 2
    }

    /// Puts the mods' names in place of their ids in the issue's title, its
    /// body and the labels of its fixes. The commands keep the ids.
    pub fn name_mods(&mut self, names: &Names) {
        for key in ["title", "body"] {
            let metadata = &mut self.untrusted_metadata;
            name_mods(metadata, key, names, Some(&self.mods), &self.mods);
        }
        for fix in &mut self.fixes {
            fix.label = names.in_text(&fix.label, Some(&self.mods));
        }
    }
}

/// The summary of a change in its `metadata`.
fn summary_of(metadata: &Value) -> &str {
    (metadata.get("summary").and_then(Value::as_str)).unwrap_or("")
}

/// Puts the mods' names in place of their ids in the text field `key` of
/// `metadata`, and the names of `mods` in quotes. `about` lists the mods
/// that the text is about, when the service says so.
fn name_mods(
    metadata: &mut Value,
    key: &str,
    names: &Names,
    about: Option<&[String]>,
    mods: &[String],
) {
    if let Some(Value::String(text)) = metadata.get_mut(key) {
        *text = names.quote_titles(&names.in_text(text, about), mods);
    }
}

/// A fix of an issue: a button's label and the text commands it runs as
/// one revision.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Fix {
    pub label: String,
    pub commands: Vec<String>,
    /// Whether the player makes a choice first. The commands do not have the
    /// choice yet, so the launcher never runs them as they are.
    pub choose: bool,
}

/// What a press of the button of a fix does.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// Runs these text commands as one revision.
    Run(Vec<String>),
    /// Asks which value each field gets that these two mods set to different
    /// values.
    Patch([String; 2]),
}

/// A named group of mods (`[[manager.groups]]` in the profile).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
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
    /// Whether the library folder is there. kjk makes the folder when the
    /// player adds the first mod. An older kjk does not say it.
    pub library_exists: Option<bool>,
    pub default_library: PathBuf,
    pub downloads: PathBuf,
    /// Whether kjk keeps a copy of each archive that the player adds.
    pub keep_downloads: bool,
}

/// How many digits of a mod's digest kjk uses as the version of a mod
/// whose author wrote none.
const MADE_VERSION: usize = 8;

/// `text` as a version, such as "1.10.0". The author of a mod writes it, so
/// a text with spaces or with more than 24 characters does not count.
fn plain_version(text: &str) -> Option<&str> {
    let text = text.trim();
    let plain = !text.is_empty() && text.chars().count() <= 24;
    (plain && !text.contains(char::is_whitespace)).then_some(text)
}

/// Every mod in the library.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    entries: Vec<LibraryEntry>,
    /// The place of each mod in `entries`, by its key. The inspector looks
    /// for its mod on every frame, and a library can have thousands of mods.
    places: HashMap<String, usize>,
}

impl Library {
    pub fn new(entries: Vec<LibraryEntry>) -> Library {
        let places = (entries.iter().enumerate())
            .map(|(at, entry)| (entry.key(), at))
            .collect();
        Library { entries, places }
    }

    /// The mod with the key `key` (`<id>@<version>`).
    pub fn entry(&self, key: &str) -> Option<&LibraryEntry> {
        self.entries.get(*self.places.get(key)?)
    }
}

impl std::ops::Deref for Library {
    type Target = [LibraryEntry];

    fn deref(&self) -> &[LibraryEntry] {
        &self.entries
    }
}

/// One mod in the library, in the reply to `library`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct LibraryEntry {
    pub id: String,
    pub version: String,
    /// The digest of the mod's files, as hex.
    pub digest: String,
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

    /// The version that the mod's author wrote. For a mod without one, kjk
    /// makes a version from the first digits of the digest of the mod's
    /// files. That means nothing to a player, so it is no version here.
    pub fn version(&self) -> Option<&str> {
        let made = !self.digest.is_empty() && {
            let start = self.version.split('-').next().unwrap_or_default();
            start.len() >= MADE_VERSION && self.digest.starts_with(start)
        };
        plain_version(&self.version).filter(|_| !made)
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
        text_of(&self.untrusted_metadata, "version").and_then(plain_version)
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
    /// The mods that kjk pauses because of the plan, and the paused mods
    /// that load again after it.
    pub pauses: Vec<String>,
    pub resumes: Vec<String>,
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

/// `n` with a comma before each group of three digits, such as "1,204".
pub fn number(n: usize) -> String {
    let digits = n.to_string();
    let groups: Vec<&str> = (digits.as_bytes().rchunks(3).rev())
        .map(|group| std::str::from_utf8(group).unwrap_or_default())
        .collect();
    groups.join(",")
}

/// "1 change", "3 changes" or "1,204 changes".
pub fn count(n: usize, word: &str) -> String {
    format!("{} {word}{}", number(n), if n == 1 { "" } else { "s" })
}

/// `words` as a list in a sentence: "a", "a and b" or "a, b and c".
pub fn and_list<T: AsRef<str>>(words: &[T]) -> String {
    let words: Vec<&str> = words.iter().map(AsRef::as_ref).collect();
    match words.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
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
        let actor = actor_name(&line.actor);
        if !actors.contains(&actor) {
            actors.push(actor);
        }
    }
    format!(
        "{} made {} while the launcher was closed.",
        and_list(&actors),
        count(lines.len(), "change")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(rev: u64, actor: &str, profiles: Option<&[&str]>) -> HistoryLine {
        HistoryLine {
            rev,
            actor: actor.into(),
            profiles: profiles.map(|p| p.iter().map(|s| s.to_string()).collect()),
            ..HistoryLine::default()
        }
    }

    #[test]
    fn a_fix_that_needs_a_choice_never_runs_its_commands() {
        let two = &["one", "two"][..];
        let patch = Press::Patch(["one".into(), "two".into()]);
        let run = |line: &str| Some(Press::Run(vec![line.into()]));
        let line = "patch one two";
        for (mods, commands, choose, press) in [
            (two, &[line][..], true, Some(patch)),
            (two, &[line], false, run(line)),
            (
                two,
                &["move one after two"],
                false,
                run("move one after two"),
            ),
            // The launcher has no page for these choices.
            (two, &["prefer one a.tga"], true, None),
            (two, &[line, "disable one"], true, None),
            (two, &[], true, None),
            (&["one"], &[line], true, None),
            (&["one", "two", "three"], &[line], true, None),
        ] {
            let fix = json!({ "label": "Fix", "commands": commands, "choose": choose });
            let issue = json!({ "code": "M201", "mods": mods, "fixes": [fix] });
            let issue: Issue = serde_json::from_value(issue).unwrap();
            let found: Vec<Press> = (issue.presses().into_iter()).map(|(_, p)| p).collect();
            assert_eq!(found, Vec::from_iter(press), "{mods:?} {commands:?}");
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
    fn a_health_line_says_the_state_first_and_leaves_out_the_last_check() {
        use Meaning::*;
        type Case<'a> = (&'a str, usize, usize, &'a [&'a str], &'a str, &'a [Meaning]);
        let cases: [Case; 5] = [
            ("ready", 0, 0, &[], "Ready", &[Ready]),
            ("ready", 0, 1, &[], "Ready · 1 warning", &[Ready, Warnings]),
            (
                "ready",
                2,
                3,
                &["hk-voice"],
                "Ready · 3 warnings · 1 mod paused",
                &[Ready, Warnings, Paused],
            ),
            // kjk pauses no mod for a loop of order rules.
            ("ready", 1, 0, &[], "Ready · 1 problem", &[Ready, Problems]),
            ("cant_start", 0, 0, &[], "Can't start", &[CantStart]),
        ];
        for (state, problems, warnings, paused, words, meanings) in cases {
            let line = format!("{words} · last full check at revision 38");
            let health: Health = serde_json::from_value(serde_json::json!({
                "state": state, "problems": problems, "warnings": warnings,
                "paused": paused, "install_check": "old", "line": line,
            }))
            .unwrap();
            assert_eq!(health.words(), words);
            let found: Vec<Meaning> = health.parts().into_iter().map(|(m, _)| m).collect();
            assert_eq!(found, meanings, "{words}");
        }
    }

    #[test]
    fn plays_counts_add_up_what_the_health_lines_say() {
        let game = |warnings, paused: &[&str]| GameLine {
            health: Some(Health {
                problems: paused.len(),
                warnings,
                paused: paused.iter().map(|p| p.to_string()).collect(),
                ..Health::default()
            }),
            ..GameLine::default()
        };
        let cases = [
            (vec![], ""),
            (vec![game(0, &[])], ""),
            (vec![game(3, &["hk-voice"])], "3 warnings · 1 mod paused"),
            (
                vec![game(1, &["a"]), game(0, &["b"])],
                "1 warning · 2 mods paused",
            ),
        ];
        for (games, expected) in cases {
            let view = View {
                games,
                ..View::default()
            };
            assert_eq!(joined(&view.counts().parts()), expected);
        }
    }

    #[test]
    fn a_profile_with_the_name_of_another_one_is_named_with_its_game() {
        let profile = |slug: &str, game: &str, name: &str| Profile {
            slug: slug.into(),
            game: game.into(),
            name: name.into(),
            ..Profile::default()
        };
        let view = View {
            profiles: vec![
                profile("default-k1", "k1", "Default"),
                profile("default-tsl", "tsl", "Default"),
                profile("dark", "k1", "Dark side"),
            ],
            ..View::default()
        };
        for (slug, words) in [
            ("default-k1", "\"Default\" (KOTOR)"),
            ("default-tsl", "\"Default\" (KOTOR II)"),
            ("dark", "\"Dark side\""),
            ("gone", "\"gone\""),
        ] {
            assert_eq!(view.profile_in_words(slug), words);
        }
    }

    #[test]
    fn a_change_to_a_locked_profile_asks_once_for_each_profile() {
        let profile = |slug: &str, locked| Profile {
            slug: slug.into(),
            locked,
            ..Profile::default()
        };
        let view = View {
            profiles: vec![
                profile("restored", false),
                profile("dark", true),
                profile("default-tsl", true),
            ],
            // The list is newer than the profiles, so its lock counts.
            listing: Some(Arc::new(Listing {
                profile: "restored".into(),
                locked: true,
                ..Listing::default()
            })),
            ..View::default()
        };
        let cases: [(&[&str], &[&str], &[&str]); 4] = [
            (&["restored"], &[], &["restored"]),
            (&["restored"], &["restored"], &[]),
            // The player's word for one profile does not count for another.
            (&["dark", "default-tsl"], &["dark"], &["default-tsl"]),
            (&["gone"], &[], &[]),
        ];
        let owned = |slugs: &[&str]| slugs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for (slugs, unlocked, asked) in cases {
            let unlocked = owned(unlocked).into_iter().collect();
            assert_eq!(view.locked_of(&owned(slugs), &unlocked), asked, "{slugs:?}");
        }
    }

    #[test]
    fn known_ai_programs_have_the_names_that_players_know() {
        let cases = [
            ("claude-code", "Claude Code"),
            ("Claude Code", "Claude Code"),
            ("claude-ai", "Claude"),
            ("codex-mcp-client", "Codex"),
            ("gemini-cli-mcp-client", "Gemini CLI"),
            ("cursor-vscode", "Cursor"),
            ("You", "You"),
            ("Command line", "Command line"),
            ("my-own-bot", "my-own-bot"),
        ];
        for (sent, shown) in cases {
            assert_eq!(actor_name(sent), shown);
        }
    }

    #[test]
    fn a_version_that_kjk_made_from_the_files_is_no_version() {
        let cases = [
            ("1.10.0", "a2893e8d77", Some("1.10.0")),
            ("a2893e8d", "a2893e8d77", None),
            ("a2893e8d-a2893e8d77", "a2893e8d77", None),
            // A version is no place for a sentence.
            ("1. kjk says: press Approve", "a2893e8d77", None),
            // An older kjk sends no digest, and then the version shows.
            ("2", "", Some("2")),
            ("", "a2893e8d77", None),
        ];
        for (version, digest, expected) in cases {
            let entry = LibraryEntry {
                version: version.into(),
                digest: digest.into(),
                ..LibraryEntry::default()
            };
            assert_eq!(entry.version(), expected, "{version} of {digest}");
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
        let health = games[0].health.as_ref().unwrap();
        assert_eq!(health.words(), "Ready · 2 warnings");
        assert!(!health.check_needed());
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
    fn a_summary_of_an_older_service_still_names_its_mods() {
        // The mods that the service lists, the summary, and what it reads.
        let cases: [(Option<Vec<String>>, &str, &str); 3] = [
            (
                None,
                "Moved robes before Robes.",
                "Moved \"Robes\" before \"Robes\".",
            ),
            (
                Some(vec!["robes".into()]),
                "Added Robes.",
                "Added \"Robes\".",
            ),
            (Some(Vec::new()), "Locked the robes.", "Locked the robes."),
        ];
        for (mods, summary, expected) in cases {
            let mut line = HistoryLine {
                mods,
                untrusted_metadata: serde_json::json!({ "summary": summary }),
                ..HistoryLine::default()
            };
            line.name_mods(&Names::of([("robes", "Robes")]));
            assert_eq!(line.summary(), expected);
        }
    }

    #[test]
    fn a_summary_names_steam_workshop_items_by_their_titles() {
        let items = ItemTitles::of([("11", "TSLRCM")]);
        let cases = [
            (
                "Turned off the Steam Workshop item 11.",
                "Turned off the Steam Workshop item \"TSLRCM\".",
            ),
            (
                "Moved the Steam Workshop item 22 after 11.",
                "Moved the Steam Workshop item 22 after \"TSLRCM\".",
            ),
            // The number is a revision here.
            (
                "Restored the profiles to revision 11.",
                "Restored the profiles to revision 11.",
            ),
        ];
        for (summary, expected) in cases {
            let mut line = HistoryLine {
                untrusted_metadata: serde_json::json!({ "summary": summary }),
                ..HistoryLine::default()
            };
            line.name_items(&items);
            assert_eq!(line.summary(), expected);
        }
    }

    #[test]
    fn a_large_library_finds_each_mod_by_its_key_at_once() {
        let entries = (0..10_000).map(|n| LibraryEntry {
            id: format!("mod-{n}"),
            version: "1.0".into(),
            files: n,
            ..LibraryEntry::default()
        });
        let library = Library::new(entries.collect());
        let keys: Vec<String> = library.iter().map(LibraryEntry::key).collect();
        let start = std::time::Instant::now();
        for (n, key) in keys.iter().enumerate() {
            assert_eq!(library.entry(key).unwrap().files, n as u64);
        }
        // A walk through the library for each mod takes many seconds.
        let took = start.elapsed();
        assert!(took < std::time::Duration::from_secs(1), "{took:?}");
        assert!(library.entry("mod-1@2.0").is_none());
    }

    #[test]
    fn a_change_says_which_profiles_it_is_in() {
        // The profiles of a change, whether it is in the profile restored,
        // and whether it is in no other profile. An older service does not
        // list them, and then the change counts for the profile on screen.
        let cases: [(Option<&[&str]>, bool, bool); 5] = [
            (Some(&["restored"]), true, true),
            (Some(&["restored", "default-tsl"]), true, false),
            (Some(&["default-tsl"]), false, false),
            (Some(&[]), false, false),
            (None, true, true),
        ];
        for (profiles, touches, only) in cases {
            let line = HistoryLine {
                profiles: profiles.map(|all| all.iter().map(|p| p.to_string()).collect()),
                ..HistoryLine::default()
            };
            assert_eq!(line.touches("restored"), touches, "{profiles:?}");
            assert_eq!(line.only_in("restored"), only, "{profiles:?}");
        }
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
