//! What the selected kjk version finds: its game folders, as
//! `kjk installs --json` reports them (a command of kjk 0.19.2 and later).
//! The report also says whether ffmpeg is installed. The launcher ignores
//! that, because kjk plays the games' movies without ffmpeg.

use crate::run;
use crate::widgets::Status;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum GameStatus {
    Found { path: PathBuf, source: Source },
    Refused { path: PathBuf, why: String },
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Steam,
    Gog,
    Settings,
    Env,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    K1,
    Tsl,
    Ja,
}

impl Game {
    pub const ALL: [Game; 3] = [Game::K1, Game::Tsl, Game::Ja];

    /// The key kjk uses: `k1`, `tsl` or `ja`.
    pub fn key(self) -> &'static str {
        match self {
            Game::K1 => "k1",
            Game::Tsl => "tsl",
            Game::Ja => "ja",
        }
    }

    pub fn from_key(key: &str) -> Option<Game> {
        Game::ALL.into_iter().find(|game| game.key() == key)
    }

    /// The name a player reads.
    pub fn name(self) -> &'static str {
        match self {
            Game::K1 => "KOTOR",
            Game::Tsl => "KOTOR II",
            Game::Ja => "Jedi Academy",
        }
    }

    /// Why kjk uses the game, adjusted when the selected kjk version marks it
    /// optional (`"optional": true` in `kjk installs --json`).
    pub fn needed_for(self, optional: bool) -> &'static str {
        match (self, optional) {
            (Game::K1, _) => "kjk needs KOTOR for the campaign.",
            (Game::Tsl, _) => "kjk needs KOTOR II for the look of its screens.",
            (Game::Ja, true) => {
                "kjk uses Jedi Academy for real-time combat. Without it, kjk plays in Classic KOTOR mode."
            }
            (Game::Ja, false) => "kjk needs Jedi Academy for movement, lightsabers and the Force.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub games: Vec<(Game, GameStatus)>,
    /// Games marked `"optional": true` by the selected kjk version.
    pub optional: Vec<Game>,
}

impl Report {
    pub fn status(&self, game: Game) -> Option<&GameStatus> {
        self.games.iter().find(|(g, _)| *g == game).map(|(_, s)| s)
    }

    /// Whether the selected kjk version treats `game` as optional.
    pub fn is_optional(&self, game: Game) -> bool {
        self.optional.contains(&game)
    }

    /// Whether `game` is optional for the selected kjk version and kjk did
    /// not find it. A refused folder does not count, because its row in
    /// the "Setup" section already says why kjk refused it.
    pub fn optional_and_missing(&self, game: Game) -> bool {
        self.is_optional(game) && matches!(self.status(game), None | Some(GameStatus::Missing))
    }
}

/// The report in kjk's answer, or `None` when the answer is anything else.
pub fn parse(stdout: &str) -> Option<Report> {
    let value: serde_json::Value = serde_json::from_str(stdout.trim())
        .ok()
        .or_else(|| serde_json::from_str(stdout.trim().lines().last()?).ok())?;
    let mut games = Vec::new();
    let mut optional = Vec::new();
    for entry in value.get("games")?.as_array()? {
        let game = Game::from_key(entry.get("game")?.as_str()?)?;
        let status = GameStatus::deserialize(entry).ok()?;
        if entry.get("optional").and_then(|v| v.as_bool()) == Some(true) {
            optional.push(game);
        }
        games.push((game, status));
    }
    Some(Report { games, optional })
}

/// Runs `<kjk> installs --json`. None when the program is older than the
/// command, prints anything else, fails, or takes longer than 10 seconds.
pub fn ask(kjk: &Path) -> Option<Report> {
    parse(&run::kjk_output(kjk, &["installs", "--json"])?)
}

/// Runs `<kjk> installs --json --check <game> <path>`. The path is a value of
/// `--check`, so it cannot come after `--`. A whole path starts with no dash,
/// so kjk never takes it for an option.
pub fn check(kjk: &Path, game: Game, folder: &Path) -> Option<GameStatus> {
    let folder = std::path::absolute(folder).ok()?;
    let folder = folder.to_str()?;
    let answer = run::kjk_output(kjk, &["installs", "--json", "--check", game.key(), folder])?;
    parse(&answer)?.status(game).cloned()
}

/// The status dot and word for a game's row, showing a muted "Optional" state
/// when an optional game is not installed.
pub fn status_word(status: &GameStatus, optional: bool) -> (Status, &'static str) {
    match status {
        GameStatus::Found {
            source: Source::Steam,
            ..
        } => (Status::Ok, "Found on Steam"),
        GameStatus::Found {
            source: Source::Gog,
            ..
        } => (Status::Ok, "Found on GOG"),
        GameStatus::Found { .. } => (Status::Ok, "Found"),
        GameStatus::Missing if optional => (Status::Muted, "Optional"),
        GameStatus::Missing => (Status::Warn, "Not found"),
        GameStatus::Refused { .. } => (Status::Error, "Not usable"),
    }
}

/// The first required game that stops Play: one that is missing or refused.
/// Games marked `"optional": true` by kjk never block Play. `None` when every
/// required game is found, and when there is no report, because the launcher
/// then does not know.
pub fn blocked_by(report: Option<&Report>) -> Option<Game> {
    let report = report?;
    Game::ALL.into_iter().find(|game| {
        !report.is_optional(*game)
            && !matches!(report.status(*game), Some(GameStatus::Found { .. }))
    })
}

