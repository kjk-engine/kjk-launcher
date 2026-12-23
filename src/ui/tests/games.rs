//! One game at a time: Play, Play KOTOR and Try, beside a game that the
//! launcher started and beside one that it did not start.

use super::mod_tools::two_mods;
use super::*;
use crate::helper::{
    tests::{goes, runs},
    Program,
};
use crate::launch::{tests::game_at, ALREADY_OPEN};
use crate::ui::games::Then;

/// The longest time that a click may keep the window from drawing.
const AT_ONCE: Duration = Duration::from_millis(400);

/// The buttons that start a game, with the tab that each one is on.
const STARTS: [(Tab, &str); 3] = [
    (Tab::Play, "Play"),
    (Tab::Mods, "Play KOTOR"),
    (Tab::Create, "Try"),
];

impl Window {
    /// Create with two mods, for a player who has every game.
    pub(super) fn with_games(name: &str, modes: &[(&str, &str)]) -> Window {
        let mut window = two_mods(name, modes);
        window.finds_every_game();
        window.wait_until("the first look at the programs", |window| {
            window.ready().watch.looked()
        });
        window
    }

    /// Lets kjk find every game from now on.
    pub(super) fn finds_every_game(&mut self) {
        fs::write(self.dir.join("every_game"), "").unwrap();
        self.ready().games = Games::Stale;
        self.wait_until("every game", |window| {
            window.ready().game_there(Game::Tsl) == Some(true)
        });
    }

    /// The places of the controls with these words on `tab`, from the top,
    /// and whether each one works. The tab Play has the name of a button.
    fn starts(&mut self, tab: Tab, words: &str) -> Vec<(egui::Pos2, bool)> {
        self.ready().open_tab(tab);
        self.settle();
        let nodes = (self.harness).query_all(egui_kittest::kittest::by().recursive(true));
        let named = nodes.filter(|node| {
            let node = node.accesskit_node();
            node.label().as_deref() == Some(words) && node.role() == egui::Role::Button
        });
        let found = named.map(|node| (node.rect().center(), !node.accesskit_node().is_disabled()));
        found.filter(|(at, _)| at.y > theme::TOP_BAR).collect()
    }

    /// Whether a button that starts a game works on each tab.
    fn startable(&mut self) -> [bool; 3] {
        STARTS.map(|(tab, words)| self.starts(tab, words).iter().any(|(_, works)| *works))
    }

    /// Clicks the first button that starts a game on `tab`.
    fn start_with(&mut self, tab: Tab, words: &str) {
        let at = self.starts(tab, words)[0].0;
        click(&mut self.harness, at, egui::PointerButton::Primary);
        self.harness.step();
    }

    /// Starts a game of the version 0.19.0, as another launcher does.
    fn game_from_elsewhere(&mut self) -> Program {
        game_at(&self.ready().paths.versions.join("v0.19.0"))
    }

    fn warned(&mut self) -> Option<String> {
        match &self.ready().notice {
            Some(Notice::Warn(words)) => Some(words.clone()),
            Some(Notice::Tool(said)) => Some(said.words.clone()),
            _ => None,
        }
    }
}

#[test]
fn one_way_to_start_a_game_stops_the_others() {
    at_once(&STARTS, |(tab, words)| {
        let name = format!("games-{}", tab.name());
        let mut window = Window::with_games(&name, &[("try", "wait")]);
        window.ready().config.keep_open_after_play = true;
        assert_eq!(window.startable(), [true; 3], "{name}");
        window.start_with(*tab, words);
        // The game did not start yet, and the player presses the next button.
        assert_eq!(window.startable(), [false; 3], "{name}");
        for tab in [Tab::Play, Tab::Mods] {
            window.ready().open_tab(tab);
            window.settle();
            assert!(window.shows("Running"), "{name}: {}", tab.name());
        }
        for command in ["play", "try"] {
            fs::write(window.dir.join(format!("{command}.go")), "").unwrap();
        }
        window.wait_until("the end", |window| !window.ready().game_running());
        assert_eq!(window.startable(), [true; 3], "{name}");
        let games = fs::read_to_string(window.dir.join("games")).unwrap_or_default();
        assert_eq!(games.lines().count() + window.commands("try").len(), 1);
    });
}

