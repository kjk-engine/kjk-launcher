//! A picture of the window, to check its look without a screen grab.
//! `KJK_LAUNCHER_SHOT=<file.png>` saves the window once it has drawn a few
//! frames and nothing is loading, then closes it.
//! `KJK_LAUNCHER_TAB=play|mods|create|settings` picks the tab the window opens
//! on (`versions` opens the Versions page of Settings).
//! `KJK_LAUNCHER_PAGE=general|games|mods|saves|versions|ai` picks the page
//! Settings opens on. `KJK_LAUNCHER_SIZE=800x520` opens the window at that
//! size. `KJK_LAUNCHER_MENU=1` opens the version menu, and
//! `KJK_LAUNCHER_MENU=move:<folder>` opens the dialog that asks to move
//! kjk's folder there (nothing moves unless that dialog is answered).
//! `KJK_LAUNCHER_MENU=type:<text>` opens the dialog for a typed folder path
//! with that text in it. `KJK_LAUNCHER_MENU=add:<program>` opens the dialog
//! that adds a build of the player's own with that program chosen.
//! `KJK_LAUNCHER_SCROLL=<points>` scrolls the Mods tab and the open page of
//! Settings down that far. `KJK_LAUNCHER_WAIT=<seconds>` takes the picture
//! no sooner than that many seconds after the window opened, so that a
//! change made meanwhile shows in it. `KJK_LAUNCHER_KEYS="tab tab shift+tab enter"` replays
//! those keys one by one and saves a numbered picture after each. A key can
//! have `shift+`, `alt+` and `cmd+` before it (`cmd+` is Ctrl outside
//! macOS), such as `alt+up` or `cmd+shift+z`.
//! `KJK_LAUNCHER_LIST` sets up the Mods list for a picture. It takes parts
//! separated by commas. `select:<mod>+<mod>` selects those mods.
//! `menu:<mod>` opens that mod's right-click menu. `profiles` opens the
//! profile menu, and `alert` opens the alert card. `search:<words>` types
//! those words into the search field. `flash` takes the picture only after
//! another program changed a mod and its row started to flash.

use crate::pad::emulate::PadScript;
use crate::pad::{PadAction, PadKind};
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;

/// Frames in a row with nothing loading before the picture is taken. A menu
/// that opened when the last reply came in has faded in by then.
const SETTLE: u32 = 20;
/// Frames between two replayed keys, and how many frames after a key its
/// picture is taken.
const KEY_STEP: u32 = 8;
const KEY_SHOT: u32 = 5;

#[derive(Default)]
pub struct Shot {
    to: Option<PathBuf>,
    frames: u32,
    /// Frames in a row with nothing loading.
    calm: u32,
    /// No picture before this time (`KJK_LAUNCHER_WAIT`).
    not_before: Option<std::time::Instant>,
    asked: bool,
    /// Keys `KJK_LAUNCHER_KEYS` replays, one every `KEY_STEP` frames.
    keys: Vec<(egui::Key, egui::Modifiers)>,
    /// The key to hand to the next frame's input.
    pending: Option<(egui::Key, egui::Modifiers)>,
    /// Scripted controller steps from `KJK_LAUNCHER_PAD`.
    pad: Option<PadScript>,
    /// Whether `KJK_LAUNCHER_SHOT` already captured the initial settled frame
    /// before replaying a controller script (`<stem>-00.png`).
    captured_initial: bool,
    /// The frame the keys/pad started on, once the window settled.
    start: Option<u32>,
}

impl Shot {
    /// The picture the environment asks for, if any.
    pub fn from_env() -> Shot {
        let keys = std::env::var("KJK_LAUNCHER_KEYS").unwrap_or_default();
        let wait = std::env::var("KJK_LAUNCHER_WAIT")
            .ok()
            .and_then(|seconds| seconds.trim().parse::<u64>().ok());
        Shot {
            to: std::env::var_os("KJK_LAUNCHER_SHOT").map(PathBuf::from),
            keys: keys.split_whitespace().filter_map(key).collect(),
            not_before: wait
                .map(|seconds| std::time::Instant::now() + std::time::Duration::from_secs(seconds)),
            pad: PadScript::from_env(),
            ..Shot::default()
        }
    }

    /// Returns the emulated controller kind if a controller script is active.
    pub fn pad_kind(&self) -> Option<PadKind> {
        self.pad.as_ref().map(|p| p.kind)
    }

    /// Whether a scripted shot or controller script is driving this run.
    pub fn active(&self) -> bool {
        self.to.is_some() || self.pad.is_some()
    }

