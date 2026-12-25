//! The launcher's window against `tests/stub_serve.sh`, a stand-in for the
//! mod service. Each test opens the launcher in a folder of its own and
//! draws it into memory. It clicks and presses keys as a player does, and
//! checks the words on screen and the requests that the service received.

use super::offscreen::{click, find, labels, mouse, pad, run_for};
use super::*;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use egui_kittest::Harness;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

/// How long a test waits for the words or the request that it expects.
const PATIENCE: Duration = Duration::from_secs(20);

/// How long a test lets the launcher run before it says that nothing came.
const QUIET: Duration = Duration::from_millis(400);

const K1: &str = "k1";
const TSL: &str = "tsl";

/// A part of each request that adds a mod, and of each one that undoes.
const ADD: &str = r#""cmd":"add""#;
const UNDO: &str = r#""cmd":"undo""#;

struct Window {
    harness: Harness<'static, App>,
    dir: PathBuf,
}

impl Window {
    /// The Mods tab with the mods of `game`, once its list shows. `name` is
    /// the name of the test's folder, and `mode` is how the stand-in service
    /// behaves. The player has answered the card about the Override folder.
    fn mods(name: &str, mode: &str, game: &str) -> Window {
        Window::visit(name, mode, game, &[K1, TSL])
    }

    /// As `mods`, for a player who answered the card about the Override
    /// folder only for the games `answered`.
    fn visit(name: &str, mode: &str, game: &str, answered: &[&str]) -> Window {
        let mut window = Window::open(name, mode, |config| {
            config.mods_game = Some(game.to_string());
            config.override_answered = answered.iter().map(|game| game.to_string()).collect();
        });
        window.wait_for("Game setup");
        window
    }

    /// The launcher on the Mods tab, with `change` made to its settings.
    fn open(name: &str, mode: &str, change: impl FnOnce(&mut Config)) -> Window {
        Window::start(name, mode, Start::default(), change)
    }

    /// As `open`, for a launcher that was started with `start`. It opens the
    /// Mods tab by itself when `start` asks for it.
    fn start(name: &str, mode: &str, start: Start, change: impl FnOnce(&mut Config)) -> Window {
        let id = std::process::id();
        let dir = std::env::temp_dir().join(format!("kjk-launcher-ui-{name}-{id}"));
        let _ = fs::remove_dir_all(&dir);
        let program = stub(&dir, mode);
        let mut paths = Paths::at(dir.join("launcher"));
        // Nothing of the player's own kjk folder is read or changed.
        paths.kjk_data = Some(dir.join("kjk"));
        fs::create_dir_all(dir.join("kjk")).unwrap();
        fs::create_dir_all(&paths.root).unwrap();
        let mut config = Config {
            current: Some(crate::own::add(&paths, "stub", &program).unwrap()),
            check_on_start: false,
            ..Config::default()
        };
        change(&mut config);
        // This thread draws the window from now on.
        folders::DRAWS.set(true);
        let mut harness = Harness::builder()
            .with_size(theme::WINDOW)
            .build_eframe(|cc| {
                let opened = Ok((paths, config, None));
                let on_mods = start.mods.is_none();
                let mut app = App::open(&cc.egui_ctx, opened, start, None);
                if let (App::Ready(ready), true) = (&mut app, on_mods) {
                    ready.tab = Tab::Mods;
                }
                app
            });
        harness.step();
        Window { harness, dir }
    }

    fn ready(&mut self) -> &mut Ready {
        match self.harness.state_mut() {
            App::Ready(ready) => ready,
            App::Broken(why) => panic!("{why}"),
        }
    }

    /// Runs the launcher until `done`, and fails when that takes too long.
    #[track_caller]
    fn wait_until(&mut self, what: &str, done: impl Fn(&mut Window) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done(self) {
            let words = self.words();
            assert!(Instant::now() < end, "timed out: {what}. {words:#?}");
            run_for(&mut self.harness, Duration::from_millis(30));
        }
    }

