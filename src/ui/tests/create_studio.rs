//! kjk Studio outside of Settings: its panel on Create, `Open in kjk Studio`
//! on a mod, `Open kjk Studio` on Play, and what the launcher says when kjk
//! Studio does not open. The kjk Studio of these tests is a script without a
//! window.

use super::controller::Opens;
use super::create::{every_kind, mine};
use super::turned_text::painted;
use super::*;
use crate::launch::tests::OPENED;
use crate::studio::tests::{served, Wrong};
use crate::studio_run::tests::{script_at, stand_in};
use egui_kittest::kittest::{self, AccessKitNode};
use serde_json::{json, Value};

const TAG: &str = "v0.27.0";
const OPEN: &str = "Open kjk Studio";
/// The same for one mod, on its row and in its menu.
const OPEN_IN: &str = "Open in kjk Studio";
const INSTALL: &str = "Install kjk Studio";
const WHAT: &str = "Edit areas, conversations and quests.";
const OPENING: &str = "Opening in kjk Studio";
const QUESTION: &str = "kjk Studio opens this mod.";

/// Three mods. kjk Studio can show the first two.
fn three() -> Vec<Value> {
    let mut mods = vec![
        mine("area-one", "Old Cantina", K1, &["restored"]),
        mine("quest-one", "Lost Droid", K1, &[]),
        mine("rules-one", "Faster Force", TSL, &[]),
    ];
    for one in &mut mods[..2] {
        one["studio"] = json!(true);
    }
    mods
}

/// What a stand-in does that stays open like a real kjk Studio, until the
/// file `studio.go` is in `dir`. It then writes the file `studio.ended`.
fn stays(dir: &Path) -> String {
    let go = r#"while [ -d "$here" ] && [ ! -f "$here/studio.go" ]; do sleep 0.05; done"#;
    let ended = r#"touch "$here/studio.ended""#;
    format!("here='{}'; {go}; {ended}", dir.display())
}

impl Window {
    /// Create with the rows of `mods`, for a player whose own build has a
    /// kjk Studio beside it that does `then`.
    fn with_studio(name: &str, mods: Vec<Value>, then: &str) -> Window {
        let mut window = Window::create_with(name, "ok", mods);
        stand_in(&window.dir, then);
        window.ready().refresh();
        window.wait_for_my_mods();
        window.wait_until("kjk Studio", |window| window.ready().has_studio());
        window.settle();
        window
    }

    /// Create with the rows of `mods` and kjk 0.27.0, which has no kjk
    /// Studio. GitHub lists `releases`.
    fn with_version(name: &str, mods: Vec<Value>, releases: Vec<Release>) -> Window {
        let mut window = Window::create_with(name, "ok", mods);
        window.ready().releases = releases;
        window.ready().online = Some(true);
        window.install_stub(TAG);
        window.choose(TAG);
        window.wait_for_my_mods();
        window
    }

    /// Installs a kjk `tag` that is the stand-in, and returns its folder.
    fn install_stub(&mut self, tag: &str) -> PathBuf {
        let dir = self.install(tag);
        // The stand-in finds its files beside the program that starts it.
        let stub = self.dir.join("kjk-stub");
        let line = format!("exec '{}' \"$@\"", stub.display());
        script_at(&install::game_binary(&dir), &line);
        dir
    }

    /// The mods that kjk Studio in the folder `at` was started with, one for
    /// each start.
    fn opened_with(&self, at: &str) -> Vec<String> {
        let file = self.dir.join(at).join("starts");
        let lines = fs::read_to_string(file).unwrap_or_default();
        (lines.lines())
            .filter_map(|line| line.strip_prefix("open "))
            .map(|line| line[2..].to_string())
            .collect()
    }

    /// Waits until kjk Studio started `count` times.
    fn started(&mut self, at: &str, count: usize) -> Vec<String> {
        self.wait_until("kjk Studio", |window| window.opened_with(at).len() >= count);
        self.opened_with(at)
    }

    /// Presses the button `words` of the row `name`.
    fn press_on(&mut self, name: &str, words: &str) {
        let button = self.placed(|node| {
            node.label().as_deref() == Some(words) && node.description().as_deref() == Some(name)
        });
        let [(_, rect)] = &button[..] else {
            panic!("no {words} on {name}: {:#?}", self.words())
        };
        click(
            &mut self.harness,
            rect.center(),
            egui::PointerButton::Primary,
        );
        self.settle();
    }

