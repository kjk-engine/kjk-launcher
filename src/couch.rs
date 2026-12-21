//! Steam Deck, Steam Big Picture and gamescope ("Couch Mode") detection,
//! display scaling, Steam on-screen keyboard, and virtual gamepad hints.

use crate::pad::PadKind;
use crate::theme;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

/// Target logical height in points for Couch Mode: gives 1024×640 on a
/// 1280×800 Steam Deck and 1137×640 on any 16:9 TV.
const COUCH_TARGET_HEIGHT: f32 = 640.0;

/// User preference for Couch Mode in `launcher.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CouchMode {
    /// Enter Couch Mode automatically in Steam Deck Game Mode or Steam Big
    /// Picture.
    #[default]
    Auto,
    /// Always open fullscreen with 10-foot scaling and controller prompts.
    On,
    /// Always open as a normal desktop window (controllers still work).
    Off,
}

impl CouchMode {
    pub const ALL: [CouchMode; 3] = [CouchMode::Auto, CouchMode::On, CouchMode::Off];

    pub fn label(self) -> &'static str {
        match self {
            CouchMode::Auto => "Automatic (Steam Deck / Big Picture)",
            CouchMode::On => "Always on",
            CouchMode::Off => "Off",
        }
    }
}

/// Whether this machine is a Steam Deck: Steam sets `SteamDeck=1` for its
/// own games, and Linux DMI names Valve's Jupiter (LCD) or Galileo (OLED)
/// even for non-Steam games.
pub fn on_steam_deck() -> bool {
    static DECK: OnceLock<bool> = OnceLock::new();
    *DECK.get_or_init(|| {
        if env_truthy("SteamDeck") {
            return true;
        }
        #[cfg(target_os = "linux")]
        {
            let read = |name: &str| std::fs::read_to_string(format!("/sys/class/dmi/id/{name}"));
            let valve = read("board_vendor").is_ok_and(|v| v.trim() == "Valve");
            let model =
                read("product_name").is_ok_and(|n| matches!(n.trim(), "Jupiter" | "Galileo"));
            valve && model
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    })
}

/// Whether the launcher runs inside a gamescope compositor (Steam Deck
/// Game Mode, SteamOS, Bazzite, ChimeraOS).
pub fn in_gamescope() -> bool {
    env_non_empty("GAMESCOPE_WAYLAND_DISPLAY") || env_truthy("KJK_LAUNCHER_GAMESCOPE")
}

/// Whether Steam started the launcher from Big Picture or Steam Deck Game
/// Mode (Gamepad UI / Tenfoot).
pub fn in_steam_big_picture() -> bool {
    env_truthy("SteamGamepadUI") || env_truthy("SteamTenfoot")
}

/// Whether the launcher was started under Steam (either as a non-Steam game
/// or via Steam Launch Options).
pub fn under_steam() -> bool {
    env_non_empty("SteamAppId")
        || env_non_empty("SteamGameId")
        || env_non_empty("STEAM_COMPAT_APP_ID")
        || in_steam_big_picture()
        || env_truthy("SteamDeck")
        || env_truthy("KJK_LAUNCHER_STEAM")
}

/// Whether Couch Mode activates automatically without an explicit flag.
/// Deliberately excludes Steam Deck Desktop Mode launched outside Big
/// Picture / gamescope so desktop users keep a normal window.
pub fn auto_couch() -> bool {
    in_steam_big_picture() || in_gamescope()
}

/// Explicit environment override (`KJK_LAUNCHER_COUCH=1` or `0`).
pub fn env_override() -> Option<bool> {
    let raw = std::env::var("KJK_LAUNCHER_COUCH").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "0"
        || trimmed.eq_ignore_ascii_case("false")
        || trimmed.eq_ignore_ascii_case("off")
    {
        Some(false)
    } else {
        Some(true)
    }
}

/// Resolves whether Couch Mode is active for this run.
/// Precedence: CLI flag > `KJK_LAUNCHER_COUCH` env > `config` (`On`/`Off`,
/// or `Auto` -> `auto`).
pub fn resolve(cli: Option<bool>, env: Option<bool>, config: CouchMode, auto: bool) -> bool {
    cli.or(env).unwrap_or(match config {
        CouchMode::On => true,
        CouchMode::Off => false,
        CouchMode::Auto => auto,
    })
}

/// Computes the egui `zoom_factor` for Couch Mode from the viewport's
/// physical pixel size and `native_pixels_per_point`.
///
/// Using physical pixels rather than assuming `native_ppp == 1.0` keeps the
/// UI legible even when X11 under gamescope guesses a scale of ~2.2 or on
/// 4K TVs with 150%–200% OS scaling. Logical dimensions are clamped so the
/// layout never shrinks below `theme::WINDOW_MIN`.
pub fn zoom_factor(physical_size: [f32; 2], native_ppp: f32) -> f32 {
    let [pw, ph] = physical_size;
    if pw <= 0.0 || ph <= 0.0 {
        return 1.0;
    }
    let native = native_ppp.max(0.5);
    let max_ppp = (pw / theme::WINDOW_MIN[0]).min(ph / theme::WINDOW_MIN[1]);
    let target_ppp = (ph / COUCH_TARGET_HEIGHT).max(1.0).min(max_ppp).max(0.5);
    (target_ppp / native).clamp(0.5, 4.0)
}

/// Prepares Linux environment variables before winit or gilrs start (must
/// be called on the main thread before spawning any threads):
/// - Sets `WINIT_X11_SCALE_FACTOR=1` under gamescope if unset, matching kjk,
///   so X11 does not guess a ~2.2 scale factor on a Steam Deck panel.
/// - Appends kernel-derived mappings for Valve's physical pads to
///   `SDL_GAMECONTROLLERCONFIG` so Deck Desktop Mode maps every button
///   accurately regardless of kernel version.
pub fn prepare_linux_env() {
    #[cfg(target_os = "linux")]
    {
        if in_gamescope() && std::env::var_os("WINIT_X11_SCALE_FACTOR").is_none() {
            std::env::set_var("WINIT_X11_SCALE_FACTOR", "1");
        }
        if let Some(ours) = crate::pad::linux::valve_mappings() {
            let existing = std::env::var("SDL_GAMECONTROLLERCONFIG").unwrap_or_default();
            let combined = if existing.is_empty() {
                ours
            } else {
                format!("{existing}\n{ours}")
            };
            std::env::set_var("SDL_GAMECONTROLLERCONFIG", combined);
        }
    }
}

/// Asks Steam to open its floating on-screen keyboard when running under
/// Steam (Big Picture or Steam Deck Game Mode). Does nothing outside Steam.
pub fn open_steam_keyboard() -> bool {
    if !under_steam() && !on_steam_deck() {
        return false;
    }
    let uri = "steam://open/keyboard";
    let launched = if cfg!(target_os = "linux") {
        // Call `steam` directly rather than `xdg-open`, which may lack a
        // handler or open a browser inside gamescope.
        Command::new("steam").arg(uri).spawn().is_ok()
    } else if cfg!(windows) {
        // `explorer.exe` dispatches the URI without flashing a console.
        Command::new("explorer.exe").arg(uri).spawn().is_ok()
    } else {
        Command::new("open").arg(uri).spawn().is_ok()
    };
    if launched {
        crate::log::line("requested Steam on-screen keyboard");
    }
    launched
}

/// Reads Steam's `SteamVirtualGamepadInfo` file (when set by Steam Input)
/// to determine the real physical controller type behind Steam's virtual
/// gamepad, so DualSense / Switch Pro controllers show their own glyphs
/// even when routed through Steam Input.
pub fn steam_virtual_gamepad_kind(slot: usize) -> Option<PadKind> {
    let path = std::env::var_os("SteamVirtualGamepadInfo")?;
    let text = std::fs::read_to_string(Path::new(&path)).ok()?;
    parse_virtual_gamepad_info(&text, slot)
}

/// Parses Steam's `SteamVirtualGamepadInfo` KeyValues/VDF text for `slot`.
pub fn parse_virtual_gamepad_info(text: &str, slot: usize) -> Option<PadKind> {
    let target = format!("\"slot {slot}\"");
    let mut in_slot = false;
    let mut depth: i32 = 0;
    for raw in text.lines() {
        let line = raw.trim();
        if !in_slot {
            if line.eq_ignore_ascii_case(&target) {
                in_slot = true;
                depth = 0;
            }
            continue;
        }
        if line == "{" {
            depth += 1;
            continue;
        }
        if line == "}" {
            depth -= 1;
            if depth <= 0 {
                break;
            }
            continue;
        }
        if let Some((key, value)) = kv_pair(line) {
            if key.eq_ignore_ascii_case("ControllerType") || key.eq_ignore_ascii_case("name") {
                if let Some(kind) = kind_from_steam_hint(value) {
                    return Some(kind);
                }
            }
        }
    }
    None
}

fn kv_pair(line: &str) -> Option<(&str, &str)> {
    let mut parts = line.split('"');
    let _before = parts.next()?;
    let key = parts.next()?;
    let _mid = parts.next()?;
    let value = parts.next()?;
    Some((key, value))
}

fn kind_from_steam_hint(hint: &str) -> Option<PadKind> {
    let lower = hint.to_ascii_lowercase();
    if lower.contains("neptune") || lower.contains("steam deck") || lower.contains("steamdeck") {
        Some(PadKind::Deck)
    } else if lower.contains("ps3")
        || lower.contains("ps4")
        || lower.contains("ps5")
        || lower.contains("playstation")
        || lower.contains("dualsense")
        || lower.contains("dualshock")
    {
        Some(PadKind::PlayStation)
    } else if lower.contains("switch") || lower.contains("nintendo") || lower.contains("joycon") {
        Some(PadKind::Nintendo)
    } else if lower.contains("xbox") || lower.contains("xinput") {
        Some(PadKind::Xbox)
    } else {
        None
    }
}

fn env_non_empty(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.trim().is_empty())
}

