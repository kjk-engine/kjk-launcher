//! The page General of Settings.

use super::*;

#[test]
fn the_line_for_steam_is_found_once_and_kept() {
    // A long path continues on the next line, so the test looks for its end.
    let program = std::env::current_exe().unwrap();
    let own = program.file_name().unwrap().to_str().unwrap();
    for (name, kept, expected) in [("new", None, own), ("kept", Some("kept line"), "kept line")] {
        let mut window = Window::mods(&format!("steam-line-{name}"), "ok", K1);
        if let Some(line) = kept {
            (window.ready().looked.steam_line).get((), |()| line.to_string());
        }
        window.harness.set_size(egui::vec2(960.0, 2000.0));
        window.ready().open_page(settings::Page::General);
        window.wait_for("Launch options");
        assert!(window.shows(expected), "{name}: {:#?}", window.words());
    }
}

#[test]
fn versions_says_that_the_program_of_a_build_is_gone() {
    const GONE: &str = "There is no program at this path any more.";
    let mut window = Window::mods("build-gone", "ok", K1);
    let program = window.dir.join("kjk-stub");
    window.ready().open_page(settings::Page::Versions);
    window.wait_for("Your builds");
    run_for(&mut window.harness, QUIET);
    assert!(!window.shows(GONE), "{:#?}", window.words());
    fs::remove_file(program).unwrap();
    // The launcher looks again when the player comes back to the page.
    window.ready().open_page(settings::Page::General);
    window.settle();
    window.ready().open_page(settings::Page::Versions);
    window.wait_for(GONE);
}