    /// Presses the first control `words`, which does not work. Its hover text
    /// says `why`.
    #[track_caller]
    fn says_why(&mut self, words: &str, why: &str) {
        let node = |node: &AccessKitNode<'_>| node.label().as_deref() == Some(words);
        let all = || kittest::by().recursive(true);
        let found = (self.harness.query_all(all())).find(|one| node(&one.accesskit_node()));
        let found = found.unwrap_or_else(|| panic!("no {words}: {:#?}", self.words()));
        assert!(found.accesskit_node().is_disabled(), "{words}");
        self.click(words);
        self.harness.hover_at(find(&self.harness, words));
        self.wait_for(why);
    }

    /// The buttons of the row `name` that work, from the left.
    fn buttons_of(&self, name: &str) -> Vec<String> {
        let mut found = self.placed(|node| node.description().as_deref() == Some(name));
        found.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        found.into_iter().map(|((words, _), _)| words).collect()
    }
}

/// A long name takes the room of the line after it, and the buttons of kjk
/// Studio take some of it at the other end.
#[test]
fn a_small_window_shows_the_whole_line_of_a_mod_that_kjk_cannot_read() {
    let mut mods = every_kind();
    let long = "A mod with a name that is far too long for its row";
    mods[0] = mine("saber-one", long, K1, &["restored"]);
    mods[0]["studio"] = json!(true);
    let mut window = Window::with_studio("row-small", mods, "exit 0");
    let line = |window: &Window| {
        let all = painted(&window.harness);
        let found = all
            .iter()
            .find(|(words, _)| words == "kjk cannot read this mod");
        found.expect("the line of the row").1
    };
    window.harness.set_size(egui::vec2(1200.0, 700.0));
    window.settle();
    let whole = line(&window).width();
    window.harness.set_size(egui::vec2(800.0, 520.0));
    window.settle();
    let small = line(&window);
    assert!((small.width() - whole).abs() < 1.0, "{small:?} {whole}");
    assert!(small.right() < window.rect_of(OPEN_IN).left(), "{small:?}");
}

#[test]
fn the_panel_offers_what_the_launcher_can_do_about_kjk_studio() {
    let release = served(Wrong::Nothing, false);
    let package = size(release.studio_package().unwrap().size);
    let mods = || vec![mine("rules-one", "Faster Force", TSL, &[])];
    let own = Window::with_studio("row-own", mods(), "exit 0");
    let none = Window::with_version("row-none", mods(), vec![]);
    let download = Window::with_version("row-download", mods(), vec![release]);
    let mut installed = Window::with_version("row-installed", mods(), vec![]);
    let version = installed.ready().current().unwrap().dir.clone();
    stand_in(&version.join("studio"), "exit 0");
    installed.ready().refresh();
    let why = "GitHub does not list kjk 0.27.0, so the launcher cannot install kjk Studio for it.";
    for (mut window, words, button) in [
        (own, WHAT, Some(OPEN)),
        (none, why, None),
        (
            download,
            &format!("{WHAT} The download is {package}."),
            Some(INSTALL),
        ),
        (installed, &format!("Version 0.27.0. {WHAT}"), Some(OPEN)),
    ] {
        window.settle();
        assert!(
            window.words().iter().any(|line| line == words),
            "{words}: {:#?}",
            window.words()
        );
        for one in [OPEN, INSTALL] {
            assert_eq!(window.shows(one), button == Some(one), "{words}: {one}");
        }
        // The window of kjk Studio has no place in Steam Deck Game Mode.
        window.ready().gamescope = true;
        window.settle();
        for one in ["kjk Studio", OPEN, INSTALL, words] {
            assert!(!window.shows(one), "{one}: {:#?}", window.words());
        }
        assert!(window.shows("Faster Force"));
    }
}

#[test]
fn the_panel_leaves_the_rows_of_the_mods_in_the_window() {
    let mut window = Window::with_studio("row-room", three(), "exit 0");
    for size in [theme::WINDOW, theme::WINDOW_MIN] {
        window.harness.set_size(size.into());
        window.settle();
        let y = |words: &str| find(&window.harness, words).y;
        let (panel, header) = (y("kjk Studio"), y("My mods"));
        assert!(panel < header, "{panel} {header}");
        // The footer starts above its words.
        let end = y("The launcher has not checked for updates yet.") - theme::FOOTER_ROW / 2.0;
        for name in ["Old Cantina", "Lost Droid", "Faster Force"] {
            let row = window.rect_of(name);
            assert!(
                row.top() > header && row.bottom() < end,
                "{size:?}: {name} {row}"
            );
        }
    }
}

