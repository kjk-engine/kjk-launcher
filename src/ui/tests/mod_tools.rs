//! `Try` for the mods on Create.

use super::controller::focus_on;
use super::create::{every_kind, mine, opened};
use super::create_focus::RIGHT;
use super::*;
use serde_json::Value;

/// A mod of KOTOR that is in no profile.
fn rules(id: &str, name: &str) -> Value {
    mine(id, name, K1, &[])
}

/// Create with two mods. `mode` says how a trial goes.
pub(super) fn two_mods(name: &str, mode: &str) -> Window {
    let mods = vec![rules("one", "First Mod"), rules("two", "Second Mod")];
    let mut window = Window::trying(name, mods, mode);
    window.wait_until("the report of kjk", |window| {
        window.ready().game_there(Game::K1).is_some()
    });
    window
}

/// The words of the notice, or nothing without one.
fn notice(window: &mut Window) -> String {
    match &window.ready().notice {
        Some(Notice::Failed(said)) => said.words.clone(),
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
    /// Create with rows for `mods`. `mode` says how a trial goes.
    fn trying(name: &str, mods: Vec<Value>, mode: &str) -> Window {
        let mut window = Window::open(name, "ok", |_| {});
        window.trials_go(mode);
        window.list_mods(mods);
        window.ready().open_tab(Tab::Create);
        window.wait_for_my_mods();
        window
    }

    /// Lets every trial go as in `mode` from now on.
    fn trials_go(&self, mode: &str) {
        fs::write(self.dir.join("try"), mode).unwrap();
    }

    /// The command lines of the trials so far.
    pub(super) fn trials(&self) -> Vec<String> {
        let lines = fs::read_to_string(self.dir.join("trials")).unwrap_or_default();
        lines.lines().map(String::from).collect()
    }

    /// The number of the game of a trial that hangs.
    pub(super) fn game_of_trial(&mut self) -> String {
        let file = self.dir.join("try.pid");
        self.wait_until("a trial that hangs", |_| file.exists());
        fs::read_to_string(&file).unwrap().trim().to_string()
    }

    /// Ends the game of a trial that waits.
    fn end_trial(&self) {
        fs::write(self.dir.join("try.go"), "").unwrap();
    }
}

#[test]
fn try_starts_the_mod_like_play_and_the_launcher_stays_open() {
    let mut window = two_mods("try", "wait");
    window.ready().config.skip_splash = true;
    let about = window.about("First Mod");
    window.click("Try");
    window.wait_for("Playing");
    window.wait_until("the game", |window| !window.trials().is_empty());
    let folder = window.folder("one");
    let line = format!(
        "mod try --window --json --actor You -- {}",
        folder.display()
    );
    assert_eq!(window.trials(), [line]);
    let env = fs::read_to_string(window.dir.join("try.env")).unwrap();
    assert!(env.contains("KJK_NO_SPLASH=1"), "{env}");
    assert_eq!(window.about("First Mod"), format!("{about} · Playing"));
    for name in ["First Mod", "Second Mod"] {
        assert!(!window.works(name, "Try"), "{name}");
    }
    window.ready().open_tab(Tab::Mods);
    window.wait_for("Running");

    window.ready().open_tab(Tab::Create);
    window.settle();
    window.end_trial();
    window.wait_until("the end", |window| !window.shows("Playing"));
    assert!(window.works("First Mod", "Try") && window.works("Second Mod", "Try"));
    assert_eq!(notice(&mut window), "");
}

#[test]
fn the_focus_goes_to_the_row_when_its_button_stops_working() {
    let mut window = two_mods("tools-focus", "wait");
    window.ready().couch = true;
    window.settle();
    focus_on(&mut window, "Second Mod");
    window.pad(RIGHT);
    let there = ("Try".to_string(), "Second Mod".to_string());
    assert_eq!(window.focused(), there);
    window.pad(PadAction::Confirm);
    assert!(!window.works("Second Mod", "Try"));
    assert_eq!(window.focused().0, "Second Mod");
    window.end_trial();
    window.wait_until("the end", |window| window.works("Second Mod", "Try"));
    assert_eq!(window.focused().0, "Second Mod");
}

#[test]
fn the_focus_goes_to_the_row_after_the_menu_of_its_button() {
    at_once(&[true, false], |couch| {
        let mut window = two_mods(&format!("tools-menu-{couch}"), "wait");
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
        let mut window = two_mods(&format!("try-{mode}"), mode);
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
        window.trials_go("wait");
        window.click("Try @2");
        window.wait_for("Playing");
        assert_eq!(notice(&mut window), "", "{mode}");
        window.end_trial();
        window.wait_until("the end", |window| !window.ready().game_running());
    }
}

#[test]
fn try_does_not_work_where_kjk_cannot_start_the_mod() {
    let mut mods = every_kind();
    mods.push(rules("one", "First Mod"));
    let mut window = Window::trying("try-where", mods, "ok");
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
    for (name, why) in [
        ("First Mod", ""),
        // kjk cannot find KOTOR II here.
        (
            "Faster Force",
            "Choose the KOTOR II folder in Settings → Games first.",
        ),
        (
            "Duel Hall",
            "You can try only mods for KOTOR and KOTOR II here.",
        ),
        ("broken-one", "kjk cannot read this mod."),
    ] {
        assert_eq!(cannot(&mut window, name), why, "{name}");
        assert!(window.offers(name, "Open folder"), "{name}");
    }
    let button = find(&window.harness, "Try @3");
    window.harness.hover_at(button);
    window.wait_for("Choose the KOTOR II folder in Settings → Games first.");
    window.harness.hover_at(egui::Pos2::ZERO);

    window.start_job();
    window.settle();
    let why = "Wait until the launcher finishes its current task.";
    assert_eq!(cannot(&mut window, "First Mod"), why);
    window.ready().job = None;
    window.ready().kjk_running = true;
    window.settle();
    assert_eq!(cannot(&mut window, "First Mod"), "kjk is already running.");
}

#[test]
fn the_game_of_a_trial_goes_on_after_the_launcher() {
    let mut window = two_mods("close", "hang");
    window.click("Try");
    let game = window.game_of_trial();
    // The window goes on during the trial.
    window.click("KOTOR II");
    assert!(window.shows("You have no mods for KOTOR II here yet."));
    window.ready().leave();
    window.settle();
    assert!(runs(&game), "the player still plays");
    let kill = std::process::Command::new("kill").arg(&game).status();
    assert!(kill.unwrap().success());
}
