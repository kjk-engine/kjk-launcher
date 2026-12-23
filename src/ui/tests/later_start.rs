//! The start options `--mods`, `--game` and `--profile`, a second start while
//! the launcher runs, and Mods with a profile that is not the active one.

use super::controller::{couch, reachable};
use super::*;
use crate::running::tests::{opened, second};
use crate::studio_run::tests::stand_in;
use egui::ViewportCommand;

const DEFAULT: &str = "default-k1";
/// The line under the header while Mods shows the profile Default of KOTOR.
const LINE: &str = r#"You see the profile "Default". KOTOR uses "Restored and fixed"."#;
const USE: &str = "Make it active";
const LEAVE: &str = "Show the active one";
const PROFILE_USE: &str = r#""cmd":"profile_use""#;

fn asks(game: Option<&str>, profile: Option<&str>) -> ShowMods {
    ShowMods {
        game: game.map(String::from),
        profile: profile.map(String::from),
    }
}

fn mods(game: Option<&str>, profile: Option<&str>) -> Start {
    Start {
        mods: Some(asks(game, profile)),
        ..Start::default()
    }
}

/// The launcher, started with `start`. The player last saw the mods of `game`.
fn started(name: &str, start: Start, game: &str) -> Window {
    Window::start(name, "ok", start, |config| {
        config.mods_game = Some(game.to_string());
        config.override_answered = [K1, TSL].map(String::from).into();
    })
}

/// Mods with the profile Default of KOTOR, which is not the active one.
fn open_default(name: &str) -> Window {
    let mut window = started(name, mods(None, Some(DEFAULT)), TSL);
    window.wait_for("Red Saber");
    window
}

impl Window {
    /// Lets later starts find this launcher.
    fn listens(&mut self) {
        let running = opened(&self.dir.join("launcher"));
        let ctx = self.harness.ctx.clone();
        self.ready().listen(&ctx, Some(running));
        self.settle();
    }

    /// Starts the launcher once more with `start`, and returns whether this
    /// one took it, with all that its window asked of the system until then.
    fn later(&mut self, start: &Start) -> (bool, Vec<ViewportCommand>) {
        let (root, start) = (self.dir.join("launcher"), start.clone());
        let later = std::thread::spawn(move || second(&root, &start).0);
        let mut asked = Vec::new();
        while !later.is_finished() {
            asked.extend(self.frame());
        }
        (later.join().unwrap(), asked)
    }

    /// Draws one frame, and returns what the window asked of the system.
    fn frame(&mut self) -> Vec<ViewportCommand> {
        run_for(&mut self.harness, Duration::from_millis(1));
        let output = &self.harness.output().viewport_output;
        output[&egui::ViewportId::ROOT].commands.clone()
    }

    /// The game and the profile whose list is on screen.
    fn listed(&mut self) -> Option<(String, String)> {
        let listing = self.ready().service.view().listing.clone()?;
        Some((listing.game.clone(), listing.profile.clone()))
    }
}

/// What a start asks for, the game that Mods showed last, and the game and
/// the profile that it shows then.
struct Case {
    game: Option<&'static str>,
    profile: Option<&'static str>,
    last: &'static str,
    shows: (&'static str, &'static str),
}

const fn case(
    game: Option<&'static str>,
    profile: Option<&'static str>,
    last: &'static str,
    shows: (&'static str, &'static str),
) -> Case {
    Case {
        game,
        profile,
        last,
        shows,
    }
}

const ACTIVE: (&str, &str) = (K1, "restored");
const ACTIVE_TSL: (&str, &str) = (TSL, "default-tsl");
const CASES: [Case; 10] = [
    case(None, None, TSL, ACTIVE_TSL),
    case(Some(K1), None, TSL, ACTIVE),
    case(Some(TSL), None, K1, ACTIVE_TSL),
    case(Some(K1), Some(DEFAULT), TSL, (K1, DEFAULT)),
    // The profile alone says which game it is for.
    case(None, Some(DEFAULT), TSL, (K1, DEFAULT)),
    case(None, Some("restored"), TSL, ACTIVE),
    // These profiles do not exist, or are not for the game that is named.
    case(None, Some("gone"), TSL, ACTIVE_TSL),
    case(Some(K1), Some("gone"), TSL, ACTIVE),
    case(Some(TSL), Some(DEFAULT), K1, ACTIVE_TSL),
    // This is no game with mods.
    case(Some("ja"), None, K1, ACTIVE),
];

#[test]
fn a_start_with_mods_shows_the_game_and_the_profile_and_changes_neither() {
    let numbered: Vec<_> = CASES.iter().enumerate().collect();
    at_once(&numbered, |(number, case)| {
        let start = mods(case.game, case.profile);
        for later in [false, true] {
            let name = format!("start-mods-{number}-{later}");
            let mut window = if later {
                let mut window = started(&name, Start::default(), case.last);
                window.wait_for("Game setup");
                window.ready().open_tab(Tab::Play);
                window.listens();
                assert!(window.later(&start).0, "{number}");
                window
            } else {
                started(&name, start.clone(), case.last)
            };
            assert!(window.ready().tab == Tab::Mods, "{number}");
            let (game, profile) = case.shows;
            let shows = Some((game.to_string(), profile.to_string()));
            window.wait_until("the list", |window| window.listed() == shows);
            window.wait_until("the profile", |window| window.ready().mods.asked.is_none());
            window.settle();
            assert_eq!(window.listed(), shows, "{number}");
            assert_eq!(window.shows(LINE), profile == DEFAULT, "{number}");
            window.never_sent(PROFILE_USE);
        }
    });
}

