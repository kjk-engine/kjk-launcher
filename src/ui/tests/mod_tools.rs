//! `Try` and `Pack` on the cards of Create.

use super::controller::{focus_on, DOWN};
use super::create::{every_kind, mine, opened};
use super::create_focus::{LEFT, RIGHT};
use super::pictures::runs;
use super::*;
use serde_json::Value;

/// A mod of KOTOR that has no picture and gets none.
fn rules(id: &str, name: &str) -> Value {
    let mut one = mine(id, name, "Claude", K1, &[]);
    one["template"] = serde_json::json!("rules");
    one
}

/// Create with two mods. `modes` says how the commands of kjk act.
fn two_mods(name: &str, modes: &[(&str, &str)]) -> Window {
    let mods = vec![rules("one", "First Mod"), rules("two", "Second Mod")];
    let mut window = Window::making(name, mods, modes);
    window.wait_until("the report of kjk", |window| {
        window.ready().game_there(Game::K1).is_some()
    });
    window
}

/// The end of the description of a card whose mod kjk packs. A link to a guide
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

impl Window {
    /// Lets the command `kjk mod <command>` that waits go on.
    fn go(&self, command: &str) {
        fs::write(self.dir.join(format!("{command}.go")), "").unwrap();
    }

    fn command_line(&self, command: &str, id: &str, more: &str) -> String {
        let folder = self.folder(id);
        format!(
            "mod {command} {} {more}--json --actor You",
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
        assert!(window.works(name, "Pack"), "{name}");
    }
    window.ready().open_tab(Tab::Mods);
    window.wait_for("Running");

    window.ready().open_tab(Tab::Create);
    window.settle();
    let asked = window.ready().create.asked();
    window.go("try");
    window.wait_until("the end", |window| !window.shows("Playing"));
    // The trial can have made a picture, so the launcher asks at once.
    assert!(window.ready().create.due || window.ready().create.asked() != asked);
    assert!(window.works("First Mod", "Try") && window.works("Second Mod", "Try"));
    assert_eq!(notice(&mut window), "");
}

#[test]
fn the_focus_goes_to_the_card_when_its_button_stops_working() {
    let mut window = two_mods("tools-focus", &[("pack", "wait"), ("try", "wait")]);
    window.ready().couch = true;
    window.settle();
    for (button, way, command) in [
        ("Pack", [DOWN, RIGHT], "pack"),
        ("Try", [DOWN, LEFT], "try"),
    ] {
        window.ready().nav.reset_column();
        focus_on(&mut window, "Second Mod");
        for press in way {
            window.pad(press);
        }
        let there = (button.to_string(), "Second Mod".to_string());
        assert_eq!(window.focused(), there);
        window.pad(PadAction::Confirm);
        assert!(!window.works("Second Mod", button));
        assert_eq!(window.focused().0, "Second Mod", "{button}");
        window.go(command);
        window.wait_until("the end", |window| window.works("Second Mod", button));
        assert_eq!(window.focused().0, "Second Mod", "{button}");
    }
}

#[test]
fn play_and_try_never_start_two_games() {
    let mut window = two_mods("try-and-play", &[("try", "wait")]);
    fs::write(window.dir.join("every_game"), "").unwrap();
    window.ready().games = Games::Stale;
    let ready = |window: &mut Window| window.ready().game_there(Game::Tsl) == Some(true);
    window.wait_until("every game", ready);
    // How many controls with these words work.
    let working = |window: &mut Window, tab: Tab, words: &str| {
        window.ready().open_tab(tab);
        window.settle();
        let nodes = (window.harness).query_all(egui_kittest::kittest::by().recursive(true));
        let nodes = nodes.map(|node| node.accesskit_node());
        let named = nodes.filter(|node| node.label().as_deref() == Some(words));
        let click = egui::accesskit::Action::Click;
        named
            .filter(|node| !node.is_disabled() && node.data().supports_action(click))
            .count()
    };
    // The tab has the name Play too.
    assert_eq!(working(&mut window, Tab::Play, "Play"), 2);
    assert_eq!(working(&mut window, Tab::Mods, "Play KOTOR"), 1);
    window.ready().open_tab(Tab::Create);
    window.settle();
    window.click("Try");
    assert_eq!(working(&mut window, Tab::Play, "Play"), 1);
    for (tab, words) in [
        (Tab::Play, "Running"),
        (Tab::Mods, "Running"),
        (Tab::Mods, "Play KOTOR"),
    ] {
        assert_eq!(working(&mut window, tab, words), 0, "{words}");
    }
    window.go("try");
    window.wait_until("the end", |window| !window.ready().game_running());
    window.ready().open_tab(Tab::Create);
    // The game that Play started counts for `Try` too.
    let (_game, playing) = mpsc::channel();
    window.ready().playing = Some(playing);
    window.settle();
    assert!(!window.works("First Mod", "Try"));
}

#[test]
fn a_trial_ends_the_picture_that_kjk_makes() {
    let mods = vec![mine("saber-one", "Red Saber", "Claude", K1, &[])];
    let modes = [("preview", "hang"), ("try", "wait")];
    let mut window = Window::making("try-preview", mods, &modes);
    let pid = window.started_by("preview");
    let ctx = window.harness.ctx.clone();
    let one = window.ready().create.mods().unwrap()[0].clone();
    window.ready().try_mod(&ctx, &one);
    assert!(window.ready().game_running());
    assert!(!runs(&pid), "both use the graphics card");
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
        assert_eq!(window.works(name, "Pack"), packs, "{name}");
        assert!(window.works(name, "Open folder"), "{name}");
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
    window.click("Pack @2");
    window.wait_for(PACKING);
    assert!(window.about("Second Mod").ends_with(PACKING));
    // One pack runs at a time, and the player can go on with the rest.
    assert!(!window.works("First Mod", "Pack") && !window.works("Second Mod", "Pack"));
    assert!(window.works("Second Mod", "Try"));
    window.go("pack");
    let file = format!("{}-0.1.0.kjkmod", window.folder("two").display());
    window.wait_for(&format!("Packed \"Second Mod\". The file is {file}."));
    let line = window.command_line("pack", "two", "");
    assert_eq!(window.commands("pack"), [line]);
    window.click("Show file");
    assert_eq!(opened(window.folder("two").parent().unwrap()), 1);
    assert!(!window.shows(PACKING) && window.works("First Mod", "Pack"));
}

#[test]
fn a_failed_pack_names_the_file_and_the_line() {
    let mut window = two_mods("pack-mistake", &[("pack", "mistake")]);
    window.click("Pack");
    window.wait_for(
        "kjk could not pack \"First Mod\". Line 92 of models/w_1.kjkmdl.toml has a mistake (unclosed array, expected `]`).",
    );
    assert!(!window.shows("Show file"));
}

#[test]
fn closing_the_launcher_ends_a_pack_but_not_a_game() {
    let modes = [("pack", "hang"), ("try", "hang")];
    let mut window = two_mods("close", &modes);
    window.click("Pack");
    let pack = window.started_by("pack");
    window.click("Try");
    let game = window.started_by("try");
    // The window goes on while both commands hang.
    window.click("KOTOR II");
    assert!(window.shows("You have no mods for KOTOR II here yet."));
    window.ready().leave();
    assert!(!runs(&pack), "the pack stays behind");
    assert!(runs(&game), "the player still plays");
    let kill = std::process::Command::new("kill").arg(&game).status();
    assert!(kill.unwrap().success());
}