#[test]
fn a_row_has_open_studio_for_a_mod_that_kjk_studio_can_show() {
    let mut mods = three();
    // The game of the mod does not matter for the button.
    mods[1]["game"] = json!("ja");
    let more = ["More"];
    let studio = [OPEN_IN, "More"];
    let folder = ["Open folder"];
    let menu = [OPEN_IN, "Open folder"];
    let with = || Window::with_studio("row-with", mods.clone(), "exit 0");
    let without = || Window::with_version("row-without", mods.clone(), vec![]);
    let offered = || {
        let releases = vec![served(Wrong::Nothing, false)];
        Window::with_version("row-offered", mods.clone(), releases)
    };
    for (mut window, area, area_menu) in [
        (with(), &studio[..], &menu[..]),
        (offered(), &studio, &menu),
        // There is no button that cannot work.
        (without(), &more, &folder),
    ] {
        // kjk cannot find KOTOR here, so `Playtest` does not work.
        for (name, buttons, items) in [
            ("Old Cantina", area, area_menu),
            ("Lost Droid", area, area_menu),
            ("Faster Force", &more, &folder),
        ] {
            let on_row = window.buttons_of(name);
            let on_row: Vec<_> = on_row.iter().filter(|words| *words != "Playtest").collect();
            assert_eq!(on_row, buttons, "{name}");
            window.right_click(name);
            let shown = window.menu_items();
            let shown: Vec<_> = shown.iter().filter(|words| *words != "Playtest").collect();
            assert_eq!(shown[..items.len()], *items, "{name}");
            window.key(egui::Key::Escape);
        }
        window.ready().gamescope = true;
        window.settle();
        assert!(!window
            .buttons_of("Old Cantina")
            .contains(&OPEN_IN.to_string()));
    }
}

#[test]
fn a_second_press_opens_no_second_window() {
    let mut window = Window::with_studio("open-twice", three(), "exit 0");
    let then = stays(&window.dir);
    stand_in(&window.dir, &then);
    let folder = |window: &Window, id: &str| window.folder(id).display().to_string();
    let (area, quest) = (folder(&window, "area-one"), folder(&window, "quest-one"));

    window.press_on("Old Cantina", OPEN_IN);
    assert!(window.about("Old Cantina").ends_with(OPENING));
    assert!(!window.about("Lost Droid").contains(OPENING));
    // Every other way to open it waits, and nothing starts by it.
    assert!(!window.works("Old Cantina", OPEN_IN) && !window.works("Lost Droid", OPEN_IN));
    window.says_why("Opening kjk Studio", "kjk Studio is opening.");
    window.started("", 1);
    assert!(!window.shows("closed right after"), "{:#?}", window.words());

    // The launcher starts it again after some seconds. The kjk Studio that runs
    // takes the mod then.
    window.wait_until("the start", |window| window.ready().studio_is_quiet());
    window.settle();
    assert!(window.works("Lost Droid", OPEN_IN));
    assert!(!window.about("Old Cantina").contains(OPENING));
    assert_eq!(window.opened_with(""), std::slice::from_ref(&area));
    window.press_on("Lost Droid", OPEN_IN);
    assert_eq!(window.started("", 2), [area.clone(), quest.clone()]);
    window.wait_until("the start", |window| window.ready().studio_is_quiet());
    window.settle();
    window.press_on("kjk Studio", OPEN);
    assert_eq!(window.started("", 3), [area, quest, String::new()]);
}

#[test]
fn a_row_offers_to_install_kjk_studio_first() {
    let releases = vec![served(Wrong::Nothing, false)];
    let mut window = Window::with_version("open-install", three(), releases);
    let dir = window.ready().current().unwrap().dir.join("studio");
    window.press_on("Old Cantina", OPEN_IN);
    assert!(window.shows(QUESTION), "{:#?}", window.words());
    assert!(window.shows("The download is"));
    window.click("Cancel");
    assert!(!window.shows(QUESTION));
    assert!(window.ready().job.is_none() && !dir.exists());

    window.press_on("Old Cantina", OPEN_IN);
    window.answer(INSTALL);
    window.wait_for("Installed kjk Studio for kjk 0.27.0.");
    assert!(dir.is_dir());
    assert!(
        window.ready().studio_is_quiet(),
        "no window opens by itself"
    );
    assert!(window.works("kjk Studio", OPEN));
}

