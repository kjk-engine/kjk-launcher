//! Pictures of the launcher without a window. The ignored test below draws
//! the whole launcher into memory, plays a script of clicks and keys on it,
//! and saves pictures. It reads the same environment variables as a real
//! launcher (see `shot.rs`), so a script can pick the tab and the folders.
//!
//! `KJK_LAUNCHER_STEPS=<file>` names the script and `KJK_LAUNCHER_PICTURES`
//! names the folder for the pictures. `KJK_LAUNCHER_START` has the options
//! that the launcher starts with, such as `--mods --game tsl`. Run it with:
//!
//! `cargo test --lib -- --ignored --exact ui::offscreen::plays_a_script`
//!
//! Each line of the script is one step. A line that starts with `#` is
//! skipped. The steps are:
//!
//! - `shot <name>` saves the picture `<name>.png`.
//! - `click <words>` and `rclick <words>` click the control with that label.
//!   `click <words> @2` clicks the second one, from the top.
//! - `at <x> <y>` clicks a place in the window, and `rat <x> <y>` right-clicks
//!   it.
//! - `hover <words>` moves the pointer over a control, and `leave` moves it
//!   away.
//! - `key <key>` presses a key, written as in `KJK_LAUNCHER_KEYS`.
//! - `pad <buttons>` presses buttons of a controller, written as in
//!   `KJK_LAUNCHER_PAD`.
//! - `type <text>` types into the field with the keyboard focus.
//! - `drop <path> | <path>` drops files or folders on the window.
//! - `over <x> <y>` moves the pointer to a place, and `scroll <points>` turns
//!   the wheel there.
//! - `size <width>x<height>` changes the window's size.
//! - `wait <seconds>` lets the launcher run that long.
//! - `see <words>` and `gone <words>` wait until a label has, or no label
//!   has, those words. They fail after 30 seconds.
//! - `sh <command>` runs a shell command and waits for it to end.
//! - `reopen <command>` closes the launcher, runs a shell command, and opens
//!   the launcher again.
//! - `start <options>` starts the launcher once more with these options, while
//!   the first one runs. It fails when the first one does not take them.
//! - `tree` prints every label in the window.
//!
//! A script must not click a button that opens the system's file dialog,
//! because that dialog is a real window.

use super::*;
use crate::pad::emulate::{self, PadScript};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use egui_kittest::Harness;
use std::time::Instant;

/// How long the launcher runs after each step, so that a reply of the mod
/// service and a fade are done.
const SETTLE: Duration = Duration::from_millis(700);
const FRAME: Duration = Duration::from_millis(16);

/// How long a step waits for the words that it names. On a busy computer
/// the mod service needs seconds to answer.
const PATIENCE: Duration = Duration::from_secs(30);

/// A file or a folder that a script drops on the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Runs the launcher for `time`.
pub(super) fn run_for(harness: &mut Harness<'_, App>, time: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        harness.step();
        std::thread::sleep(FRAME);
    }
}

/// The words of each visible label, with the middle of its control and
/// whether it can be clicked, from the top. The description of a control
/// follows its label.
pub(super) fn labels(harness: &Harness<'_, App>) -> Vec<(String, egui::Pos2, bool)> {
    let window = harness.ctx.content_rect();
    let mut found: Vec<(String, egui::Pos2, bool)> = harness
        .query_all(egui_kittest::kittest::by().recursive(true))
        // egui lists each line of a wrapped text once more.
        .filter(|node| node.accesskit_node().role() != egui::Role::TextRun)
        .flat_map(|node| {
            let inner = node.accesskit_node();
            // Plain text that the player can select takes clicks as well.
            let clicks = inner.role() != egui::Role::Label
                && inner.data().supports_action(egui::accesskit::Action::Click);
            [inner.label().or(inner.value()), inner.description()]
                .into_iter()
                .flatten()
                .map(|words| words.trim().to_string())
                .filter(|words| !words.is_empty() && window.intersects(node.rect()))
                .map(|words| (words, node.rect().center(), clicks))
                .collect::<Vec<_>>()
        })
        .collect();
    found.sort_by(|a, b| a.1.y.total_cmp(&b.1.y).then(a.1.x.total_cmp(&b.1.x)));
    found
}