/// The warnings beside Play come and go when the service of kjk answers or
/// ends, which can happen while the player holds the button of the mouse.
#[test]
fn a_click_on_play_counts_when_the_words_beside_it_change() {
    const WARNINGS: &str = "1 warning · 1 paused";
    let mut window = Window::with_games("games-pill", &[]);
    window.ready().config.keep_open_after_play = true;
    let play = window.starts(Tab::Play, "Play")[0].0;
    window.wait_for(WARNINGS);
    let button = |window: &mut Window, pressed| {
        let event = mouse(play, egui::PointerButton::Primary, pressed);
        window.harness.event(event);
        window.harness.step();
    };
    window.harness.event(egui::Event::PointerMoved(play));
    button(&mut window, true);
    window.ready().service.shut_down();
    window.harness.step();
    assert!(!window.shows(WARNINGS));
    button(&mut window, false);
    assert!(window.ready().game_running());
}

/// With the settings of a new player, the launcher closes after the start.
#[test]
fn a_second_press_of_play_starts_nothing_while_the_launcher_closes() {
    let mut window = Window::with_games("games-close", &[]);
    assert!(!window.ready().config.keep_open_after_play);
    let play = window.starts(Tab::Play, "Play")[0].0;
    let press = |window: &mut Window| {
        click(&mut window.harness, play, egui::PointerButton::Primary);
        window.harness.step();
    };
    press(&mut window);
    press(&mut window);
    window.wait_until("the start", |window| window.ready().starting.is_none());
    // The window can draw some more frames before it closes.
    press(&mut window);
    assert_eq!(window.startable(), [false; 3]);
    let games = window.dir.join("games");
    window.wait_until("the game", |_| games.exists());
    run_for(&mut window.harness, QUIET);
    assert_eq!(fs::read_to_string(&games).unwrap().lines().count(), 1);
}

#[test]
fn a_game_from_another_launcher_counts_until_it_ends() {
    let mut window = Window::with_games("games-elsewhere", &[]);
    let mut game = window.game_from_elsewhere();
    // The player comes back to the launcher.
    window.harness.input_mut().focused = false;
    window.settle();
    window.harness.input_mut().focused = true;
    window.wait_until("the game", |window| window.ready().game_running());
    assert_eq!(window.startable(), [false; 3]);
    // Nobody tells the launcher that the game ended.
    game.end();
    window.wait_until("the end", |window| !window.ready().game_running());
    assert_eq!(window.startable(), [true; 3]);
}

#[test]
fn a_game_that_the_launcher_did_not_see_yet_stops_every_start() {
    let mut window = Window::with_games("games-unseen", &[]);
    let mut game = window.game_from_elsewhere();
    for (tab, words) in STARTS {
        window.ready().notice = None;
        window.start_with(tab, words);
        window.wait_until(words, |window| {
            window
                .warned()
                .is_some_and(|said| said.contains(ALREADY_OPEN))
        });
        // The launcher forgets the game again.
        window.wait_until("the look", |window| window.ready().watch.looked());
        window.ready().watch.sees_nothing();
    }
    assert!(window.commands("try").is_empty());
    assert!(window.ready().config.launched.is_empty());
    game.end();
}

#[test]
fn a_trial_without_its_game_does_not_block_play_for_good() {
    let mut window = Window::with_games("games-lost", &[("try", "lost")]);
    window.start_with(Tab::Create, "Try");
    window.wait_until("the trial", |window| !window.commands("try").is_empty());
    assert!(window.ready().game_running());
    let words = "Trying \"First Mod\" did not work. kjk took too long, so the launcher stopped it.";
    window.wait_for(words);
    assert_eq!(window.startable(), [true; 3]);
}

