//! The launcher's command line.
//! - `kjk-launcher [--couch|--gamepad|--big-picture|--desktop] [-- args]`
//!   opens the window; launcher flags before `--` are consumed and never
//!   passed through to kjk.
//! - `kjk-launcher --mods [--game k1|tsl] [--profile <id>]` opens the window
//!   on the Mods tab. kjk Studio starts the launcher this way.
//! - `kjk-launcher --play ...` starts the selected version at once, for
//!   Steam's launch options, and ignores what follows.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Window,
    /// "--play" seen; everything after it is ignored.
    Play,
}

/// What a start of the launcher asks of its window. A second start hands it
/// to the launcher that runs (`crate::running`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Start {
    /// Args for kjk (after "--", or all non-launcher args, as in 0.1.0).
    pub pass: Vec<String>,
    /// Explicit Couch Mode override from `--couch`/`--gamepad`/`--big-picture`
    /// (`Some(true)`) or `--desktop` (`Some(false)`).
    pub couch: Option<bool>,
    /// What `--mods` asks for.
    pub mods: Option<ShowMods>,
}

/// The Mods tab, with the profile that it shows. The profile does not become
/// the active one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShowMods {
    /// The key of a game, or `None` for the game that Mods showed last.
    pub game: Option<String>,
    /// The ID of a profile, or `None` for the active one.
    pub profile: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Parsed {
    pub mode: Mode,
    pub start: Start,
}

pub fn parse(args: &[String]) -> Parsed {
    let own = args.iter().take_while(|arg| *arg != "--");
    // kjk has an option `--game` too, so it is the launcher's own only
    // together with `--mods`.
    let mut mods = (own.clone())
        .any(|arg| arg == "--mods")
        .then(ShowMods::default);
    let mut couch = None;
    let mut rest = Vec::new();
    let mut play = false;

    let mut own = own.peekable();
    while let Some(arg) = own.next() {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (arg.as_str(), None),
        };
        match (name, &mut mods) {
            ("--couch" | "--gamepad" | "--big-picture", _) if value.is_none() => couch = Some(true),
            ("--desktop", _) if value.is_none() => couch = Some(false),
            ("--play", _) if value.is_none() => {
                play = true;
                break;
            }
            ("--mods", _) if value.is_none() => {}
            ("--game" | "--profile", Some(mods)) => {
                let next = || own.next_if(|next| !next.starts_with("--")).cloned();
                let value = value.or_else(next).filter(|value| !value.is_empty());
                match name {
                    "--game" => mods.game = value,
                    _ => mods.profile = value,
                }
            }
            _ => rest.push(arg.clone()),
        }
    }
    // Args before `--` were not meant for kjk when `--` is used.
    if let (false, Some(separator)) = (play, args.iter().position(|arg| arg == "--")) {
        rest = args[separator + 1..].to_vec();
    }

    let mode = if play {
        rest.clear();
        mods = None;
        Mode::Play
    } else {
        Mode::Window
    };
    Parsed {
        mode,
        start: Start {
            pass: rest,
            couch,
            mods,
        },
    }
}

/// The line for Steam's launch options, for this computer.
pub fn steam_line(launcher: &Path) -> String {
    format!("\"{}\" --play %command%", launcher.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|a| a.to_string()).collect()
    }

    #[test]
    fn parses_modes_and_strips_launcher_flags() {
        type Case<'a> = (&'a [&'a str], Mode, &'a [&'a str], Option<bool>);
        let cases: [Case; 8] = [
            (&[], Mode::Window, &[], None),
            (&["--couch"], Mode::Window, &[], Some(true)),
            (
                &["--gamepad", "--", "--mute"],
                Mode::Window,
                &["--mute"],
                Some(true),
            ),
            (
                &["--desktop", "--mute"],
                Mode::Window,
                &["--mute"],
                Some(false),
            ),
            // Without `--mods`, these are kjk's own.
            (
                &["--game", "k1", "--profile=x"],
                Mode::Window,
                &["--game", "k1", "--profile=x"],
                None,
            ),
            (
                &["--mute", "--", "--play", "--mods"],
                Mode::Window,
                &["--play", "--mods"],
                None,
            ),
            (
                &["--play", "C:\\Steam\\swkotor.exe", "-x", "--"],
                Mode::Play,
                &[],
                None,
            ),
            (
                &["--couch", "--mods", "--play", "swkotor.exe"],
                Mode::Play,
                &[],
                Some(true),
            ),
        ];
        for (args, mode, pass, couch) in cases {
            let start = Start {
                pass: s(pass),
                couch,
                mods: None,
            };
            assert_eq!(parse(&s(args)), Parsed { mode, start }, "{args:?}");
        }
    }

    #[test]
    fn mods_can_name_a_game_and_a_profile() {
        type Case<'a> = (&'a [&'a str], Option<&'a str>, Option<&'a str>);
        let cases: [Case; 8] = [
            (&["--mods"], None, None),
            (
                &["--mods", "--game", "tsl", "--profile", "dark-side"],
                Some("tsl"),
                Some("dark-side"),
            ),
            (
                &["--profile=dark-side", "--game=k1", "--mods"],
                Some("k1"),
                Some("dark-side"),
            ),
            (&["--mods", "--profile", "x"], None, Some("x")),
            // A value can be missing.
            (&["--mods", "--game", "--profile", "x"], None, Some("x")),
            (&["--mods", "--game="], None, None),
            (&["--mods", "--profile"], None, None),
            (&["--mods", "--game", "k2"], Some("k2"), None),
        ];
        for (args, game, profile) in cases {
            let mods = ShowMods {
                game: game.map(str::to_string),
                profile: profile.map(str::to_string),
            };
            for (more, couch) in [
                (None, None),
                (Some("--couch"), Some(true)),
                (Some("--desktop"), Some(false)),
            ] {
                let args: Vec<&str> = more.iter().chain(args).copied().collect();
                let start = Start {
                    pass: Vec::new(),
                    couch,
                    mods: Some(mods.clone()),
                };
                assert_eq!(parse(&s(&args)).start, start, "{args:?}");
            }
        }
        let with_more = parse(&s(&["--mods", "--game", "k1", "--", "--game", "tsl"]));
        assert_eq!(with_more.start.pass, s(&["--game", "tsl"]));
        assert_eq!(with_more.start.mods.unwrap().game.as_deref(), Some("k1"));
    }

    #[test]
    fn steam_line_quotes_the_path() {
        assert_eq!(
            steam_line(Path::new("C:\\Games\\kjk launcher\\kjk-launcher.exe")),
            "\"C:\\Games\\kjk launcher\\kjk-launcher.exe\" --play %command%"
        );
    }
}