/// Whether the "Setup" section can be one line. Every required game must be
/// found, so Play is not blocked. No game's folder may be refused, an
/// optional game's included, so that the player still sees why kjk refused
/// a folder they chose.
pub fn all_ready(report: &Report) -> bool {
    let refused = report
        .games
        .iter()
        .any(|(_, status)| matches!(status, GameStatus::Refused { .. }));
    blocked_by(Some(report)).is_none() && !refused
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"games": [
  {"game": "k1",  "status": "found",   "path": "C:\\Games\\swkotor", "source": "steam"},
  {"game": "tsl", "status": "refused", "path": "D:\\wrong", "source": "settings", "why": "no swkotor2.exe"},
  {"game": "ja",  "status": "missing"}
 ],
 "ffmpeg": {"status": "missing"}}"#;

    fn found(game: Game) -> (Game, GameStatus) {
        let status = GameStatus::Found {
            path: PathBuf::from("/x"),
            source: Source::Steam,
        };
        (game, status)
    }

    fn report(games: Vec<(Game, GameStatus)>) -> Report {
        Report {
            games,
            optional: Vec::new(),
        }
    }

    #[test]
    fn parses_the_report() {
        let r = parse(SAMPLE).unwrap();
        assert_eq!(r.games.len(), 3);
        assert!(matches!(
            r.games[0],
            (
                Game::K1,
                GameStatus::Found {
                    source: Source::Steam,
                    ..
                }
            )
        ));
        assert!(matches!(r.games[2], (Game::Ja, GameStatus::Missing)));
    }

    #[test]
    fn anything_else_is_none() {
        for text in [
            "",
            "error: unrecognized subcommand 'installs'",
            "{\"games\": 3}",
        ] {
            assert!(parse(text).is_none(), "{text}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn asks_the_stub_and_gives_up_on_a_hang() {
        assert!(ask(Path::new("tests/stub_kjk.sh")).is_some());
        // `cat` waits on its input forever: it is stopped, and there is no report.
        assert!(ask(Path::new("/bin/cat")).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn checks_a_folder_with_the_stub() {
        let stub = Path::new("tests/stub_kjk.sh");
        let good = check(stub, Game::K1, Path::new("/good"));
        assert!(matches!(good, Some(GameStatus::Found { .. })));
        let bad = check(stub, Game::Tsl, Path::new("/bad"));
        assert!(matches!(bad, Some(GameStatus::Refused { .. })));
        // A folder whose name looks like an option.
        let Some(GameStatus::Refused { path, .. }) = check(stub, Game::K1, Path::new("-odd"))
        else {
            panic!("the stub refuses every other folder")
        };
        assert!(path.is_absolute() && path.ends_with("-odd"), "{path:?}");
    }

    #[test]
    fn blocked_by_the_first_game_that_is_not_found() {
        let refused = GameStatus::Refused {
            path: PathBuf::from("/x"),
            why: String::new(),
        };
        let all = report(Game::ALL.map(found).to_vec());
        let missing = report(vec![
            found(Game::K1),
            (Game::Tsl, GameStatus::Missing),
            found(Game::Ja),
        ]);
        let not_usable = report(vec![found(Game::K1), found(Game::Tsl), (Game::Ja, refused)]);
        let cases = [
            (Some(&all), None),
            (Some(&missing), Some(Game::Tsl)),
            (Some(&not_usable), Some(Game::Ja)),
            (None, None),
        ];
        for (report, expected) in cases {
            assert_eq!(blocked_by(report), expected);
        }
    }

    #[test]
    fn ready_needs_every_game() {
        let all = report(Game::ALL.map(found).to_vec());
        let missing = report(vec![
            found(Game::K1),
            (Game::Tsl, GameStatus::Missing),
            found(Game::Ja),
        ]);
        assert!(all_ready(&all));
        assert!(!all_ready(&missing));
    }

    #[test]
    fn optional_ja_does_not_block_play() {
        let json = r#"{"games": [
          {"game": "k1",  "status": "found",   "path": "C:\\Games\\swkotor", "source": "steam"},
          {"game": "tsl", "status": "found",   "path": "C:\\Games\\kotor2",  "source": "gog"},
          {"game": "ja",  "status": "missing", "optional": true}
         ],
         "ffmpeg": {"status": "missing"}}"#;
        let r = parse(json).unwrap();
        assert!(r.is_optional(Game::Ja));
        assert!(r.optional_and_missing(Game::Ja));
        assert!(!r.is_optional(Game::K1));
        assert!(!r.is_optional(Game::Tsl));
        assert_eq!(blocked_by(Some(&r)), None);
        assert!(all_ready(&r));
        assert_eq!(
            status_word(&GameStatus::Missing, true),
            (Status::Muted, "Optional")
        );

        let refused_ja = Report {
            games: vec![
                found(Game::K1),
                found(Game::Tsl),
                (
                    Game::Ja,
                    GameStatus::Refused {
                        path: PathBuf::from("/wrong"),
                        why: "not ja".into(),
                    },
                ),
            ],
            optional: vec![Game::Ja],
        };
        // A refused Jedi Academy folder does not stop Play, but the "Setup"
        // section stays open so the player sees why kjk refused it.
        assert_eq!(blocked_by(Some(&refused_ja)), None);
        assert!(!all_ready(&refused_ja));
        assert!(!refused_ja.optional_and_missing(Game::Ja));
    }
}