    /// The words on screen, from the top.
    fn words(&self) -> Vec<String> {
        labels(&self.harness)
            .into_iter()
            .map(|(words, ..)| words)
            .collect()
    }

    fn shows(&self, words: &str) -> bool {
        self.words().iter().any(|label| label.contains(words))
    }

    /// Waits for `words`. A dialog that changes its height moves its controls
    /// one frame later, so the launcher draws a few more frames.
    #[track_caller]
    fn wait_for(&mut self, words: &str) {
        self.wait_until(words, |window| window.shows(words));
        self.settle();
    }

    /// Whether the check box named `name` is on, or `None` when it does not
    /// work.
    fn checked(&self, name: &str) -> Option<bool> {
        let found = (self.harness)
            .query_all(egui_kittest::kittest::by().recursive(true))
            .find(|node| {
                let node = node.accesskit_node();
                node.role() == egui::Role::CheckBox && node.label().as_deref() == Some(name)
            });
        let node = found.unwrap_or_else(|| panic!("no check box {name}: {:#?}", self.words()));
        let node = node.accesskit_node();
        (!node.is_disabled()).then(|| node.toggled() == Some(egui::accesskit::Toggled::True))
    }

    fn click(&mut self, words: &str) {
        self.press(words, egui::PointerButton::Primary);
    }

    fn right_click(&mut self, words: &str) {
        self.press(words, egui::PointerButton::Secondary);
    }

    fn press(&mut self, words: &str, button: egui::PointerButton) {
        let at = find(&self.harness, words);
        click(&mut self.harness, at, button);
        self.settle();
    }

    /// Clicks `words`, and returns what the launcher asks the system for, such
    /// as a page in the browser. A real window does it. A test only reads the
    /// request, which is there for one frame.
    fn asks_for(&mut self, words: &str) -> Vec<egui::OutputCommand> {
        let at = find(&self.harness, words);
        click(&mut self.harness, at, egui::PointerButton::Primary);
        self.harness.step();
        self.harness.output().platform_output.commands.clone()
    }

