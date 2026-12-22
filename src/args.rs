//! The launcher's command line.
//! - `kjk-launcher [--couch|--gamepad|--big-picture|--desktop] [-- args]`
//!   opens the window; launcher flags before `--` are consumed and never
//!   passed through to kjk.
//! - `kjk-launcher --play ...` starts the selected version at once, for
//!   Steam's launch options, and ignores what follows.

use std::path::Path;

#[derive(Debug, PartialEq)]
pub enum Mode {
    /// Args for kjk (after "--", or all non-launcher args, as in 0.1.0).
    Window { pass: Vec<String> },
    /// "--play" seen; everything after it is ignored.
    Play,
}

#[derive(Debug, PartialEq)]
pub struct Parsed {
    pub mode: Mode,
    /// Explicit Couch Mode override from `--couch`/`--gamepad`/`--big-picture`
    /// (`Some(true)`) or `--desktop` (`Some(false)`).
    pub couch: Option<bool>,
}

pub fn parse(args: &[String]) -> Parsed {
    let mut couch = None;
    let mut rest = Vec::new();
    let mut after_sep = false;
    let mut play = false;
    let mut seen_sep = false;

    for arg in args {
        if after_sep {
            rest.push(arg.clone());
            continue;
        }
        match arg.as_str() {
            "--" => {
                after_sep = true;
                seen_sep = true;
                // Args before `--` were not meant for kjk when `--` is used.
                rest.clear();
            }
            "--couch" | "--gamepad" | "--big-picture" => couch = Some(true),
            "--desktop" => couch = Some(false),
            "--play" => {
                play = true;
                break;
            }
            _ => rest.push(arg.clone()),
        }
    }

    let mode = if play && !seen_sep {
        Mode::Play
    } else {
        Mode::Window { pass: rest }
    };
    Parsed { mode, couch }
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
        assert_eq!(
            parse(&s(&[])),
            Parsed {
                mode: Mode::Window { pass: vec![] },
                couch: None,
            }
        );
        assert_eq!(
            parse(&s(&["--couch"])),
            Parsed {
                mode: Mode::Window { pass: vec![] },
                couch: Some(true),
            }
        );
        assert_eq!(
            parse(&s(&["--gamepad", "--", "--mute"])),
            Parsed {
                mode: Mode::Window {
                    pass: s(&["--mute"]),
                },
                couch: Some(true),
            }
        );
        assert_eq!(
            parse(&s(&["--desktop", "--mute"])),
            Parsed {
                mode: Mode::Window {
                    pass: s(&["--mute"]),
                },
                couch: Some(false),
            }
        );
        assert_eq!(
            parse(&s(&["--play", "C:\\Steam\\swkotor.exe", "-x"])),
            Parsed {
                mode: Mode::Play,
                couch: None,
            }
        );
        assert_eq!(
            parse(&s(&["--couch", "--play", "swkotor.exe"])),
            Parsed {
                mode: Mode::Play,
                couch: Some(true),
            }
        );
    }

    #[test]
    fn steam_line_quotes_the_path() {
        assert_eq!(
            steam_line(Path::new("C:\\Games\\kjk launcher\\kjk-launcher.exe")),
            "\"C:\\Games\\kjk launcher\\kjk-launcher.exe\" --play %command%"
        );
    }
}