    /// Adds the key that is due to this frame's input, as a press and a
    /// release.
    pub fn input(&mut self, raw: &mut egui::RawInput) {
        let Some((key, modifiers)) = self.pending.take() else {
            return;
        };
        for pressed in [true, false] {
            raw.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
    }

    /// Advances the scripted controller (if settled and configured),
    /// returning `(actions, scroll_velocity_pts_per_sec)`.
    pub fn pad_step(&mut self, ctx: &egui::Context) -> (Vec<PadAction>, f32) {
        if self.start.is_none() {
            return (Vec::new(), 0.0);
        }
        let Some(script) = &mut self.pad else {
            return (Vec::new(), 0.0);
        };
        if script.finished() {
            return (Vec::new(), 0.0);
        }
        let (actions, scroll, shot_step) = script.advance();
        if let (Some(step), Some(to)) = (shot_step, &self.to) {
            save(ctx, numbered(to, step), false);
        }
        (actions, scroll)
    }

    /// Counts a frame. Once enough frames are drawn and nothing is loading
    /// (`busy`), it replays the keys of `KJK_LAUNCHER_KEYS` or controller
    /// steps of `KJK_LAUNCHER_PAD` and saves a numbered picture after each
    /// step (`<name>-01.png` and on). When nothing loads any more, it saves
    /// the final picture and closes the window.
    pub fn frame(&mut self, ctx: &egui::Context, busy: bool) {
        if self.to.is_none() && self.pad.is_none() {
            return;
        }
        self.frames += 1;
        self.calm = if busy { 0 } else { self.calm + 1 };
        ctx.request_repaint();
        if self.asked {
            return;
        }
        if self.start.is_none() && self.calm >= SETTLE {
            self.start = Some(self.frames);
            if self.pad.is_some() && !self.captured_initial {
                self.captured_initial = true;
                if let Some(to) = &self.to {
                    save(ctx, numbered(to, 0), false);
                }
            }
        }
        let Some(start) = self.start else {
            return;
        };
        if let Some(script) = &self.pad {
            if !script.finished() {
                return;
            }
        }
        let since = self.frames - start;
        let step = (since / KEY_STEP) as usize;
        if step < self.keys.len() {
            match since % KEY_STEP {
                0 => self.pending = Some(self.keys[step]),
                KEY_SHOT => {
                    if let Some(to) = &self.to {
                        save(ctx, numbered(to, step + 1), false);
                    }
                }
                _ => {}
            }
            return;
        }
        let early = self
            .not_before
            .is_some_and(|at| std::time::Instant::now() < at);
        if busy || early {
            return;
        }
        if let Some(to) = self.to.clone() {
            self.asked = true;
            save(ctx, to, true);
        }
    }
}

/// `shot-03.png` for `shot.png` and 3.
fn numbered(to: &std::path::Path, n: usize) -> PathBuf {
    let stem = to.file_stem().unwrap_or_default().to_string_lossy();
    to.with_file_name(format!("{stem}-{n:02}.png"))
}

/// Saves the window's picture at `to`, and closes the window after with
/// `close`.
fn save(ctx: &egui::Context, to: PathBuf, close: bool) {
    let closing = ctx.clone();
    ctx.request_screenshot(move |image: Arc<egui::ColorImage>| {
        let [w, h] = image.size;
        let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
        match image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|img| img.save(&to)) {
            Some(Ok(())) => eprintln!("saved {}", to.display()),
            other => eprintln!("could not save {}: {other:?}", to.display()),
        }
        if close {
            closing.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        closing.request_repaint();
    });
}

/// A key of `KJK_LAUNCHER_KEYS`: tab, up, down, left, right, enter, space,
/// escape or a letter, with any of `shift+`, `alt+` and `cmd+` before it.
pub(crate) fn key(name: &str) -> Option<(egui::Key, egui::Modifiers)> {
    use egui::Key;
    let mut modifiers = egui::Modifiers::NONE;
    let mut name = name;
    loop {
        let (modifier, rest) = match name.split_once('+') {
            Some(("shift", rest)) => (egui::Modifiers::SHIFT, rest),
            Some(("alt", rest)) => (egui::Modifiers::ALT, rest),
            Some(("cmd", rest)) => (egui::Modifiers::COMMAND, rest),
            _ => break,
        };
        modifiers |= modifier;
        name = rest;
    }
    let key = match name {
        "tab" => Key::Tab,
        "up" => Key::ArrowUp,
        "down" => Key::ArrowDown,
        "left" => Key::ArrowLeft,
        "right" => Key::ArrowRight,
        "enter" => Key::Enter,
        "space" => Key::Space,
        "escape" => Key::Escape,
        letter => Key::from_name(&letter.to_ascii_uppercase())?,
    };
    // On macOS, egui reads Cmd as the command key and also sets `mac_cmd`.
    if modifiers.command && cfg!(target_os = "macos") {
        modifiers.mac_cmd = true;
    } else if modifiers.command {
        modifiers.ctrl = true;
    }
    Some((key, modifiers))
}

/// How `KJK_LAUNCHER_LIST` sets up the Mods list for a picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListSetup {
    pub select: Vec<String>,
    pub menu: Option<String>,
    pub profiles: bool,
    pub alert: bool,
    pub search: Option<String>,
    pub flash: bool,
}

