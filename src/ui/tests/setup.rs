//! The rows of Game setup, against the profile of KOTOR II, which has Jedi
//! Academy, 60 Override files and three Steam Workshop items.

use super::*;

const TSLRCM: &str = "The Sith Lords Restored Content Mod (TSLRCM)";
const SECOND: &str = "Workshop item 1834631667";
const THIRD: &str = "Workshop item 485877875";

/// The Mods tab with Game setup unfolded.
fn unfolded(name: &str, mode: &str) -> Window {
    let mut window = Window::mods(name, mode, TSL);
    window.click("Game setup");
    window
}

/// The Mods tab with the Steam Workshop items unfolded, too.
fn items(name: &str) -> Window {
    let mut window = unfolded(name, "ok");
    window.click("Steam Workshop items");
    window.wait_for(TSLRCM);
    window
}

/// The Steam Workshop items from the top.
fn item_rows(window: &Window) -> Vec<String> {
    (window.words().into_iter())
        .filter(|words| words == TSLRCM || words.starts_with("Workshop item "))
        .collect()
}

#[test]
fn an_older_kjk_shows_the_setup_rows_of_before() {
    let mut window = Window::mods("setup-old", "m3", TSL);
    assert!(window.shows("KOTOR II, Override folder, Steam Workshop\nReady"));
    window.click("Game setup");
    for gone in ["Jedi Academy", "60 files", "3 items", "Classic combat"] {
        assert!(!window.shows(gone), "{gone}: {:#?}", window.words());
    }
    assert_eq!(window.checked("Steam Workshop"), Some(true));
}

#[test]
fn jedi_academy_turns_off_and_on_at_once_and_in_the_service() {
    let mut window = unfolded("setup-ja", "ok");
    let on = "KOTOR II, Jedi Academy, Override folder, Steam Workshop\nReady";
    let off = "KOTOR II, Override folder, Steam Workshop\nClassic combat";
    assert!(window.shows(on), "{:#?}", window.words());
    assert!(window.shows("Real-time combat and Jedi Academy assets.\nOn"));
    for (state, summary, line) in [
        (false, off, "Classic KOTOR combat is active.\nClassic"),
        (true, on, "Real-time combat and Jedi Academy assets.\nOn"),
    ] {
        window.click("Jedi Academy");
        // The list shows the change before the service answers.
        assert_eq!(window.checked("Jedi Academy"), Some(state));
        assert!(window.shows(summary) && window.shows(line));
        window.sent(&format!(
            r#"{{"cmd":"foundation","on":{state},"part":"ja"}}"#
        ));
        window.wait_until("the answer", |window| !window.ready().service.editing());
        run_for(&mut window.harness, QUIET);
        assert!(window.shows(summary) && window.shows(line));
    }
}

#[test]
fn the_folders_and_the_workshop_have_check_boxes_of_their_own() {
    let mut window = unfolded("setup-parts", "ok");
    assert!(window.shows("60 files\nOn") && window.shows("3 items\nOn"));
    for (title, part) in [
        ("Override folder", "override"),
        ("Steam Workshop", "workshop"),
    ] {
        window.click(title);
        assert_eq!(window.checked(title), Some(false), "{title}");
        window.sent(&format!(
            r#"{{"cmd":"foundation","on":false,"part":"{part}"}}"#
        ));
    }
    assert!(!window.shows(TSLRCM), "the items are folded at first");
}

#[test]
fn kotor_has_no_row_for_the_steam_workshop() {
    let mut window = Window::mods("setup-k1", "ok", K1);
    window.click("Game setup");
    assert!(window.shows("No files\nOn"), "{:#?}", window.words());
    assert!(!window.shows("Steam Workshop"));
}

