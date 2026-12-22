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
