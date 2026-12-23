//! `Try` and `Pack` for the mods on Create.

use super::controller::focus_on;
use super::create::{every_kind, mine, opened};
use super::create_focus::RIGHT;
use super::*;
use serde_json::Value;

/// A mod of KOTOR that is in no profile.
fn rules(id: &str, name: &str) -> Value {
    mine(id, name, "Claude", K1, &[])
}

/// Create with two mods. `modes` says how the commands of kjk act.
pub(super) fn two_mods(name: &str, modes: &[(&str, &str)]) -> Window {
    let mods = vec![rules("one", "First Mod"), rules("two", "Second Mod")];
    let mut window = Window::making(name, mods, modes);
    window.wait_until("the report of kjk", |window| {
        window.ready().game_there(Game::K1).is_some()
    });
    window
}

/// The end of the description of a row whose mod kjk packs. A link to a guide
/// has the word too.
const PACKING: &str = " · Packing";

/// The words of the notice, or nothing without one.
fn notice(window: &mut Window) -> String {
    match &window.ready().notice {
        Some(Notice::Tool(said)) => said.words.clone(),
        Some(_) => "another notice".into(),
        None => String::new(),
    }
}

/// Whether the program with this number runs.
pub(super) fn runs(pid: &str) -> bool {
    let ps = std::process::Command::new("ps").args(["-p", pid]).output();
    ps.unwrap().status.success()
}

impl Window {
    /// Create with rows for `mods`. `modes` says how the commands of kjk act.
    fn making(name: &str, mods: Vec<Value>, modes: &[(&str, &str)]) -> Window {
        let mut window = Window::open(name, "ok", |_| {});
        for (command, mode) in modes {
            window.acts(command, mode);
        }
        window.list_mods(mods);
        window.ready().open_tab(Tab::Create);
        window.wait_for_my_mods();
        window
    }

    /// Lets the command `kjk mod <command>` act as in `mode` from now on.
    pub(super) fn acts(&self, command: &str, mode: &str) {
        fs::write(self.dir.join(command), mode).unwrap();
    }

    /// The command lines of `kjk mod <command>` so far.
    pub(super) fn commands(&self, command: &str) -> Vec<String> {
        let lines = fs::read_to_string(self.dir.join("commands")).unwrap_or_default();
        let start = format!("mod {command} ");
        (lines.lines().filter(|line| line.starts_with(&start)))
            .map(String::from)
            .collect()
    }

    /// The number of the program that a hanging `kjk mod <command>` started.
    pub(super) fn started_by(&mut self, command: &str) -> String {
        let file = self.dir.join(format!("{command}.pid"));
        self.wait_until("a command that hangs", |_| file.exists());
        let pid = fs::read_to_string(&file).unwrap();
        fs::remove_file(file).unwrap();
        pid.trim().to_string()
    }

    /// Lets the command `kjk mod <command>` that waits go on.
    fn go(&self, command: &str) {
        fs::write(self.dir.join(format!("{command}.go")), "").unwrap();
    }

    pub(super) fn command_line(&self, command: &str, id: &str, more: &str) -> String {
        let folder = self.folder(id);
        format!(
            "mod {command} {more}--json --actor You -- {}",
            folder.display()
        )
    }
}

#[test]
fn try_starts_the_mod_like_play_and_the_launcher_stays_open() {
    let mut window = two_mods("try", &[("try", "wait")]);
    window.ready().config.skip_splash = true;
    let about = window.about("First Mod");
    window.click("Try");
    window.wait_for("Playing");
    let line = window.command_line("try", "one", "--window ");
    window.wait_until("the game", |window| !window.commands("try").is_empty());
    assert_eq!(window.commands("try"), [line]);
    let env = fs::read_to_string(window.dir.join("try.env")).unwrap();
    assert!(env.contains("KJK_NO_SPLASH=1"), "{env}");
    assert_eq!(window.about("First Mod"), format!("{about} · Playing"));
    for name in ["First Mod", "Second Mod"] {
        assert!(!window.works(name, "Try"), "{name}");
        assert!(window.offers(name, "Pack"), "{name}");
    }
    window.ready().open_tab(Tab::Mods);
    window.wait_for("Running");

    window.ready().open_tab(Tab::Create);
    window.settle();
    window.go("try");
    window.wait_until("the end", |window| !window.shows("Playing"));
    assert!(window.works("First Mod", "Try") && window.works("Second Mod", "Try"));
    assert_eq!(notice(&mut window), "");
}

#[test]
fn the_focus_goes_to_the_row_when_its_button_stops_working() {
    let mut window = two_mods("tools-focus", &[("try", "wait")]);
    window.ready().couch = true;
    window.settle();
    focus_on(&mut window, "Second Mod");
    window.pad(RIGHT);
    let there = ("Try".to_string(), "Second Mod".to_string());
    assert_eq!(window.focused(), there);
    window.pad(PadAction::Confirm);
    assert!(!window.works("Second Mod", "Try"));
    assert_eq!(window.focused().0, "Second Mod");
    window.go("try");
    window.wait_until("the end", |window| window.works("Second Mod", "Try"));
    assert_eq!(window.focused().0, "Second Mod");
}