#[test]
fn a_missing_jedi_academy_asks_for_its_folder() {
    let mut window = unfolded("setup-missing", "ja_missing");
    assert!(window.shows("Classic combat") && window.shows("Not installed"));
    assert_eq!(window.checked("Jedi Academy"), None);
    // The check box has no effect.
    window.click("Jedi Academy");
    window.never_sent(r#""op":"apply""#);
    // The system's own dialog is a real window, so the test asks for the
    // launcher's own one, as Couch Mode does.
    window.ready().couch = true;
    window.click("Choose folder");
    let typed = window.ready().typed.as_ref().map(|typed| typed.folder_for);
    assert!(typed == Some(FolderFor::Game(Game::Ja)));
    window.click("Cancel");
    window.ready().couch = false;
    // kjk refuses the folder, and Mods says why.
    let ctx = window.harness.ctx.clone();
    (window.ready()).game_folder_chosen(&ctx, Game::Ja, "/wrong".into());
    window.wait_for("kjk does not find Jedi Academy in that folder");
    assert!(window.shows("no game files in this folder"));
}

#[test]
fn a_workshop_item_turns_off_from_its_row_and_from_its_menu() {
    let mut window = items("setup-items");
    assert_eq!(item_rows(&window), [TSLRCM, SECOND, THIRD]);
    window.click(SECOND);
    assert_eq!(window.checked(SECOND), Some(false));
    assert!(window.shows("3 items · 1 off"));
    window.sent(r#"{"cmd":"workshop_item","item":"1834631667","on":false}"#);
    window.right_click(SECOND);
    window.click("Turn on");
    assert_eq!(window.checked(SECOND), Some(true));
    window.sent(r#"{"cmd":"workshop_item","item":"1834631667","on":true}"#);
}

#[test]
fn a_workshop_item_moves_with_its_menu() {
    let mut window = items("setup-move");
    let (a, b, c) = (TSLRCM, SECOND, THIRD);
    // Each case is the item, what the player picks, the order after it, and
    // the place that the service gets.
    let cases = [
        (a, "Move down", [b, a, c], r#"{"after":"1834631667"}"#),
        (c, "Move up", [b, c, a], r#"{"after":"1834631667"}"#),
        (a, "Move to top", [a, b, c], r#""top""#),
        (a, "Move to bottom", [b, c, a], r#"{"after":"485877875"}"#),
    ];
    for (item, pick, expected, to) in cases {
        window.right_click(item);
        window.click(pick);
        assert_eq!(item_rows(&window), expected, "{item} {pick}");
        window.sent(&format!(r#""to":{to}}}"#));
        window.wait_until("the answer", |window| !window.ready().service.editing());
        run_for(&mut window.harness, QUIET);
        assert_eq!(item_rows(&window), expected, "{item} {pick}, answered");
    }
    // The first item cannot go further up.
    window.right_click(b);
    let sent = window.log().matches("workshop_move").count();
    window.click("Move up");
    run_for(&mut window.harness, QUIET);
    assert_eq!(window.log().matches("workshop_move").count(), sent);
}

#[test]
fn a_workshop_item_drops_only_among_the_items() {
    let mut window = items("setup-drag");
    let at = |window: &Window, words: &str| find(&window.harness, words);
    // Far below the items the item goes to the bottom of the items, and far
    // above them to the top.
    let first = at(&window, TSLRCM);
    window.drag(first, first + egui::vec2(0.0, 300.0));
    assert_eq!(item_rows(&window), [SECOND, THIRD, TSLRCM]);
    window.sent(r#"{"cmd":"workshop_move","item":"485537937","to":{"after":"485877875"}}"#);
    let handle = at(&window, &format!("Menu of {THIRD}"));
    window.drag(handle, handle - egui::vec2(0.0, 200.0));
    assert_eq!(item_rows(&window), [THIRD, SECOND, TSLRCM]);
    window.sent(r#"{"cmd":"workshop_move","item":"485877875","to":"top"}"#);
    window.never_sent(r#""cmd":"move""#);
}

#[test]
fn the_keyboard_opens_the_menu_of_a_workshop_item() {
    let mut window = items("setup-keys");
    let handle = |window: &mut Window| {
        let ring = &window.ready().nav.prev;
        // The Steam Workshop has a check box and a row, and each item has a
        // row and a handle.
        let ids: Vec<egui::Id> = ring.iter().map(|entry| entry.id).collect();
        ids
    };
    let ring = handle(&mut window);
    window.right_click(TSLRCM);
    window.key(egui::Key::Escape);
    let at = find(&window.harness, &format!("Menu of {TSLRCM}"));
    let grip = (window.ready().nav.prev.iter())
        .find(|entry| entry.rect.contains(at) && entry.rect.width() < 40.0)
        .map(|entry| entry.id)
        .expect("the handle is in the focus ring");
    assert!(ring.contains(&grip));
    window.harness.ctx.memory_mut(|m| m.request_focus(grip));
    window.settle();
    window.key(egui::Key::Enter);
    assert!(window.shows("Open Steam page"));
    // The first item has the focus, and Down goes to the next one that
    // works, because the item is at the top already.
    window.key(egui::Key::ArrowDown);
    window.key(egui::Key::Enter);
    assert_eq!(item_rows(&window), [SECOND, TSLRCM, THIRD]);
    assert!(!window.shows("Open Steam page"));
    let focus = window.harness.ctx.memory(|m| m.focused());
    assert_eq!(focus, Some(grip), "the handle has the focus again");
}

#[test]
fn the_menu_opens_the_page_of_a_workshop_item() {
    let mut window = items("setup-page");
    window.right_click(SECOND);
    let at = find(&window.harness, "Open Steam page");
    // A real window opens the page in the browser. The test only reads the
    // request for it, which is there for one frame.
    click(&mut window.harness, at, egui::PointerButton::Primary);
    window.harness.step();
    let page = "https://steamcommunity.com/sharedfiles/filedetails/?id=1834631667";
    let output = &window.harness.output().platform_output;
    assert!(
        (output.commands.iter()).any(|command| matches!(
            command,
            egui::OutputCommand::OpenUrl(open) if open.url == page
        )),
        "{:?}",
        output.commands
    );
}

#[test]
fn a_controller_reaches_every_row_of_game_setup() {
    let mut window = items("setup-pad");
    let wanted = [
        "Game setup",
        "Jedi Academy",
        "Override folder",
        "Steam Workshop",
        "Steam Workshop items",
        TSLRCM,
        &format!("Menu of {TSLRCM}"),
        THIRD,
    ];
    for words in wanted {
        let at = find(&window.harness, words);
        let ring = &window.ready().nav.prev;
        let there = ring
            .iter()
            .any(|entry| entry.rect.center().distance(at) < 1.0);
        assert!(there, "{words} is not in the focus ring");
    }
}