fn env_truthy(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| {
        let t = v.trim();
        !t.is_empty() && t != "0" && !t.eq_ignore_ascii_case("false")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_precedence() {
        assert!(resolve(Some(true), Some(false), CouchMode::Off, false));
        assert!(!resolve(Some(false), Some(true), CouchMode::On, true));
        assert!(resolve(None, Some(true), CouchMode::Off, false));
        assert!(!resolve(None, Some(false), CouchMode::On, true));
        assert!(resolve(None, None, CouchMode::On, false));
        assert!(!resolve(None, None, CouchMode::Off, true));
        assert!(resolve(None, None, CouchMode::Auto, true));
        assert!(!resolve(None, None, CouchMode::Auto, false));
    }

    #[test]
    fn zoom_scales_from_physical_pixels() {
        // Steam Deck 1280x800 at native 1.0 -> 1.25 zoom (1024x640 logical).
        let deck = zoom_factor([1280.0, 800.0], 1.0);
        assert!((deck - 1.25).abs() < 0.01, "deck={deck}");

        // Steam Deck 1280x800 when X11 guessed 2.2 scale -> ~0.568 zoom so
        // effective ppp stays 1.25 (1024x640 logical, above 800x520 min).
        let deck_x11 = zoom_factor([1280.0, 800.0], 2.2);
        assert!((deck_x11 * 2.2 - 1.25).abs() < 0.02, "deck_x11={deck_x11}");

        // 1920x1080 TV at 1.0 -> 1.6875 zoom (1137x640 logical).
        let fhd = zoom_factor([1920.0, 1080.0], 1.0);
        assert!((fhd - 1.6875).abs() < 0.01, "fhd={fhd}");

        // 3840x2160 4K TV at 2.0 OS DPI -> 1.6875 zoom (effective 3.375).
        let uhd = zoom_factor([3840.0, 2160.0], 2.0);
        assert!((uhd * 2.0 - 3.375).abs() < 0.02, "uhd={uhd}");

        // Small 800x520 window stays clamped >= 800x520 logical.
        let small = zoom_factor([800.0, 520.0], 1.0);
        assert!((small - 1.0).abs() < 0.01, "small={small}");
    }

    #[test]
    fn parses_steam_virtual_gamepad_info() {
        let vdf = r#"
"controllers"
{
    "slot 0"
    {
        "name"              "DualSense Wireless Controller"
        "ControllerType"    "controller_ps5"
    }
    "slot 1"
    {
        "name"              "Nintendo Switch Pro Controller"
        "ControllerType"    "controller_switch_pro"
    }
    "slot 2"
    {
        "name"              "Steam Deck"
        "ControllerType"    "controller_neptune"
    }
}
"#;
        assert_eq!(
            parse_virtual_gamepad_info(vdf, 0),
            Some(PadKind::PlayStation)
        );
        assert_eq!(parse_virtual_gamepad_info(vdf, 1), Some(PadKind::Nintendo));
        assert_eq!(parse_virtual_gamepad_info(vdf, 2), Some(PadKind::Deck));
        assert_eq!(parse_virtual_gamepad_info(vdf, 3), None);
    }
}