/// The place of the control a step names: a label with exactly those words,
/// or else one that contains them. Controls that take clicks come first.
pub(super) fn find(harness: &Harness<'_, App>, target: &str) -> egui::Pos2 {
    search(harness, target).unwrap_or_else(|| {
        let all = labels(harness);
        let seen: Vec<&str> = all.iter().map(|(label, ..)| label.as_str()).collect();
        panic!("nothing on screen is labelled {target:?}. On screen: {seen:#?}")
    })
}

fn search(harness: &Harness<'_, App>, target: &str) -> Option<egui::Pos2> {
    let (words, nth) = match target.rsplit_once(" @") {
        Some((words, n)) if n.parse::<usize>().is_ok() => (words, n.parse().unwrap_or(1)),
        _ => (target, 1),
    };
    let all = labels(harness);
    for (exact, needs_click) in [(true, true), (true, false), (false, true), (false, false)] {
        let named = |label: &str| {
            if exact {
                label == words
            } else {
                label.contains(words)
            }
        };
        let mut hits =
            (all.iter()).filter(|(label, _, clicks)| named(label) && (*clicks || !needs_click));
        if let Some((_, at, _)) = hits.nth(nth - 1) {
            return Some(*at);
        }
    }
    None
}

/// Runs the launcher until `done`, for `PATIENCE` at most.
fn wait_until(harness: &mut Harness<'_, App>, done: impl Fn(&Harness<'_, App>) -> bool) {
    let end = Instant::now() + PATIENCE;
    while !done(harness) && Instant::now() < end {
        run_for(harness, FRAME);
    }
}

/// `find`, once the control is on screen.
fn await_control(harness: &mut Harness<'_, App>, target: &str) -> egui::Pos2 {
    wait_until(harness, |harness| search(harness, target).is_some());
    find(harness, target)
}

pub(super) fn click(harness: &mut Harness<'_, App>, pos: egui::Pos2, button: egui::PointerButton) {
    harness.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        harness.event(mouse(pos, button, pressed));
    }
}

