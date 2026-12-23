//! Mods that wait for Jedi Academy. In the profile of KOTOR II, "Saber Forms
//! Expanded" and "Dueling Hilts" need it.

use super::*;
use crate::service::Query;

/// The mods whose row has the chip `Needs Jedi Academy`.
fn waiting(window: &Window) -> Vec<String> {
    (window.words().windows(2))
        .filter(|words| words[1] == "Needs Jedi Academy")
        .map(|words| words[0].clone())
        .collect()
}

const BOTH: [&str; 2] = ["Saber Forms Expanded", "Dueling Hilts"];

/// Opens the alert card.
fn open_card(window: &mut Window) {
    let bar = (window.words().into_iter())
        .find(|words| words.contains("1 of 2 · Show"))
        .expect("the alert bar");
    window.click(&bar);
}

#[test]
fn the_card_turns_jedi_academy_on_and_the_mods_come_back() {
    let mut window = Window::mods("waits-off", "ja_off", TSL);
    assert_eq!(waiting(&window), BOTH);
    open_card(&mut window);
    for words in [
        "Paused",
        "\"Saber Forms Expanded\" is paused while Jedi Academy is off.",
        "kjk pauses \"Saber Forms Expanded\", and the game starts without it.",
    ] {
        assert!(window.shows(words), "{words}: {:#?}", window.words());
    }
    assert!(!window.shows("Choose folder"));
    window.click("Turn on Jedi Academy");
    window.sent(r#"{"cmd":"foundation","on":true,"part":"ja"}"#);
    window.wait_for("Turned on Jedi Academy. 2 mods are back.");
    window.wait_until("both mods load", |window| {
        waiting(window).is_empty() && !window.shows("· Show")
    });
}

#[test]
fn turning_jedi_academy_off_names_how_many_mods_wait() {
    let mut window = Window::mods("waits-notice", "ok", TSL);
    let notice = "Turned off Jedi Academy. 2 mods are paused.";
    assert!(waiting(&window).is_empty());
    window.click("Game setup");
    window.click("Jedi Academy");
    window.wait_for(notice);
    window.wait_until("both mods wait", |window| waiting(window) == BOTH);
    // The alert bar moves the rows down in the next frame.
    window.settle();
    // The notice goes when the player turns Jedi Academy on again, and the
    // one about the mods that are back takes its place.
    window.click("Jedi Academy");
    assert!(!window.shows(notice));
    window.wait_for("Turned on Jedi Academy. 2 mods are back.");
}

#[test]
fn a_switch_that_touches_no_mod_shows_no_notice() {
    let mut window = Window::mods("waits-none", "ok", TSL);
    window.click("Game setup");
    window.click("Override folder");
    window.sent(r#""part":"override""#);
    window.answered();
    assert!(!window.shows("Turned off"), "{:#?}", window.words());
}

#[test]
fn the_card_asks_for_the_folder_of_a_missing_jedi_academy() {
    let mut window = Window::mods("waits-missing", "ja_missing", TSL);
    open_card(&mut window);
    assert!(window.shows("needs Jedi Academy, and kjk cannot find it."));
    assert!(window.shows("Turn off \"Saber Forms Expanded\""));
    assert!(!window.shows("Turn on Jedi Academy"));
    window.ready().couch = true;
    // On Linux, the button moves when "Type a path" beside it goes away.
    window.settle();
    window.click("Choose folder");
    assert_eq!(window.typed_for(), Some(PathFor::Game(Game::Ja)));
}

#[test]
fn a_plan_says_which_mods_it_pauses() {
    let mut window = Window::mods("waits-plan", "plan_ja", TSL);
    window.wait_for("Claude Code wants to make 2 changes");
    let outcome = "This pauses \"Saber Forms Expanded\" and \"Dueling Hilts\". After these changes, the game can start with \"Default\", and kjk pauses 2 mods.";
    assert!(window.shows(outcome), "{:#?}", window.words());
    window.click("Show details");
    for words in [
        "Turn off Jedi Academy.",
        "Turn off the Steam Workshop item \"The Sith Lords Restored Content Mod (TSLRCM)\".",
        "workshop off 485537937",
    ] {
        assert!(window.shows(words), "{words}: {:#?}", window.words());
    }
}

#[test]
fn the_add_sheet_warns_about_a_mod_that_will_wait() {
    let new = "\"Duel Arena\" needs Jedi Academy,";
    for (mode, warning) in [
        ("ok", None),
        (
            "ja_off",
            Some(
                "which is off in this profile. kjk pauses the mod until you turn Jedi Academy on.",
            ),
        ),
        (
            "ja_missing",
            Some("and kjk cannot find it on this computer."),
        ),
    ] {
        let mut window = Window::mods(&format!("waits-add-{mode}"), mode, TSL);
        window.ready().add_files(vec!["/mods/duel.zip".into()]);
        window.wait_until("the dry run", |window| {
            window.shows("Add \"Duel Arena\"") && !window.ready().service.asking(Query::DryRun)
        });
        window.settle();
        match warning {
            Some(words) => {
                assert!(
                    window.shows(&format!("{new} {words}")),
                    "{:#?}",
                    window.words()
                );
                assert!(!window.shows("No new warnings."));
            }
            None => assert!(window.shows("No new warnings.") && !window.shows(new)),
        }
    }
}

#[test]
fn an_add_that_restores_files_says_so_and_checks_the_mods_again() {
    let mut window = Window::mods("waits-restored", "ok", K1);
    window.wait_for("Files missing");
    window.wait_until("the full check", |window| {
        window.log().matches(r#""op":"check""#).count() == 1
    });
    window.ready().add_files(vec!["/mods/hk-voice.zip".into()]);
    window.wait_for("kjk puts the missing files of \"HK Voice\" back into the library.");
    assert!(window.shows("Restore \"HK Voice\""));
    window.click("Restore mod");
    window.wait_for("kjk put the missing files of \"HK Voice\" back.");
    window.wait_until("the row is as before", |window| {
        !window.shows("Files missing")
    });
    window.wait_until("a second full check", |window| {
        window.log().matches(r#""op":"check""#).count() == 2
    });
}

#[test]
fn the_alert_dot_is_grey_only_for_a_mod_that_waits() {
    // In KOTOR's profile, the files of a mod are missing.
    for (name, mode, game, color) in [
        ("off", "ja_off", TSL, theme::INK_FAINT),
        ("missing", "ja_missing", TSL, theme::INK_FAINT),
        ("files", "ok", K1, theme::ERROR),
    ] {
        let mut window = Window::mods(&format!("waits-dot-{name}"), mode, game);
        let listing = (window.ready().service.view().listing.clone()).unwrap();
        let first = crate::mod_list::alert_order(&listing)[0];
        let dot = mods_list::issue_color(&listing, &listing.issues[first]);
        assert_eq!(dot, color, "{name}");
    }
}