#[test]
fn a_profile_that_is_new_shows_after_the_launcher_asked_again() {
    let mut window = started("start-new", Start::default(), K1);
    window.wait_for("Game setup");
    let asked = |window: &Window| window.log().matches(r#""op":"profiles""#).count();
    let before = asked(&window);
    // The answer with the new profile is still on its way.
    window.hold_back(Some(r#""op":"profiles""#));
    window.ready().ask_for_mods(asks(None, Some("new")));
    run_for(&mut window.harness, QUIET);
    assert!(window.ready().mods.asked.is_some());
    window.hold_back(None);
    window.wait_until("no new profile", |window| {
        window.ready().mods.asked.is_none()
    });
    assert!(asked(&window) > before);
    // A player who went to another tab stays there.
    window.ready().ask_for_mods(asks(None, Some(DEFAULT)));
    window.ready().open_tab(Tab::Play);
    window.settle();
    window.ready().open_tab(Tab::Mods);
    run_for(&mut window.harness, QUIET);
    assert!(!window.shows(LINE));
}

#[test]
fn changes_go_to_the_profile_on_screen() {
    let mut window = open_default("opened-edits");
    let mine = |rest: &str| format!(r#""profile":"{DEFAULT}"{rest}"#);
    // The full check is about this profile too.
    window.sent(&format!(r#""op":"check",{}"#, mine("")));
    window.click("Red Saber");
    window.key(egui::Key::Space);
    window.answered();
    let log = window.log();
    let change = (log.lines())
        .find(|line| line.contains(r#""cmd":"disable""#))
        .unwrap_or_else(|| panic!("{log}"));
    assert!(change.contains(&mine("")), "{change}");

    // The mod goes to the end of this profile's list.
    let file = window.dir.join("new-mod.zip");
    fs::write(&file, "").unwrap();
    window.ready().add_files(vec![file]);
    window.wait_for(r#"Load position in "Default""#);
    window.click("Add mod");
    window.sent(ADD);
    let log = window.log();
    let adds = log.lines().filter(|line| line.contains(ADD));
    for add in adds {
        assert!(add.contains(&mine("")), "{add}");
    }
    assert!(!window.log().contains(PROFILE_USE));
}

#[test]
fn the_line_makes_the_profile_active_or_goes_back() {
    let active = |window: &mut Window| {
        let view = window.ready().service.view();
        view.active(K1).map(String::from)
    };
    // The buttons of the line, and the same profiles in the menu.
    type Way = (&'static str, bool);
    let ways: [Way; 4] = [
        (USE, false),
        (LEAVE, false),
        // The first one is the button of the menu.
        ("Default @2", true),
        ("Restored and fixed", true),
    ];
    for (number, (words, menu)) in ways.into_iter().enumerate() {
        let mut window = open_default(&format!("opened-line-{number}"));
        assert!(window.shows(LINE));
        if menu {
            controller::pick_in_profile_menu(&mut window, words);
        } else {
            window.click(words);
        }
        let uses = ![LEAVE, "Restored and fixed"].contains(&words);
        window.wait_until("the line goes", |window| {
            !window.shows("You see the profile")
        });
        window.answered();
        let shown = if uses { DEFAULT } else { "restored" };
        window.wait_until(words, |window| {
            window.listed() == Some((K1.into(), shown.into()))
        });
        assert_eq!(active(&mut window).as_deref(), Some(shown), "{words}");
        let sent = window.log().matches(PROFILE_USE).count();
        assert_eq!(sent, usize::from(uses), "{words}");
    }
}

#[test]
fn play_names_the_active_profile_while_mods_shows_another_one() {
    let mut window = Window::with_games("opened-play", &[]);
    window.ready().ask_for_mods(asks(None, Some(DEFAULT)));
    window.wait_for("Red Saber");
    for with in [r#" with the profile "Restored and fixed""#, ""] {
        let play = find(&window.harness, "Play KOTOR");
        window.harness.hover_at(play);
        window.wait_for(&format!("Starts KOTOR{with} and keeps the launcher open."));
        if !with.is_empty() {
            window.click(LEAVE);
        }
    }
}

#[test]
fn other_ways_to_mods_show_the_active_profile() {
    let mut window = open_default("opened-other");
    window.click("KOTOR II");
    window.wait_for("Dueling Hilts");
    assert!(!window.shows("You see the profile"));
    window.click("KOTOR");
    window.wait_for("Robes");
    assert!(!window.shows("You see the profile"));
}

#[test]
fn a_controller_reaches_the_buttons_of_the_line_in_the_smallest_window() {
    let mut window = couch("opened-couch");
    window.ready().ask_for_mods(asks(None, Some(DEFAULT)));
    window.wait_for("Red Saber");
    for size in [theme::WINDOW, [800.0, 520.0]] {
        window.harness.set_size(size.into());
        window.settle();
        let mut reach = reachable(&mut window);
        reach.retain(|label| [USE, LEAVE].contains(&label.as_str()));
        assert_eq!(reach, [LEAVE, USE], "{size:?}");
    }
    controller::focus_on(&mut window, LEAVE);
    window.pad(PadAction::Confirm);
    window.wait_for("Robes");
    // Another program makes the profile on screen the active one. The line
    // goes, and the controls below it keep the focus.
    window.ready().ask_for_mods(asks(None, Some(DEFAULT)));
    window.wait_for("Red Saber");
    controller::focus_on(&mut window, "Filter");
    let filter = window.focused();
    window.ready().service.use_profile(DEFAULT);
    window.wait_until("the line goes", |window| {
        !window.shows("You see the profile")
    });
    assert_eq!(window.focused().0, filter.0);
}

#[test]
fn a_later_start_brings_the_window_to_the_front() {
    let mut window = started("later-front", Start::default(), K1);
    window.wait_for("Game setup");
    window.ready().open_tab(Tab::Create);
    window.ready().args = vec!["--mute".into()];
    window.listens();
    let front = [ViewportCommand::Minimized(false), ViewportCommand::Focus];
    // The window has no focus, and the system does not let it have it.
    window.harness.input_mut().focused = false;
    let (taken, asked) = window.later(&Start::default());
    assert!(taken && asked.starts_with(&front), "{asked:?}");
    assert!(window.ready().tab == Tab::Create, "the tab stays");
    assert_eq!(window.ready().args, ["--mute"], "the arguments stay");
    let attention = ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational);
    let end = Instant::now() + PATIENCE;
    while !window.frame().contains(&attention) {
        assert!(Instant::now() < end, "the launcher asks for no attention");
    }
    run_for(&mut window.harness, QUIET);
    assert_eq!(window.frame(), []);
    // With the focus, it asks for no more.
    window.harness.input_mut().focused = true;
    assert!(window.later(&Start::default()).0);
    let since = Instant::now();
    while since.elapsed() < Duration::from_millis(1500) {
        assert!(!window.frame().contains(&attention));
    }
    // The arguments for kjk and Couch Mode go over too.
    let start = Start {
        pass: vec!["--skip-intro".into()],
        couch: Some(true),
        mods: None,
    };
    assert!(window.later(&start).0);
    window.settle();
    assert_eq!(window.ready().args, ["--skip-intro"]);
    assert!(window.ready().couch);
}

#[test]
fn a_launcher_that_leaves_takes_no_request() {
    let mut window = started("later-leaves", Start::default(), K1);
    window.wait_for("Game setup");
    window.listens();
    let file = window.dir.join("launcher/running.json");
    assert!(file.exists());
    window.ready().leave();
    assert!(!file.exists(), "a later start looks for no launcher");
    let (taken, _) = window.later(&mods(None, Some(DEFAULT)));
    assert!(!taken && window.ready().mods.asked.is_none());
}

#[test]
fn the_launcher_that_gets_the_focus_is_the_one_that_later_starts_find() {
    let mut window = started("later-focus", Start::default(), K1);
    window.wait_for("Game setup");
    window.harness.input_mut().focused = false;
    window.listens();
    // A second window opens beside this one, such as one from Steam.
    let root = window.dir.join("launcher");
    let Begin::Open(Some(_other)) = running::begin(&root, &Start::default(), false) else {
        panic!("no second launcher");
    };
    let file = |window: &Window| fs::read(window.dir.join("launcher/running.json")).unwrap();
    let of_other = file(&window);
    run_for(&mut window.harness, QUIET);
    assert_eq!(file(&window), of_other);
    window.harness.input_mut().focused = true;
    window.wait_until("the file", |window| file(window) != of_other);
    assert!(window.later(&Start::default()).0);
}

#[test]
fn the_file_in_the_folder_of_kjk_names_the_launcher_and_the_selected_studio() {
    let mut window = started("later-note", Start::default(), K1);
    window.wait_for("Game setup");
    // The file does not need a launcher that later starts can find.
    assert!(window.ready().running.is_none());
    let file = window.dir.join("kjk/launcher.json");
    let launcher = std::env::current_exe().unwrap();
    let says = |words: serde_json::Value| {
        let file = file.clone();
        move |_: &mut Window| {
            let text = fs::read(&file).unwrap_or_default();
            serde_json::from_slice::<serde_json::Value>(&text).is_ok_and(|said| said == words)
        }
    };
    let alone = says(serde_json::json!({ "path": launcher }));
    window.wait_until("the launcher", alone);
    let studio = stand_in(&window.dir, "exit 0");
    window.ready().refresh();
    let both = says(serde_json::json!({ "path": launcher, "studio": studio }));
    window.wait_until("kjk Studio", both);
}