/// The player presses `button` of the mouse at `pos`, or lets it go.
pub(super) fn mouse(pos: egui::Pos2, button: egui::PointerButton, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Does what the buttons of an Xbox controller do. The harness does not call
/// `raw_input_hook`, where the launcher reads a real controller.
pub(super) fn pad(harness: &mut Harness<'_, App>, actions: Vec<PadAction>) {
    let mut raw = egui::RawInput::default();
    if let App::Ready(ready) = harness.state_mut() {
        ready.take_pad_actions(PadKind::Xbox, actions, &mut raw);
    }
    for event in raw.events {
        harness.event(event);
    }
}

/// Presses `buttons`, written as in `KJK_LAUNCHER_PAD`, and calls `each` after
/// every frame.
pub(super) fn play_pad(
    harness: &mut Harness<'_, App>,
    buttons: &str,
    mut each: impl FnMut(&mut Harness<'_, App>),
) {
    let mut script = PadScript::new(PadKind::Xbox, emulate::parse(buttons));
    while !script.finished() {
        let (actions, ..) = script.advance();
        if !actions.is_empty() {
            pad(harness, actions);
        }
        harness.step();
        each(harness);
    }
}

fn pair(rest: &str, between: char) -> egui::Vec2 {
    let (a, b) = rest.split_once(between).expect("two numbers");
    let number = |text: &str| text.trim().parse().expect("a number");
    egui::vec2(number(a), number(b))
}

/// Lets the launcher draw signs that its own fonts do not have, with the
/// fonts of the computer, as a real window does. A sign that no font has is a
/// box.
pub(super) fn draw_every_script(ctx: &egui::Context) {
    ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    ctx.add_font_provider(Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
}

/// What the launcher does with the options in `words`.
fn start_with(words: &str) -> Start {
    let words: Vec<String> = words.split_whitespace().map(String::from).collect();
    crate::args::parse(&words).start
}

/// Opens the launcher, and lets it run until the mod service answered. Later
/// starts find it.
fn open() -> Harness<'static, App> {
    let start = start_with(&std::env::var("KJK_LAUNCHER_START").unwrap_or_default());
    let opened = config::open_noting();
    let root = opened.as_ref().map(|(paths, ..)| paths.root.clone());
    let begun = running::begin(&root.expect("the launcher's folder"), &start, false);
    let Begin::Open(this) = begun else {
        panic!("another launcher took the options");
    };
    let mut harness = Harness::builder()
        .with_size(shot::window_size().unwrap_or(theme::WINDOW))
        .with_pixels_per_point(2.0)
        .wgpu()
        .build_eframe(|cc| {
            draw_every_script(&cc.egui_ctx);
            let mut app = App::open(&cc.egui_ctx, opened, start, None);
            if let App::Ready(ready) = &mut app {
                ready.listen(&cc.egui_ctx, this);
            }
            app
        });
    run_for(&mut harness, Duration::from_secs(3));
    harness
}

/// Runs a shell command and waits for it to end.
fn run_shell(command: &str) {
    let status = std::process::Command::new("sh")
        .args(["-c", command])
        .status();
    assert!(status.is_ok_and(|s| s.success()), "{command} failed");
}

fn play(harness: &mut Harness<'_, App>, line: &str, pictures: &std::path::Path) {
    use egui::PointerButton::{Primary, Secondary};
    let (step, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    match step {
        "shot" => {
            let to = pictures.join(format!("{rest}.png"));
            let picture = harness.render().expect("the picture is drawn");
            picture.save(&to).expect("the picture is saved");
            eprintln!("saved {}", to.display());
            return;
        }
        "click" | "rclick" => {
            let button = if step == "click" { Primary } else { Secondary };
            let at = await_control(harness, rest);
            click(harness, at, button);
        }
        "at" => click(harness, pair(rest, ' ').to_pos2(), Primary),
        "rat" => click(harness, pair(rest, ' ').to_pos2(), Secondary),
        "hover" => {
            let at = await_control(harness, rest);
            harness.hover_at(at);
        }
        "over" => harness.hover_at(pair(rest, ' ').to_pos2()),
        "leave" => harness.remove_cursor(),
        "key" => {
            let (key, modifiers) = shot::key(rest).expect("a key");
            harness.key_press_modifiers(modifiers, key);
        }
        "pad" => play_pad(harness, rest, |_| {}),
        "type" => harness.event(egui::Event::Text(rest.to_string())),
        "drop" => {
            for path in rest.split(" | ") {
                let file = Arc::new(Dropped(PathBuf::from(path)));
                harness.input_mut().dropped_files.push(file);
            }
        }
        "scroll" => harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -rest.parse::<f32>().expect("a number")),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }),
        "size" => {
            harness.set_size(pair(rest, 'x'));
        }
        "wait" => {
            let seconds = rest.parse().expect("seconds");
            run_for(harness, Duration::from_secs_f32(seconds));
            return;
        }
        "see" | "gone" => {
            let done = |harness: &Harness<'_, App>| {
                let mut all = labels(harness).into_iter();
                all.any(|(label, ..)| label.contains(rest)) == (step == "see")
            };
            wait_until(harness, done);
            assert!(done(harness), "{line}: {:#?}", labels(harness));
            return;
        }
        "sh" => run_shell(rest),
        "reopen" => {
            eframe::App::on_exit(harness.state_mut());
            run_shell(rest);
            *harness = open();
            return;
        }
        "start" => {
            let App::Ready(ready) = harness.state() else {
                panic!("the launcher did not open");
            };
            let (root, start) = (ready.paths.root.clone(), start_with(rest));
            let later = std::thread::spawn(move || running::begin(&root, &start, true));
            wait_until(harness, |_| later.is_finished());
            let begun = later.join().expect("the later start ends");
            assert!(matches!(begun, Begin::HandedOver), "{line}");
        }
        "tree" => {
            for (label, at, clicks) in labels(harness) {
                let mark = if clicks { "*" } else { " " };
                eprintln!("{mark} {:>4.0} {:>4.0}  {label}", at.x, at.y);
            }
            return;
        }
        _ => panic!("{step} is not a step"),
    }
    run_for(harness, SETTLE);
    nav::tests::reads_from_the_left(&harness.ctx);
}

#[test]
#[ignore = "needs KJK_LAUNCHER_STEPS, see the top of this file"]
fn plays_a_script() {
    let script = std::env::var("KJK_LAUNCHER_STEPS").expect("KJK_LAUNCHER_STEPS names a script");
    let script = std::fs::read_to_string(script).expect("the script can be read");
    let pictures = std::env::var_os("KJK_LAUNCHER_PICTURES").expect("a folder for the pictures");
    let pictures = PathBuf::from(pictures);
    let mut harness = open();
    for line in script.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        play(&mut harness, line, &pictures);
    }
}