#[test]
fn a_long_trial_goes_on_while_its_game_is_open() {
    let mut window = Window::with_games("games-long", &[("try", "hang")]);
    window.start_with(Tab::Create, "Try");
    let game = window.started_by("try");
    run_for(&mut window.harness, Duration::from_secs(6));
    assert!(runs(&game));
    assert!(window.ready().game_running());
    let ended = std::process::Command::new("kill").arg(&game).status();
    assert!(ended.unwrap().success());
    window.wait_until("the end", |window| !window.ready().game_running());
}

/// Something that stops the helpers.
type Leaves = (&'static str, fn(&mut Window));

#[test]
fn stopping_the_helpers_never_keeps_the_window_from_drawing() {
    let ways: [Leaves; 5] = [
        ("close", |window| window.ready().leave()),
        ("move", |window| {
            let (ctx, to) = (window.harness.ctx.clone(), window.dir.join("moved"));
            window.ready().start_move(&ctx, to);
        }),
        ("uninstall", |window| {
            let ctx = window.harness.ctx.clone();
            let tag = window.ready().config.current.clone().unwrap();
            window.ready().uninstall(&ctx, tag);
        }),
        ("play", |window| {
            let ctx = window.harness.ctx.clone();
            window.ready().start_game(&ctx, Vec::new(), Then::Close);
        }),
        ("another-version", |window| {
            window.ready().config.current = None
        }),
    ];
    at_once(&ways, |(name, leave)| {
        let folder = format!("helpers-{name}");
        // The service needs two seconds until the launcher ends it.
        let mods = vec![super::create::mine("saber-one", "Red Saber", K1, &[])];
        let mut window = Window::create_with(&folder, "stuck_end", Vec::new());
        // A command of kjk that does not end by itself.
        window.acts("pack", "hang");
        window.list_mods(mods);
        window.ready().create.due = true;
        window.wait_for("Red Saber");
        window.pick("Red Saber", "Pack");
        let pack = window.started_by("pack");
        let started = Instant::now();
        leave(&mut window);
        window.settle();
        assert!(
            started.elapsed() < AT_ONCE,
            "{name}: {:?}",
            started.elapsed()
        );
        if !["play", "another-version"].contains(name) {
            goes(&pack, name);
        }
    });
}

#[test]
fn a_job_moves_files_only_once_the_helpers_are_gone() {
    let mut window = Window::create_with("move-later", "stuck_end", Vec::new());
    window.wait_for_my_mods();
    let (ctx, to) = (window.harness.ctx.clone(), window.dir.join("moved"));
    window.ready().start_move(&ctx, to.clone());
    let service = window.ready().service.ending().to_vec();
    assert_eq!(service.len(), 1);
    loop {
        // The move can happen right after the end of the service, so the test
        // looks at the folder first.
        let moved = to.exists();
        if service[0].given() {
            break;
        }
        assert!(!moved, "the service still has its files open");
        run_for(&mut window.harness, Duration::from_millis(20));
    }
    window.wait_until("the end of the move", |window| window.ready().job.is_none());
    assert!(to.exists());
}

#[test]
fn the_kjk_folder_stays_while_kjk_runs_and_the_question_comes_back() {
    let mut window = Window::create_with("move-kjk", "ok", Vec::new());
    window.start_job();
    let (tx, done) = mpsc::channel();
    window.ready().job.as_mut().unwrap().done = done;
    let to = window.dir.join("moved");
    let _ = tx.send(Outcome::KjkRuns { to });
    window.wait_for("kjk or one of its editors is still running. Close it, then press Move again.");
    assert!(window.shows("Move the kjk folder"));
}

/// The launcher closes while helpers run, as after the player's click on the
/// button of the window.
#[test]
fn closing_the_window_waits_for_the_service() {
    let mut window = Window::create_with("close-service", "slow_end", Vec::new());
    window.wait_for_my_mods();
    window.answered();
    eframe::App::on_exit(window.harness.state_mut());
    assert!(window.log().ends_with("stopped\n"), "{}", window.log());
}