#[test]
fn the_panel_shows_the_download_and_cancels_it() {
    let releases = vec![served(Wrong::Stops, false)];
    let mut window = Window::with_version("row-cancel", three(), releases);
    let header = find(&window.harness, "My mods");
    window.click(INSTALL);
    window.wait_for("Downloading");
    assert!(!window.shows(INSTALL), "{:#?}", window.words());
    assert!(!window.works("Old Cantina", OPEN_IN));
    assert_eq!(
        find(&window.harness, "My mods"),
        header,
        "the mods stay in their place"
    );
    window.click("Cancel");
    window.wait_for("The download of kjk Studio was cancelled. Nothing was installed.");
    assert!(window.shows(INSTALL));
}

#[test]
fn a_download_for_one_version_leaves_the_other_versions_alone() {
    const OTHER: &str = "v0.28.0";
    let mut releases = vec![served(Wrong::Stops, false); 2];
    releases[1].tag_name = OTHER.into();
    let mut window = Window::with_version("row-other", three(), releases);
    let other = window.install_stub(OTHER);
    window.click(INSTALL);
    window.wait_for("Downloading");

    // The other version has no kjk Studio yet, and only one download runs.
    window.choose(OTHER);
    window.wait_for(INSTALL);
    let why = "The launcher is installing kjk Studio for kjk 0.27.0.";
    window.says_why(INSTALL, why);
    assert!(!window.shows("Downloading") && !window.works("Old Cantina", OPEN_IN));
    // Its own kjk Studio opens during the download.
    stand_in(&other.join("studio"), "exit 0");
    window.ready().refresh();
    window.wait_for(&format!("Version 0.28.0. {WHAT}"));
    assert!(window.works("Old Cantina", OPEN_IN));
    window.press_on("kjk Studio", OPEN);
    window.wait_until("kjk Studio", |_| other.join("studio/starts").exists());

    window.ready().config.current = Some(TAG.into());
    window.wait_for("Downloading");
    window.click("Cancel");
    window.wait_for("The download of kjk Studio was cancelled. Nothing was installed.");
}

#[test]
fn a_job_that_changes_files_keeps_kjk_studio_from_starting() {
    let releases = vec![served(Wrong::Nothing, false)];
    let mut offered = Window::with_version("job-offered", three(), releases);
    offered.start_job();
    offered.settle();
    assert!(!offered.works("kjk Studio", INSTALL));
    assert!(!offered.works("Old Cantina", OPEN_IN));

    let mut window = Window::with_studio("job-there", three(), "exit 0");
    window.start_job();
    for (kind, works) in [(JobKind::Download, true), (JobKind::Files, false)] {
        window.ready().job.as_mut().unwrap().kind = kind;
        window.settle();
        for (name, words) in [("kjk Studio", OPEN), ("Old Cantina", OPEN_IN)] {
            assert_eq!(window.works(name, words), works, "{name}");
        }
    }
    let wait = "Wait until the launcher finishes its current task.";
    for (tab, words) in [(Tab::Create, "My mods"), (Tab::Play, "Setup")] {
        window.ready().open_tab(tab);
        window.wait_for(words);
        window.says_why(OPEN, wait);
    }
    run_for(&mut window.harness, QUIET);
    assert_eq!(window.opened_with(""), [""; 0]);
}

#[test]
fn an_error_in_the_first_seconds_shows_a_notice_with_the_log() {
    for (name, then, log) in [
        ("words", "echo 'no graphics card' >&2; exit 1", true),
        ("silent", "exit 1", false),
    ] {
        let mut window = Window::with_studio(&format!("fails-{name}"), three(), then);
        window.click(OPEN);
        window.wait_for("kjk Studio closed right after it opened.");
        assert_eq!(window.shows("Its log can say why."), log, "{name}");
        assert_eq!(window.shows("Open log folder"), log, "{name}");
        assert!(
            !window.shows("graphics"),
            "{name}: the words are for the player"
        );
        // The player can try again at once.
        assert!(window.works("Old Cantina", OPEN_IN), "{name}");
        if log {
            window.click("Open log folder");
            let logs = window.ready().paths.root.join("logs");
            assert!(OPENED.lock().unwrap().contains(&logs));
            let words = fs::read_to_string(logs.join("studio.log")).unwrap();
            assert!(words.contains("no graphics card"), "{words}");
        }
    }
}

#[test]
fn a_mod_whose_folder_is_gone_does_not_open() {
    let mut window = Window::with_studio("open-gone", three(), "exit 0");
    fs::remove_dir_all(window.folder("area-one")).unwrap();
    window.press_on("Old Cantina", OPEN_IN);
    window.wait_for("The launcher cannot find the folder of \"Old Cantina\".");
    assert_eq!(window.opened_with(""), [""; 0]);
    assert!(window.works("Lost Droid", OPEN_IN));
}

