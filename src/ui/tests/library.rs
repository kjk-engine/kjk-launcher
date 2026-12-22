//! The library folder on the Mods page of Settings, when kjk finds it and
//! when it is missing.

use super::*;

const MISSING: &str = "kjk cannot find this folder, so the mods in your profiles miss their files.";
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
        assert_eq!(window.ready().looked.library.found(), looks, "{mode}");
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
        "miss their files, and kjk pauses them",
    ] {
        assert!(window.shows(words), "{words}: {:#?}", window.words());
    }
    let first = moves(&window);
    assert!(first.len() == 1 && !first[0].contains("without_old_files"));
    window.click("Go on without the files");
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
