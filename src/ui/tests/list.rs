//! The list of mods and the inspector beside it.

use super::*;

#[test]
fn the_menu_of_a_mod_uses_the_answer_that_the_launcher_already_has_about_its_folder() {
    let mut window = Window::mods("menu-folder", "ok", K1);
    // In a narrow window no inspector beside the list has the same button.
    window.harness.set_size(egui::vec2(800.0, 600.0));
    window.settle();
    // The stand-in names a folder that is not on this computer.
    window.right_click("Bigger Blasters");
    assert!(window.shows("Move to top") && !window.shows("Open folder"));
    window.key(egui::Key::Escape);
    // A new look at the disk would find no folder either.
    window.add_folder("bigger-blasters");
    window.right_click("Bigger Blasters");
    assert!(window.shows("Open folder"), "{:#?}", window.words());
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
