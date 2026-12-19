//! What the mod service reports, as the launcher reads it: the games and
//! their active profiles, every profile, the AI access mode and the newest
//! revisions. Every field has a default, so a newer service that adds
//! fields, or leaves one out, still reads.

use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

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
    /// Each game with its active profile.
    pub games: Vec<GameLine>,
    pub profiles: Vec<Profile>,
    pub access: Option<Access>,
    /// The newest revisions, newest first.
    pub history: Vec<HistoryLine>,
    /// Whether every reply of the first refresh came in.
    pub loaded: bool,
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

/// A `change` message: a new revision, from any program.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Change {
    pub rev: u64,
    pub actor: String,
    pub ai: bool,
    /// The slugs of the changed profiles.
    pub profiles: Vec<String>,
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
        let status = r#"{"rev":12,"running":false,"games":[
            {"game":"k1","active":"restored","name":"Restored and fixed",
             "health":{"state":"ready","problems":0,"warnings":2,"paused":[],
                       "install_check":"current","line":"Ready · 2 warnings"}},
            {"game":"tsl","active":null,"name":null,"health":null}]}"#;
        let status: serde_json::Value = serde_json::from_str(status).unwrap();
        let games: Vec<GameLine> = serde_json::from_value(status["games"].clone()).unwrap();
        assert_eq!(games[0].health.as_ref().unwrap().line, "Ready · 2 warnings");
        assert_eq!(games[1].active, None);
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
}