#[test]
fn an_empty_page_names_kjk_studio_when_the_player_can_have_it() {
    let with = "Make one in kjk Studio, or ask your AI to make one.";
    let without = "Ask your AI to make one, such as a new lightsaber.";
    let release = || served(Wrong::Nothing, false);
    for (mut window, words) in [
        (Window::with_studio("empty-with", vec![], "exit 0"), with),
        (
            Window::with_version("empty-offered", vec![], vec![release()]),
            with,
        ),
        (
            Window::with_version("empty-without", vec![], vec![]),
            without,
        ),
    ] {
        for (gamescope, words) in [(false, words), (true, without)] {
            window.ready().gamescope = gamescope;
            window.settle();
            assert!(window.shows(words), "{words}: {:#?}", window.words());
        }
        // While an AI may only read, only kjk Studio is left.
        window.ready().gamescope = false;
        window.ready().service.set_paused(true);
        let why = "Your AI cannot make one, because AI is paused.";
        window.wait_for(why);
        let left = window.shows(&format!("Make one in kjk Studio. {why}"));
        assert_eq!(left, words == with);
    }
}

#[test]
fn mods_opens_a_mod_of_my_mods_in_kjk_studio() {
    let id = "bigger-blasters";
    for studio in [true, false] {
        let mut window = Window::mods(&format!("mods-studio-{studio}"), "mine", K1);
        let mut own = mine(id, "Bigger Blasters", K1, &["restored"]);
        own["studio"] = json!(studio);
        window.list_mods(vec![own]);
        stand_in(&window.dir, "exit 0");
        window.ready().refresh();
        // The list on Mods can be older than the folder.
        window.ready().service.refresh();
        let folder = window.folder(id);
        window.wait_until("the mods", |window| {
            let ready = window.ready();
            ready.mods.seen.as_ref().is_some_and(|listing| {
                let mut folders = listing.mods.iter().map(|row| ready.folder_path(row));
                folders.any(|path| path.as_ref() == Some(&folder))
            })
        });
        window.shows_own_mods();
        let folder = folder.display().to_string();
        let ways: [(&str, Opens); 2] = [
            ("details", |window| window.click("Bigger Blasters")),
            ("menu", |window| window.right_click("Bigger Blasters")),
        ];
        for (at, (name, show)) in ways.into_iter().enumerate() {
            show(&mut window);
            window.wait_for("Open folder");
            assert_eq!(window.shows(OPEN_IN), studio, "{name}");
            if studio {
                // The item of the menu is above the button of the details.
                window.click(OPEN_IN);
                let starts = window.started("", at + 1);
                assert_eq!(starts[at], folder, "{name}");
                window.wait_until("the end", |window| window.ready().studio_is_quiet());
            }
            window.key(egui::Key::Escape);
        }
        window.click("Robes");
        assert!(!window.shows(OPEN_IN), "{:#?}", window.words());
    }
}

#[test]
fn play_has_a_link_and_works_while_kjk_studio_runs() {
    let mut window = Window::with_studio("play-studio", vec![], "exit 0");
    let then = stays(&window.dir);
    stand_in(&window.dir, &then);
    window.ready().open_tab(Tab::Play);
    window.wait_for("Setup");
    let (setup, link) = (find(&window.harness, "Setup"), window.rect_of(OPEN));
    assert!((setup.y - link.center().y).abs() < 2.0, "{setup} {link}");
    window.click(OPEN);
    assert_eq!(window.started("", 1), [""]);
    window.ready().watch.again();
    window.wait_until("the look for games", |window| window.ready().watch.looked());
    assert!(!window.ready().game_running());
    assert!(!window.harness.ctx.input(|i| i.viewport().close_requested()));

    // kjk Studio stays open after the launcher.
    eframe::App::on_exit(window.harness.state_mut());
    fs::write(window.dir.join("studio.go"), "").unwrap();
    window.wait_until("the end of kjk Studio", |window| {
        window.dir.join("studio.ended").exists()
    });

    for (gamescope, there) in [(true, true), (false, false)] {
        let mut window = Window::create_with("play-none", "ok", vec![]);
        if there {
            stand_in(&window.dir, "exit 0");
        }
        window.ready().gamescope = gamescope;
        window.ready().open_tab(Tab::Play);
        window.wait_for("Setup");
        run_for(&mut window.harness, QUIET);
        assert!(!window.shows(OPEN), "{:#?}", window.words());
    }
}