#[test]
fn the_focus_goes_to_the_row_after_the_menu_of_its_button() {
    at_once(&[true, false], |couch| {
        let mut window = two_mods(&format!("tools-menu-{couch}"), &[("try", "wait")]);
        window.ready().couch = *couch;
        window.settle();
        focus_on(&mut window, "Try @2");
        let there = ("Try".to_string(), "Second Mod".to_string());
        assert_eq!(window.focused(), there);
        // X on a controller opens the menu of the button.
        window.pad(PadAction::Keyboard);
        window.ready().input_mode = InputMode::Pointer;
        assert!(window.ready().create.menu.is_some());
        focus_on(&mut window, "Try @3");
        window.key(egui::Key::Enter);
        assert!(!window.works("Second Mod", "Try"), "{couch}");
        assert_eq!(window.focused().0, "Second Mod", "{couch}");
    });
}

#[test]
fn a_failed_trial_says_why_in_the_words_of_the_player() {
    for (mode, why, log) in [
        (
            "mistake",
            "Line 2 of rules/bad.toml has a mistake (string values must be quoted).",
            false,
        ),
        (
            "crash",
            "The game ended with an error (exit status: 101).",
            true,
        ),
        ("words", "kjk ended without an answer.", false),
    ] {
        let mut window = two_mods(&format!("try-{mode}"), &[("try", mode)]);
        window.click("Try");
        let words = format!("Trying \"First Mod\" did not work. {why}");
        window.wait_for(&words);
        assert_eq!(window.shows("Open log folder"), log, "{mode}");
        if log {
            window.click("Open log folder");
            let folder = window.dir.join("kjk/mods/trials/1700000000000000-one");
            assert_eq!(opened(&folder), 1);
        }
        // The next trial starts without the old words.
        window.acts("try", "wait");
        window.click("Try @2");
        window.wait_for("Playing");
        assert_eq!(notice(&mut window), "", "{mode}");
        window.go("try");
        window.wait_until("the end", |window| !window.ready().game_running());
    }
}

#[test]
fn try_and_pack_do_not_work_where_they_cannot() {
    let mut mods = every_kind();
    mods.push(rules("one", "First Mod"));
    let mut window = Window::making("try-where", mods, &[]);
    window.wait_until("the report of kjk", |window| {
        window.ready().game_there(Game::K1).is_some()
    });
    window.settle();
    let cannot = |window: &mut Window, name: &str| {
        let mods = window.ready().create.mods().unwrap();
        let one = mods.iter().find(|one| one.name() == name).unwrap();
        let why = window.ready().cannot_try(one);
        assert_eq!(window.works(name, "Try"), why.is_none(), "{name}");
        assert_eq!(window.offers(name, "Try"), why.is_none(), "{name}");
        why.unwrap_or_default()
    };
    for (name, why, packs) in [
        ("First Mod", "", true),
        // kjk cannot find KOTOR II here.
        (
            "Faster Force",
            "Choose the KOTOR II folder on Play first.",
            true,
        ),
        (
            "Duel Hall",
            "You can try only mods for KOTOR and KOTOR II here.",
            true,
        ),
        ("broken-one", "kjk cannot read this mod.", false),
    ] {
        assert_eq!(cannot(&mut window, name), why, "{name}");
        assert_eq!(window.offers(name, "Pack"), packs, "{name}");
        assert!(window.offers(name, "Open folder"), "{name}");
    }
    let button = find(&window.harness, "Try @3");
    window.harness.hover_at(button);
    window.wait_for("Choose the KOTOR II folder on Play first.");
    window.harness.hover_at(egui::Pos2::ZERO);

    window.start_job();
    window.settle();
    let why = "Wait until the launcher finished its work.";
    assert_eq!(cannot(&mut window, "First Mod"), why);
    window.ready().job = None;
    window.ready().kjk_running = true;
    window.settle();
    assert_eq!(cannot(&mut window, "First Mod"), "kjk is already running.");
}

#[test]
fn pack_says_where_the_file_is() {
    let mut window = two_mods("pack", &[("pack", "wait")]);
    window.pick("Second Mod", "Pack");
    window.wait_for(PACKING);
    assert!(window.about("Second Mod").ends_with(PACKING));
    // One pack runs at a time, and the player can go on with the rest.
    assert!(!window.offers("First Mod", "Pack") && !window.offers("Second Mod", "Pack"));
    assert!(window.works("Second Mod", "Try"));
    window.go("pack");
    let file = format!("{}-0.1.0.kjkmod", window.folder("two").display());
    window.wait_for(&format!("Packed \"Second Mod\". The file is {file}."));
    let line = window.command_line("pack", "two", "");
    assert_eq!(window.commands("pack"), [line]);
    window.click("Show file");
    assert_eq!(opened(window.folder("two").parent().unwrap()), 1);
    assert!(!window.shows(PACKING) && window.offers("First Mod", "Pack"));
}

#[test]
fn a_failed_pack_names_the_file_and_the_line() {
    let mut window = two_mods("pack-mistake", &[("pack", "mistake")]);
    window.pick("First Mod", "Pack");
    window.wait_for(
        "kjk could not pack \"First Mod\". Line 92 of models/w_1.kjkmdl.toml has a mistake (unclosed array, expected `]`).",
    );
    assert!(!window.shows("Show file"));
}

#[test]
fn closing_the_launcher_ends_a_pack_but_not_a_game() {
    let modes = [("pack", "hang"), ("try", "hang")];
    let mut window = two_mods("close", &modes);
    window.pick("First Mod", "Pack");
    let pack = window.started_by("pack");
    window.click("Try");
    let game = window.started_by("try");
    // The window goes on while both commands hang.
    window.click("KOTOR II");
    assert!(window.shows("You have no mods for KOTOR II here yet."));
    window.ready().leave();
    window.wait_until("the end of the pack", |_| !runs(&pack));
    assert!(runs(&game), "the player still plays");
    let kill = std::process::Command::new("kill").arg(&game).status();
    assert!(kill.unwrap().success());
}
