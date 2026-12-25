//! The Library with a controller, and the library folder on the Mods page of
//! Settings, when kjk finds it and when it is missing.

use super::controller::{couch, focus_on};
use super::*;

#[test]
fn a_controller_stays_in_the_library_after_it_added_a_mod() {
    let mut window = couch("library-focus");
    window.ready().open_pane(panes::Pane::Library);
    window.wait_for("Old Robes");
    let row = |window: &Window| {
        let focus = window.harness.ctx.memory(|m| m.focused());
        let ring = match window.harness.state() {
            App::Ready(ready) => &ready.nav.prev,
            App::Broken(why) => panic!("{why}"),
        };
        let entry = ring.iter().find(|entry| Some(entry.id) == focus);
        (window.focused().0, entry.expect("the focus").rect.center())
    };
    focus_on(&mut window, "Add mod @2");
    let second = row(&window);
    assert_eq!(second.0, "Add mod");
    // While kjk adds the mod, a second press does nothing.
    window.hold_back(Some(ADD));
    for _ in 0..2 {
        window.pad(PadAction::Confirm);
        assert_eq!(row(&window), second);
    }
    window.hold_back(None);
    window.answered();
    assert_eq!(row(&window), second);
    assert_eq!(window.log().matches(ADD).count(), 1);
    // The row loses its button, as the row of a mod in the profile does.
    let first = find(&window.harness, "Add mod @1");
    window.ready().mods.library.search = "robes".into();
    window.settle();
    assert_eq!(row(&window).1, first);
}

const MISSING: &str =
    "kjk cannot find this folder, so the mods in your profiles are missing their files.";
const QUESTION: &str = "The library is missing";

/// The Mods page of Settings, once it names the library folder.
fn page(name: &str, mode: &str) -> Window {
    let mut window = Window::mods(name, mode, K1);
    window.ready().open_page(settings::Page::Mods);
    window.wait_for("/kjk/mods/library");
    window.wait_for("Keep downloads");
    window
}

/// The `folders` requests for a new library folder.
fn moves(window: &Window) -> Vec<String> {
    (window.log().lines())
        .filter(|line| line.contains(r#""op":"folders""#) && line.contains(r#""library":"#))
        .map(str::to_string)
        .collect()
}

#[test]
fn the_page_says_that_the_library_folder_is_missing() {
    for (mode, missing) in [("ok", false), ("no_library", true), ("m3", false)] {
        let window = page(&format!("library-{mode}"), mode);
        assert_eq!(window.shows(MISSING), missing, "{mode}");
    }
}

#[test]
fn the_launcher_looks_for_the_library_only_when_kjk_does_not_say_whether_it_exists() {
    for (mode, looks) in [("ok", false), ("no_library", false), ("m3", true)] {
        let mut window = page(&format!("library-look-{mode}"), mode);
        assert_eq!(window.ready().looked.library.looked(), looks, "{mode}");
    }
}

#[test]
fn a_move_without_the_old_files_asks_first() {
    let mut window = page("library-go-on", "no_library");
    window.ready().move_library_to("/new".into(), false);
    window.wait_for(QUESTION);
    for words in [
        "/kjk/mods/library",
        "/new",
        "are then missing their files, and kjk pauses them",
    ] {
        assert!(window.shows(words), "{words}: {:#?}", window.words());
    }
    let first = moves(&window);
    assert!(first.len() == 1 && !first[0].contains("without_old_files"));
    window.click("Continue without moving files");
    window.wait_for("kjk uses the new folder now. There were no files to move.");
    assert!(!window.shows(QUESTION) && !window.shows(MISSING));
    let sent = moves(&window);
    assert_eq!(sent.len(), 2);
    for part in [r#""library":"/new""#, r#""without_old_files":true"#] {
        assert!(sent[1].contains(part), "{}", sent[1]);
    }
}

#[test]
fn a_canceled_question_leaves_the_library_where_it_is() {
    let mut window = page("library-cancel", "no_library");
    window.ready().move_library_to("/new".into(), false);
    window.wait_for(QUESTION);
    window.click("Cancel");
    assert!(!window.shows(QUESTION) && window.shows(MISSING));
    window.never_sent("without_old_files");
    assert!(!window.shows("/new"));
}

#[test]
fn a_move_with_all_files_asks_nothing() {
    let mut window = page("library-move", "ok");
    window.ready().move_library_to("/new".into(), false);
    window.wait_for("kjk moved 2 files");
    assert!(!window.shows(QUESTION));
    assert_eq!(moves(&window).len(), 1);
}