    /// The page that a click on `words` opens in the browser.
    fn page_of(&mut self, words: &str) -> String {
        let asked = self.asks_for(words);
        let page = asked.iter().find_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        });
        page.unwrap_or_else(|| panic!("{words}: {asked:?}"))
    }

    fn key(&mut self, key: egui::Key) {
        self.harness.key_press(key);
        self.settle();
    }

    /// Presses a button of a controller.
    fn pad(&mut self, action: PadAction) {
        pad(&mut self.harness, vec![action]);
        self.settle();
    }

    /// Types into the field that has the focus.
    fn type_text(&mut self, text: &str) {
        self.harness.event(egui::Event::Text(text.to_string()));
        self.settle();
    }

    /// The titles of the selected mods.
    fn selected(&mut self) -> Vec<String> {
        let mods = &self.ready().mods;
        let listing = mods.seen.clone().unwrap();
        (listing.mods.iter())
            .filter(|row| mods.selection.contains(&row.name))
            .map(|row| row.title().to_string())
            .collect()
    }

    /// Lets GitHub have the release `tag` of kjk for this computer.
    fn add_release(&mut self, tag: &str) {
        let release = serde_json::json!({
            "tag_name": tag,
            "html_url": "https://example.com",
            "assets": [{
                "name": format!("kjk-{tag}{}", github::package_suffix()),
                "browser_download_url": "",
                "size": 0,
            }],
        });
        let release = serde_json::from_value(release).unwrap();
        self.ready().releases.push(release);
        self.settle();
    }

    /// Starts a job that never ends, such as an installation.
    fn start_job(&mut self) {
        let (_, done) = mpsc::channel();
        self.ready().job = Some(Job {
            title: "Installing".into(),
            kind: JobKind::Files,
            progress: Arc::default(),
            done,
        });
    }

    /// Makes the folder of the mod Bigger Blasters, as a player has it.
    fn add_blasters(&mut self) -> PathBuf {
        let folder = self.dir.join("bigger-blasters");
        fs::create_dir_all(&folder).unwrap();
        self.ready().mods.folder = Default::default();
        folder
    }

    /// What the open dialog for a typed path asks for.
    fn typed_for(&mut self) -> Option<PathFor> {
        let typed = self.ready().typed.as_ref();
        typed.map(|typed| typed.path_for.clone())
    }

    /// Lets the launcher draw what a click or a key changed.
    #[track_caller]
    fn settle(&mut self) {
        for _ in 0..4 {
            self.harness.step();
        }
        nav::tests::reads_from_the_left(&self.harness.ctx);
    }

    /// Drags from the control `from` to `to` in steps, as a hand does.
    fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) {
        let button = |pos, pressed| mouse(pos, egui::PointerButton::Primary, pressed);
        self.harness.event(egui::Event::PointerMoved(from));
        self.harness.event(button(from, true));
        self.harness.step();
        for step in 1..=4 {
            let at = from.lerp(to, step as f32 / 4.0);
            self.harness.event(egui::Event::PointerMoved(at));
            self.harness.step();
        }
        self.harness.event(button(to, false));
        self.settle();
    }

    /// The requests that the service received, one on each line.
    fn log(&self) -> String {
        fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }

    /// Lets the stand-in wait with its answers to the requests with `part`,
    /// or with none.
    fn hold_back(&self, part: Option<&str>) {
        let hold = self.dir.join("log.hold");
        let done = match part {
            Some(part) => fs::write(hold, part),
            None => fs::remove_file(hold),
        };
        done.expect("the file that holds the requests");
    }

    /// Stops the service. The launcher starts the next one by itself, which
    /// is not ready before `hold_back(None)`.
    fn stop_service(&mut self) {
        self.hold_back(Some(r#""op":"hello""#));
        self.ready().service.shut_down();
    }

    fn sent(&mut self, part: &str) {
        self.wait_until(part, |window| window.log().contains(part));
    }

    /// Waits until the service answered every change and the list on screen
    /// is its own.
    fn answered(&mut self) {
        self.wait_until("the list of the service", |window| {
            let service = &window.ready().service;
            let view = service.view();
            let listed = |rev| view.listing.as_ref().is_some_and(|l| l.rev >= rev);
            !service.editing() && listed(view.shown)
        });
        self.settle();
    }

    /// Fails when the service received `part`, now or a moment later.
    fn never_sent(&mut self, part: &str) {
        run_for(&mut self.harness, QUIET);
        assert!(!self.log().contains(part), "{}", self.log());
    }
}

impl Drop for Window {
    /// Stops the helpers, so that no process stays behind.
    fn drop(&mut self) {
        if let App::Ready(ready) = self.harness.state_mut() {
            ready.leaving = true;
            crate::helper::wait_for_all(&ready.stop_service(), PATIENCE);
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Runs `test` for each of `cases`, six at a time. Most of the time of such a
/// test goes by while the launcher waits for the service.
fn at_once<T: Sync>(cases: &[T], test: impl Fn(&T) + Sync) {
    let test = &test;
    std::thread::scope(|scope| {
        for part in cases.chunks(cases.len().div_ceil(6)) {
            scope.spawn(move || part.iter().for_each(test));
        }
    });
}

/// A kjk program in `dir`, which is a link to `tests/stub_ui.sh`. It runs the
/// stand-in service in `mode`.
fn stub(dir: &Path, mode: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("mode"), mode).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let program = dir.join("kjk-stub");
    symlink(tests.join("stub_ui.sh"), &program).unwrap();
    program
}

mod ai;
mod controller;
mod create;
mod create_focus;
mod create_help;
mod create_studio;
mod games;
mod gamescope;
mod later_start;
mod leaving;
mod library;
mod list;
mod mod_tools;
mod override_card;
mod patch_sheet;
mod settings_general;
mod setup;
mod studio;
mod tab_key;
mod turned_text;
mod unsupported;
mod waiting;
