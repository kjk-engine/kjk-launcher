//! The launcher under gamescope, the compositor of Steam Deck Game Mode. It
//! shows no window of another program, so no control may open one.

use super::controller::{focus_on, reachable, Opens, DOWN};
use super::create::every_kind;
use super::create_focus::LEFT;
use super::settings::Page;
use super::*;

/// The Mods tab outside Couch Mode, with everything that such a control
/// needs: a save editor, a release with notes, and the folder of a mod.
fn start(name: &str, gamescope: bool, game: &str) -> Window {
    let mut window = Window::mods(name, "ok", game);
    for editor in [
        "kjk Save Editor.app",
        "kjk-save-editor.exe",
        "kjk-save-editor",
    ] {
        fs::write(window.dir.join(editor), "").unwrap();
    }
    window.add_release("v0.99.0");
    window.ready().gamescope = gamescope;
    window.harness.set_size(egui::vec2(960.0, 1400.0));
    window.settle();
    window
}

#[test]
fn no_control_opens_the_window_of_another_program() {
    let places: [(&str, &str, Opens, &[&str]); 10] = [
        (
            "row",
            K1,
            |window| {
                window.add_folder("bigger-blasters");
                window.right_click("Bigger Blasters");
            },
            &["Open folder"],
        ),
        (
            "item",
            TSL,
            |window| {
                window.click("Game setup");
                window.click("Steam Workshop items");
                window.right_click("Workshop item 485877875");
            },
            &["Open Steam page"],
        ),
        (
            "mods",
            K1,
            |window| {
                window.ready().open_page(Page::Mods);
                window.wait_for("Keep downloads");
            },
            &["Open"],
        ),
        (
            "general",
            K1,
            |window| window.ready().open_page(Page::General),
            &["Open"],
        ),
        (
            "saves",
            K1,
            |window| window.ready().open_page(Page::Saves),
            &["Open editor", "Open folder"],
        ),
        (
            "versions",
            K1,
            |window| window.ready().open_page(Page::Versions),
            &["Release notes"],
        ),
        (
            "create",
            K1,
            |window| {
                window.list_mods(every_kind());
                window.ready().open_tab(Tab::Create);
                window.wait_for("Red Saber");
                window.right_click("Red Saber");
                window.wait_for("Show in Mods");
            },
            &["Open folder"],
        ),
        (
            "broken",
            K1,
            |window| {
                window.list_mods(every_kind());
                window.ready().open_tab(Tab::Create);
                window.wait_for("broken-one");
                window.right_click("broken-one");
            },
            &["Open folder"],
        ),
        (
            "pack",
            K1,
            |window| {
                window.list_mods(every_kind());
                window.ready().open_tab(Tab::Create);
                window.wait_for("Red Saber");
                window.click("Pack");
                window.wait_for("Packed \"Red Saber\".");
            },
            &["Show file", "Guides", "First mod"],
        ),
        (
            "play",
            K1,
            |window| window.ready().open_tab(Tab::Play),
            &["Open its folder"],
        ),
    ];
    at_once(&places, |(name, game, open, controls)| {
        for gamescope in [false, true] {
            let mut window = start(&format!("scope-{name}-{gamescope}"), gamescope, game);
            open(&mut window);
            window.settle();
            let seen = window.words();
            for control in *controls {
                let there = seen.iter().any(|label| label == control);
                assert_eq!(there, !gamescope, "{name}: {control}: {seen:#?}");
            }
        }
    });
}

#[test]
fn a_menu_without_an_item_that_works_keeps_the_focus() {
    // Game Mode has no file manager, and kjk cannot try or pack this mod.
    for couch in [true, false] {
        let mut window = Window::cards(&format!("scope-menu-{couch}"), every_kind());
        window.ready().gamescope = true;
        window.ready().couch = couch;
        window.settle();
        focus_on(&mut window, "broken-one");
        window.key(egui::Key::Enter);
        assert!(window.shows("Line 1 of mod.toml has a mistake"));
        assert_eq!(reachable(&mut window), [""; 0]);
        let presses = if couch {
            [DOWN, LEFT, PadAction::Confirm]
                .map(|press| (press, egui::Key::Tab))
                .to_vec()
        } else {
            [
                egui::Key::Tab,
                egui::Key::Enter,
                egui::Key::Tab,
                egui::Key::Space,
            ]
            .map(|key| (PadAction::Confirm, key))
            .to_vec()
        };
        for (press, key) in presses {
            if couch {
                window.pad(press);
            } else {
                window.key(key);
            }
            assert!(window.ready().create.menu.is_some(), "{press:?} {key:?}");
            assert_eq!(window.focus(), None, "{press:?} {key:?}");
        }
        assert_eq!(window.commands("pack").len(), 0);
        window.key(egui::Key::Escape);
        assert!(window.ready().create.menu.is_none());
        assert_eq!(window.focused().0, "broken-one", "couch: {couch}");
    }
}

#[test]
fn the_player_types_every_path() {
    let choices: [(&str, Opens, PathFor); 3] = [
        (
            "add",
            |window| {
                window.click("Add");
                window.click("Choose file");
            },
            PathFor::ModFiles,
        ),
        (
            "library",
            |window| {
                window.ready().open_page(Page::Mods);
                window.wait_for("Keep downloads");
                window.click("Change");
            },
            PathFor::Library,
        ),
        (
            "game",
            |window| {
                window.ready().open_page(Page::Games);
                window.wait_for("Change folder");
                window.click("Change folder");
            },
            PathFor::Game(Game::K1),
        ),
    ];
    at_once(&choices, |(name, choose, expected)| {
        let mut window = start(&format!("scope-type-{name}"), true, K1);
        choose(&mut window);
        assert_eq!(window.typed_for().as_ref(), Some(expected), "{name}");
    });
}

#[test]
fn the_page_saves_says_where_the_save_editor_opens() {
    for (gamescope, words) in [
        (false, "Edit party, items and story flags in your saves."),
        (true, "Open the editor in Desktop Mode."),
    ] {
        let mut window = start(&format!("scope-editor-{gamescope}"), gamescope, K1);
        window.ready().open_page(Page::Saves);
        window.settle();
        assert!(window.shows(words), "{:#?}", window.words());
    }
}