/// The setup that `KJK_LAUNCHER_LIST` asks for.
pub fn list() -> ListSetup {
    let text = std::env::var("KJK_LAUNCHER_LIST").unwrap_or_default();
    list_setup(&text)
}

fn list_setup(text: &str) -> ListSetup {
    let mut setup = ListSetup::default();
    for part in text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        match part.split_once(':') {
            Some(("select", mods)) => setup.select = mods.split('+').map(str::to_string).collect(),
            Some(("menu", name)) => setup.menu = Some(name.to_string()),
            Some(("search", words)) => setup.search = Some(words.to_string()),
            _ if part == "profiles" => setup.profiles = true,
            _ if part == "alert" => setup.alert = true,
            _ if part == "flash" => setup.flash = true,
            _ => eprintln!("KJK_LAUNCHER_LIST: {part} is not a setup"),
        }
    }
    setup
}

/// The window size `KJK_LAUNCHER_SIZE=<width>x<height>` asks for, in points.
pub fn window_size() -> Option<[f32; 2]> {
    let size = std::env::var("KJK_LAUNCHER_SIZE").ok()?;
    let (width, height) = size.split_once('x')?;
    Some([width.trim().parse().ok()?, height.trim().parse().ok()?])
}

/// The Settings page named by `KJK_LAUNCHER_PAGE`, lowercased.
pub fn page() -> Option<String> {
    std::env::var("KJK_LAUNCHER_PAGE")
        .ok()
        .map(|page| page.trim().to_ascii_lowercase())
}

/// The tab named by `KJK_LAUNCHER_TAB`, lowercased.
pub fn tab() -> Option<String> {
    std::env::var("KJK_LAUNCHER_TAB")
        .ok()
        .map(|tab| tab.trim().to_ascii_lowercase())
}

/// Whether `KJK_LAUNCHER_MENU=1` asks for the version menu to be open.
pub fn menu_open() -> bool {
    std::env::var("KJK_LAUNCHER_MENU").is_ok_and(|v| v == "1")
}

/// How far `KJK_LAUNCHER_SCROLL` scrolls the page down, in points.
pub fn scroll() -> Option<f32> {
    std::env::var("KJK_LAUNCHER_SCROLL").ok()?.parse().ok()
}

/// The text in the dialog for a typed path that `KJK_LAUNCHER_MENU=type`
/// or `type:<text>` opens.
pub fn typed_open() -> Option<String> {
    let menu = std::env::var("KJK_LAUNCHER_MENU").ok()?;
    if menu == "type" {
        return Some(String::new());
    }
    menu.strip_prefix("type:").map(str::to_string)
}

/// The program `KJK_LAUNCHER_MENU=add:<program>` opens the dialog that
/// adds a build of the player's own with (`add:` alone opens it empty).
pub fn add_build() -> Option<Option<PathBuf>> {
    let menu = std::env::var("KJK_LAUNCHER_MENU").ok()?;
    let program = menu.strip_prefix("add")?;
    Some(
        program
            .strip_prefix(':')
            .filter(|p| !p.is_empty())
            .map(PathBuf::from),
    )
}

/// The folder `KJK_LAUNCHER_MENU=move:<folder>` names.
pub fn move_to() -> Option<PathBuf> {
    let menu = std::env::var("KJK_LAUNCHER_MENU").ok()?;
    menu.strip_prefix("move:").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_their_modifiers() {
        use egui::{Key, Modifiers};
        let command = if cfg!(target_os = "macos") {
            Modifiers::MAC_CMD | Modifiers::COMMAND
        } else {
            Modifiers::CTRL | Modifiers::COMMAND
        };
        let cases = [
            ("down", Some((Key::ArrowDown, Modifiers::NONE))),
            ("shift+tab", Some((Key::Tab, Modifiers::SHIFT))),
            ("alt+up", Some((Key::ArrowUp, Modifiers::ALT))),
            ("cmd+f", Some((Key::F, command))),
            ("cmd+shift+z", Some((Key::Z, command | Modifiers::SHIFT))),
            ("hyper+x", None),
            ("nothing", None),
        ];
        for (name, expected) in cases {
            assert_eq!(key(name), expected, "{name}");
        }
    }

    #[test]
    fn the_list_setup_reads_each_part() {
        let setup = list_setup("select:k1cp+robes, menu:robes,profiles,alert,search:hk,flash");
        let expected = ListSetup {
            select: vec!["k1cp".into(), "robes".into()],
            menu: Some("robes".into()),
            profiles: true,
            alert: true,
            search: Some("hk".into()),
            flash: true,
        };
        assert_eq!(setup, expected);
        assert_eq!(list_setup(""), ListSetup::default());
    }
}
