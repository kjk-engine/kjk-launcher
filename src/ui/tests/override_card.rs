//! The card that asks once for each game whether kjk loads the files that
//! were in the Override folder before. KOTOR II's folder has 60 files, and
//! KOTOR's folder is empty.

use super::*;

const CARD: &str = "Your KOTOR II folder has 60 Override files.";
const SKIP: &str = r#"{"cmd":"foundation","on":false,"part":"override"}"#;

/// The games whose card the player answered, as the settings file has them.
fn remembered(window: &mut Window) -> Vec<String> {
    let config = Config::load(&window.ready().paths);
    config.override_answered.into_iter().collect()
}

/// Waits for the reply to the change that the player made.
fn answered_by_service(window: &mut Window) {
    window.wait_until("the reply", |window| !window.ready().service.editing());
    window.settle();
}

#[test]
fn the_card_shows_until_the_player_answers_it_for_that_game() {
    for (name, game, answered, shows) in [
        ("first", TSL, &[] as &[&str], true),
        ("other-game", TSL, &[K1], true),
        ("answered", TSL, &[TSL], false),
        ("empty-folder", K1, &[], false),
    ] {
        let window = Window::visit(&format!("override-{name}"), "ok", game, answered);
        assert_eq!(window.shows("Override files."), shows, "{name}");
        assert_eq!(window.shows("Skip Override"), shows, "{name}");
        if shows {
            assert!(window.shows(CARD));
            assert!(window.shows("kjk can load these files or leave them out. It never changes or deletes files in your KOTOR II folder."));
        }
    }
}

#[test]
fn use_override_changes_nothing_and_is_remembered() {
    let mut window = Window::visit("override-use", "ok", TSL, &[]);
    window.click("Use Override");
    assert!(!window.shows(CARD));
    assert_eq!(remembered(&mut window), [TSL]);
    window.never_sent(r#""op":"apply""#);
}

#[test]
fn skip_override_turns_the_folder_off_in_the_profile_on_screen() {
    let mut window = Window::visit("override-skip", "ok", TSL, &[]);
    window.click("Skip Override");
    assert!(!window.shows(CARD));
    window.sent(SKIP);
    let request = window.log();
    let request = request.lines().find(|line| line.contains(SKIP)).unwrap();
    assert!(request.contains(r#""profile":"default-tsl""#), "{request}");
    answered_by_service(&mut window);
    assert_eq!(remembered(&mut window), [TSL]);
    // The card stays answered when the player turns the folder on again.
    window.click("Game setup");
    assert_eq!(window.checked("Override folder"), Some(false));
    window.click("Override folder");
    answered_by_service(&mut window);
    assert_eq!(window.checked("Override folder"), Some(true));
    assert!(!window.shows(CARD));
}

#[test]
fn a_skip_that_kjk_refuses_leaves_the_card_open() {
    let mut window = Window::visit("override-refused", "conflict", TSL, &[]);
    window.click("Skip Override");
    window.sent(SKIP);
    window.wait_for(CARD);
    assert!(remembered(&mut window).is_empty());
}

#[test]
fn only_the_check_box_of_the_folder_answers_the_card() {
    let mut window = Window::visit("override-box", "ok", TSL, &[]);
    window.click("Game setup");
    window.click("Jedi Academy");
    window.sent(r#""part":"ja""#);
    answered_by_service(&mut window);
    assert!(remembered(&mut window).is_empty() && window.shows(CARD));
    window.click("Override folder");
    window.sent(SKIP);
    answered_by_service(&mut window);
    assert_eq!(remembered(&mut window), [TSL]);
}

#[test]
fn the_card_comes_after_a_plan_and_before_the_alert_bar() {
    let mut window = Window::visit("override-plan", "plan_ja", TSL, &[]);
    window.wait_for("Claude Code wants to make 2 changes");
    assert!(!window.shows(CARD));
    let mut window = Window::visit("override-alert", "ja_off", TSL, &[]);
    assert!(window.shows(CARD) && !window.shows("1 of 2 · Show"));
    window.click("Use Override");
    assert!(window.shows("1 of 2 · Show"));
}

#[test]
fn the_card_comes_after_the_changes_made_while_the_launcher_was_closed() {
    let mut window = Window::visit("override-missed", "ok", TSL, &[]);
    assert!(window.shows(CARD));
    let ready = window.ready();
    let mut missed = ready.service.view().history.clone();
    missed[0].profiles = Some(vec!["default-tsl".into()]);
    ready.catch_up = missed;
    ready.config.last_seen_rev.clear();
    window.settle();
    assert!(window.shows("Claude Code") && !window.shows(CARD));
}
