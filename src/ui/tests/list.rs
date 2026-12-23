//! The list of mods and the inspector beside it.

use super::create::opened;
use super::*;

#[test]
fn the_menu_of_a_mod_opens_its_folder_only_when_it_is_there() {
    let mut window = Window::mods("menu-folder", "ok", K1);
    // In a narrow window no inspector beside the list has the same button.
    window.harness.set_size(egui::vec2(800.0, 600.0));
    window.settle();
    window.right_click("Bigger Blasters");
    window.wait_until("no folder", |window| {
        window.shows("Move to top") && !window.shows("Open folder")
    });
    window.key(egui::Key::Escape);
    let folder = window.add_blasters();
    window.right_click("Bigger Blasters");
    run_for(&mut window.harness, QUIET);
    window.click("Open folder");
    window.wait_until("the folder", |_| opened(&folder) == 1);
    // The launcher does not make the folder of a deleted mod again, and says
    // why nothing opens.
    window.right_click("Bigger Blasters");
    run_for(&mut window.harness, QUIET);
    fs::remove_dir(&folder).unwrap();
    window.click("Open folder");
    window.wait_for("The launcher cannot find the folder of \"Bigger Blasters\".");
    assert!(opened(&folder) == 1 && !folder.exists());
}

#[test]
fn the_inspector_shows_only_the_issues_of_the_selected_mod() {
    let mut window = Window::mods("inspector", "ok", K1);
    // The words that show only with an issue: the number of warnings at the
    // tab Conflicts, the sentence in Overview, and the codes in Conflicts.
    const WORDS: [&str; 4] = ["1", "Files of \"HK Voice\" are missing.", "M109", "M201"];
    for (title, overview, conflicts) in [
        ("K1 Community Patch", &WORDS[..1], &["1", "M201"][..]),
        ("Bigger Blasters", &WORDS[..1], &["1", "M201"]),
        ("HK Voice", &WORDS[1..2], &["M109"]),
        ("Robes", &[], &[]),
    ] {
        window.click(title);
        for (tab, expected) in [("Overview", overview), ("Conflicts", conflicts)] {
            window.click(tab);
            let seen = window.words();
            let mut found = WORDS.to_vec();
            found.retain(|words| seen.iter().any(|label| label == words));
            assert_eq!(found, expected, "{title}, {tab}: {seen:#?}");
        }
    }
}

#[test]
fn the_list_stays_at_a_mod_that_an_ai_adds_to_its_end() {
    let mut window = Window::mods("ai-adds", "ai_adds", K1);
    window.click("Game setup");
    window.click("Robes");
    window.harness.set_size(egui::vec2(800.0, 360.0));
    window.settle();
    // The stand-in adds the mod after a change of the player.
    window.key(egui::Key::Space);
    window.wait_for("Quick Steps");
    // The list needs less time than this to spring away from the mod.
    run_for(&mut window.harness, QUIET);
    let row = find(&window.harness, "Quick Steps");
    let mods = &window.ready().mods;
    let (offset, height) = mods.scrolled;
    let view = egui::Rangef::new(offset, offset + height);
    let place = row.y - mods.list_top;
    assert!(view.contains(place), "{place} is not in {view:?}");
}
