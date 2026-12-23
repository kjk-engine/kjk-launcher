//! The Mods tab with a controller: the typed paths that replace the system's
//! file dialogs in Couch Mode, the rows that take the focus, and the Y
//! button that turns the selected mods on and off.

use super::offscreen::play_pad;
use super::*;
use crate::pad::NavDir;

pub(super) const DOWN: PadAction = PadAction::Move(NavDir::Down);
const UP: PadAction = PadAction::Move(NavDir::Up);

/// The Mods tab in Couch Mode.
pub(super) fn couch(name: &str) -> Window {
    let mut window = Window::mods(name, "ok", K1);
    window.ready().couch = true;
    window.settle();
    window
}

/// Opens the profile menu and picks the line `words`.
pub(super) fn pick_in_profile_menu(window: &mut Window, words: &str) {
    window.ready().mods.profile_menu = true;
    window.settle();
    window.click(words);
}

pub(super) fn pick_in_add_menu(window: &mut Window, words: &str) {
    window.click("Add");
    window.wait_for(words);
    window.click(words);
}

pub(super) fn change_library(window: &mut Window) {
    window.ready().open_page(settings::Page::Mods);
    window.wait_for("Keep downloads");
    window.click("Change");
}

/// Gives the focus to the control named `words`, which is the smallest one
/// there.
pub(super) fn focus_on(window: &mut Window, words: &str) {
    let at = find(&window.harness, words);
    let entry = (window.ready().nav.prev.iter())
        .filter(|entry| entry.rect.contains(at))
        .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()));
    let id = entry
        .unwrap_or_else(|| panic!("the focus cannot reach {words}"))
        .id;
    window.harness.ctx.memory_mut(|m| m.request_focus(id));
    window.settle();
}

/// The words of the controls that the D-pad can reach now.
pub(super) fn reachable(window: &mut Window) -> Vec<String> {
    let ring: Vec<egui::Rect> = (window.ready().nav.prev.iter())
        .map(|entry| entry.rect)
        .collect();
    (labels(&window.harness).into_iter())
        .filter(|(_, at, clicks)| *clicks && ring.iter().any(|rect| rect.contains(*at)))
        .map(|(words, ..)| words)
        .collect()
}

#[test]
fn a_controller_stays_in_an_open_menu_and_returns_to_its_button() {
    let mut window = couch("pad-menu");
    focus_on(&mut window, "Add");
    window.pad(PadAction::Confirm);
    window.wait_for("Choose folder");
    let items = [
        "Choose file",
        "Or drop here",
        "Choose folder",
        "Open library",
    ];
    assert_eq!(reachable(&mut window), items);
    // The shoulder buttons do not leave the tab under the menu.
    window.pad(PadAction::NextTab);
    assert!(window.ready().tab == Tab::Mods);
    window.pad(PadAction::Back);
    assert!(!window.shows("Choose folder") && window.ready().tab == Tab::Mods);
    window.pad(PadAction::Confirm);
    window.wait_for("Choose folder");
    window.pad(DOWN);
    window.pad(PadAction::Confirm);
    assert_eq!(window.typed_for(), Some(PathFor::ModFolder));
    window.pad(PadAction::Back);
    window.pad(PadAction::Confirm);
    window.wait_for("Choose folder");
}

#[test]
fn an_open_menu_stays_open_when_the_full_check_starts_and_ends() {
    let mut window = Window::mods("menu-check", "slow_check", K1);
    window.wait_until("the first check", |window| {
        !window.ready().service.checking() && window.log().contains(r#""op":"check""#)
    });
    // The change makes the check old, so the next check starts soon.
    window.click("Bigger Blasters");
    window.key(egui::Key::Space);
    window.answered();
    window.click("Add");
    window.wait_for("Choose folder");
    for checking in [true, false] {
        window.wait_until("the full check", |window| {
            window.shows("Checking") == checking
        });
        assert!(window.shows("Choose folder"), "checking: {checking}");
    }
}

/// Opens one dialog for a typed path.
pub(super) type Opens = fn(&mut Window);

/// A dialog for a typed path: what opens it, its title, its main button,
/// what the player types, and two parts of the request that kjk gets.
struct Typed {
    name: &'static str,
    open: Opens,
    title: &'static str,
    button: &'static str,
    typed: &'static str,
    request: [&'static str; 2],
}

/// Types the path of the file `name` in the window's folder into the open
/// dialog and presses A. The player first empties the field.
pub(super) fn type_path(window: &mut Window, name: &str) {
    window.ready().typed.as_mut().expect("the dialog").clear();
    window.settle();
    let path = window.dir.join(name);
    window.type_text(&path.display().to_string());
    window.pad(PadAction::Confirm);
}

/// The Mods tab in Couch Mode, with a mod and a profile file on the disk.
pub(super) fn with_files(name: &str) -> Window {
    let window = couch(name);
    fs::create_dir_all(window.dir.join("mod")).unwrap();
    for file in ["mod.zip", "old.kjkprofile"] {
        fs::write(window.dir.join(file), "").unwrap();
    }
    window
}

#[test]
fn couch_mode_asks_for_typed_paths_in_place_of_a_system_dialog() {
    let cases = [
        Typed {
            name: "file",
            open: |window| pick_in_add_menu(window, "Choose file"),
            title: "Add mod",
            button: "Add",
            typed: "mod.zip",
            request: [r#""op":"inspect""#, "/mod.zip\""],
        },
        Typed {
            name: "folder",
            open: |window| pick_in_add_menu(window, "Choose folder"),
            title: "Add mod",
            button: "Add",
            typed: "mod",
            request: [r#""op":"inspect""#, "/mod\""],
        },
        Typed {
            name: "import",
            open: |window| pick_in_profile_menu(window, "Import profile…"),
            title: "Import profile",
            button: "Import",
            typed: "old.kjkprofile",
            request: [r#""cmd":"profile_import""#, "/old.kjkprofile\""],
        },
        Typed {
            name: "export",
            open: |window| pick_in_profile_menu(window, "Export profile…"),
            title: "Export profile",
            button: "Export",
            typed: "new",
            request: [r#""op":"profile_export""#, "/new.kjkprofile\""],
        },
        Typed {
            name: "library",
            open: change_library,
            title: "Choose the new library folder",
            button: "Use this folder",
            typed: "mod",
            request: [r#""op":"folders""#, "/mod\""],
        },
        Typed {
            name: "unpacked",
            open: |window| {
                (window.ready()).add_files(vec!["/mods/secret.7z".into()]);
                window.wait_for("Choose folder");
                window.click("Choose folder");
            },
            title: "Choose the unpacked mod folder",
            button: "Use this folder",
            typed: "mod",
            request: [r#""op":"inspect""#, "/mod\""],
        },
    ];
    for case in cases {
        let name = case.name;
        let mut window = with_files(&format!("typed-{name}"));
        (case.open)(&mut window);
        for words in [case.title, case.button, "Cancel"] {
            let there = window.shows(words);
            assert!(there, "{name}: {words}: {:#?}", window.words());
        }
        type_path(&mut window, case.typed);
        assert_eq!(window.typed_for(), None, "{name}: {:#?}", window.words());
        window.wait_until(name, |window| {
            let log = window.log();
            let mut lines = log.lines();
            lines.any(|line| case.request.iter().all(|part| line.contains(part)))
        });
    }
}

#[test]
fn a_wrong_typed_path_keeps_the_dialog_open_and_says_why() {
    let import: Opens = |window| pick_in_profile_menu(window, "Import profile…");
    let export: Opens = |window| pick_in_profile_menu(window, "Export profile…");
    let add: Opens = |window| pick_in_add_menu(window, "Choose file");
    let cases = [
        ("add", add, "none.zip", "There is no file or folder at"),
        ("import", import, "none.kjkprofile", "There is no file at"),
        ("import-zip", import, "mod.zip", "ends in .kjkprofile"),
        ("import-folder", import, "kjk", "There is no file at"),
        ("export", export, "old", "\"old.kjkprofile\" already exists"),
        ("export-none", export, "none/new", "There is no folder at"),
        ("export-folder", export, "kjk", "is a folder"),
    ];
    for (name, open, typed, why) in cases {
        let mut window = with_files(&format!("wrong-{name}"));
        open(&mut window);
        type_path(&mut window, typed);
        assert!(window.shows(why), "{name}: {:#?}", window.words());
        assert!(window.typed_for().is_some(), "{name}");
        // B closes the dialog, and kjk gets no request.
        window.pad(PadAction::Back);
        assert_eq!(window.typed_for(), None, "{name}");
        for request in ["inspect", "profile_import", "profile_export"] {
            window.never_sent(request);
        }
    }
}

#[test]
fn with_the_keyboard_a_wrong_path_can_be_corrected_after_enter() {
    let mut window = with_files("wrong-enter");
    window.ready().couch = false;
    window.ready().type_path(PathFor::ModFiles);
    window.settle();
    let half = window.dir.join("mo").display().to_string();
    window.type_text(&half);
    window.key(egui::Key::Enter);
    assert!(window.shows("There is no file or folder at"));
    window.type_text("d");
    window.key(egui::Key::Enter);
    window.sent(r#""op":"inspect""#);
}

const MODS: [&str; 4] = ["K1 Community Patch", "Bigger Blasters", "HK Voice", "Robes"];

/// Presses Down until the row of the mod `title` has the focus.
pub(super) fn go_to(window: &mut Window, title: &str) {
    for _ in 0..40 {
        if window.selected() == [title] {
            return;
        }
        window.pad(DOWN);
    }
    panic!("Down never reaches {title}: {:#?}", window.words());
}

/// The mod whose row has the focus.
fn focused(window: &mut Window) -> Option<String> {
    let focused = window.harness.ctx.memory(|m| m.focused())?;
    let rect = (window.ready().nav.prev.iter())
        .find(|entry| entry.id == focused)
        .map(|entry| entry.rect)?;
    MODS.iter()
        .filter(|title| window.shows(title))
        .find(|title| {
            let all = labels(&window.harness);
            let mut rows = all
                .iter()
                .filter(|(label, _, clicks)| label == *title && *clicks);
            rows.any(|(_, at, _)| rect.expand(1.0).contains(*at))
        })
        .map(|title| title.to_string())
}

#[test]
fn y_turns_the_selected_mod_off_and_on() {
    let mut window = Window::mods("pad-switch", "ok", K1);
    assert!(!window.shows("Turn off mod"), "no hint with the mouse");
    go_to(&mut window, "Bigger Blasters");
    assert_eq!(window.checked("Bigger Blasters"), Some(true));
    for (hint, on, command) in [
        (
            "Turn off mod",
            false,
            r#""cmd":"disable","name":"bigger-blasters""#,
        ),
        (
            "Turn on mod",
            true,
            r#""cmd":"enable","name":"bigger-blasters""#,
        ),
    ] {
        assert!(window.shows(hint), "{:#?}", window.words());
        window.pad(PadAction::ActionY);
        assert_eq!(window.checked("Bigger Blasters"), Some(on));
        window.sent(command);
    }
}

#[test]
fn y_still_opens_the_versions_on_play() {
    let mut window = Window::mods("pad-versions", "ok", K1);
    window.ready().open_tab(Tab::Play);
    window.pad(PadAction::ActionY);
    assert!(window.ready().version_menu_open);
}

#[test]
fn with_the_keyboard_the_arrow_keys_move_the_selection_and_no_row_has_the_focus() {
    let mut window = Window::mods("keys-as-before", "ok", K1);
    window.click("Bigger Blasters");
    window.key(egui::Key::ArrowDown);
    assert_eq!(window.selected(), ["HK Voice"]);
    let row = find(&window.harness, "HK Voice");
    let mut ring = window.ready().nav.prev.iter();
    assert!(!ring.any(|entry| entry.rect.contains(row)));
    window.key(egui::Key::ArrowUp);
    window.key(egui::Key::Space);
    assert_eq!(window.checked("Bigger Blasters"), Some(false));
}

#[test]
fn y_switches_all_selected_mods() {
    let mut window = Window::mods("pad-switch-all", "ok", K1);
    go_to(&mut window, "Bigger Blasters");
    window.ready().mods.selection.toggle("k1cp");
    window.settle();
    assert!(window.shows("Turn off 2 mods"), "{:#?}", window.words());
    window.pad(PadAction::ActionY);
    for title in ["K1 Community Patch", "Bigger Blasters"] {
        assert_eq!(window.checked(title), Some(false), "{title}");
    }
}

#[test]
fn y_changes_only_the_selected_mods_that_the_player_sees() {
    // What hides Bigger Blasters, which stays selected, and whether K1
    // Community Patch still shows. The search finds one of its files.
    let hides: [(&str, bool, Opens); 3] = [
        ("search", true, |window| {
            window.ready().mods.filter.search = "vandar".into();
            window.wait_until("the search in the files", |window| {
                !window.ready().mods.filter.file_matches.is_empty()
            });
        }),
        ("filter", false, |window| {
            window.ready().mods.filter.only = Some(crate::mod_list::Only::Off)
        }),
        ("fold", true, |window| {
            let folds = &mut window.ready().config.mods_folded;
            let folded = folds.entry("restored".into()).or_default();
            folded.insert(crate::mod_list::NO_GROUP.into());
        }),
    ];
    for (name, left, hide) in hides {
        let mut window = Window::mods(&format!("pad-hidden-{name}"), "ok", K1);
        go_to(&mut window, "Bigger Blasters");
        assert!(window.shows("Turn off mod"), "{name}");
        // The first mod is in a group of its own, which stays unfolded. The
        // focus is outside the list, so that it selects no other mod.
        window.ready().mods.selection.toggle("k1cp");
        focus_on(&mut window, "Filter");
        hide(&mut window);
        window.settle();
        assert_eq!(window.selected().len(), 2, "{name}");
        assert_eq!(window.shows("Turn off mod"), left, "{name}");
        assert!(!window.shows("Turn off 2 mods"), "{name}");
        window.pad(PadAction::ActionY);
        if left {
            window.sent(r#""name":"k1cp""#);
        } else {
            window.never_sent(r#""name":"k1cp""#);
        }
        window.never_sent(r#""name":"bigger-blasters""#);
    }
}

#[test]
fn y_does_nothing_while_something_is_open() {
    let cases: [(&str, Opens); 8] = [
        ("menu", |window| window.click("Add")),
        ("sheet", |window| {
            window.ready().add_files(vec!["/mods/new.zip".into()])
        }),
        ("typed", |window| {
            window.ready().type_path(PathFor::ModFiles)
        }),
        ("name", |window| {
            let dialog = mods::NameDialog::New("New".into());
            window.ready().mods.dialog = Some(dialog);
        }),
        ("row-menu", |window| window.right_click("Bigger Blasters")),
        ("history", |window| {
            window.ready().open_pane(panes::Pane::History)
        }),
        ("search", |window| window.ready().mods.focus_search = true),
        ("settings", |window| window.ready().open_tab(Tab::Settings)),
    ];
    for (name, open) in cases {
        let mut window = Window::mods(&format!("pad-idle-{name}"), "ok", K1);
        go_to(&mut window, "Bigger Blasters");
        assert!(window.shows("Turn off mod"), "{name}");
        open(&mut window);
        window.settle();
        window.ready().input_mode = InputMode::Pad(PadKind::Xbox);
        window.settle();
        assert!(
            !window.shows("Turn off mod"),
            "{name}: {:#?}",
            window.words()
        );
        window.pad(PadAction::ActionY);
        window.never_sent(r#""cmd":"disable""#);
        assert_eq!(window.selected(), ["Bigger Blasters"], "{name}");
    }
}

/// The Mods tab in a window so low that its list scrolls, with the focus on
/// the first mod.
fn low(name: &str) -> Window {
    let mut window = Window::mods(name, "ok", K1);
    window.click("Game setup");
    window.harness.set_size(egui::vec2(800.0, 360.0));
    window.settle();
    go_to(&mut window, MODS[0]);
    window
}

#[test]
fn the_d_pad_walks_through_every_mod_of_a_list_that_scrolls() {
    let mut window = low("pad-walk");
    let back: Vec<&str> = MODS.into_iter().rev().collect();
    for (step, order) in [(DOWN, MODS.to_vec()), (UP, back)] {
        assert_eq!(window.selected(), [order[0]]);
        for title in &order[1..] {
            // The presses are as fast as a player can make them.
            let press = |window: &mut Window| {
                pad(&mut window.harness, vec![step]);
                window.harness.step();
                window.harness.step();
            };
            press(&mut window);
            if focused(&mut window).is_none() {
                // The header of a group is between two mods.
                press(&mut window);
            }
            assert_eq!(window.selected(), [*title]);
            assert_eq!(focused(&mut window).as_deref(), Some(*title));
        }
    }
}

#[test]
fn a_held_d_pad_reaches_the_last_mod_of_a_long_list() {
    let mut window = Window::mods("pad-hold", "ok", TSL);
    window.click("Game setup");
    window.click("Steam Workshop items");
    window.harness.set_size(egui::vec2(800.0, 360.0));
    window.settle();
    let mut selected = Vec::new();
    play_pad(&mut window.harness, "hold:down:300", |harness| {
        if let App::Ready(ready) = harness.state_mut() {
            selected.extend(ready.mods.selection.single().map(str::to_string));
        }
    });
    selected.dedup();
    let listing = window.ready().mods.seen.clone().unwrap();
    let all: Vec<&str> = listing.mods().map(|row| row.name.as_str()).collect();
    assert_eq!(selected, all);
}

/// The height of `words` in the window, or `None` when they scrolled away.
pub(super) fn height(window: &Window, words: &str) -> Option<f32> {
    let all = labels(&window.harness);
    let found = all.into_iter().find(|(label, ..)| label == words);
    found.map(|(_, at, _)| at.y)
}

#[test]
fn the_right_stick_scrolls_the_side_panel_or_the_list_and_never_both() {
    // The first case of each panel has the focus in the list, the second one
    // in the panel beside the list, and the third one in the panel over it.
    // The two words of a case are in the list and in the panel.
    let activity: Opens = |window| window.ready().show_side(inspector::Side::Activity);
    let inspector: Opens = |window| window.ready().show_side(inspector::Side::Inspector);
    let cases = [
        ("activity", 960.0, activity, None, "AI access", true),
        (
            "activity-focus",
            960.0,
            activity,
            Some("Pause AI"),
            "AI access",
            false,
        ),
        ("activity-over", 800.0, activity, None, "AI access", false),
        ("inspector", 960.0, inspector, None, "Needs", true),
        (
            "inspector-focus",
            960.0,
            inspector,
            Some("Conflicts"),
            "Needs",
            false,
        ),
        ("inspector-over", 800.0, inspector, None, "Needs", false),
    ];
    at_once(
        &cases,
        |(name, width, open, focus, in_panel, list_moves)| {
            let mut window = low(&format!("stick-{name}"));
            window.harness.set_size(egui::vec2(*width, 300.0));
            open(&mut window);
            window.settle();
            if let Some(words) = focus {
                focus_on(&mut window, words);
            }
            let heights = |window: &Window| ["Fixes", in_panel].map(|words| height(window, words));
            let before = heights(&window);
            window.ready().scroll_velocity = 300.0;
            for _ in 0..12 {
                window.harness.step();
            }
            let after = heights(&window);
            let moved = [before[0] != after[0], before[1] != after[1]];
            // Over the list, the panel is the only one on screen.
            let list = *width > theme::MODS_NARROW || *list_moves;
            assert_eq!(before[0].is_some(), list, "{name}: {:#?}", window.words());
            assert!(before[1].is_some(), "{name}: {:#?}", window.words());
            assert_eq!(
                moved,
                [*list_moves, !*list_moves],
                "{name}: {before:?} {after:?}"
            );
        },
    );
}

#[test]
fn a_list_that_scrolls_away_from_the_focus_takes_the_focus_along() {
    let mut window = low("pad-scroll");
    // The right stick is down until the row of the first mod is gone and
    // another mod has the focus.
    window.ready().scroll_velocity = 600.0;
    let moved = (0..60).any(|_| {
        window.harness.step();
        focused(&mut window).is_some_and(|now| now != MODS[0])
    });
    assert!(moved, "{:#?}", window.words());
    window.ready().scroll_velocity = 0.0;
    window.settle();
    let now = focused(&mut window).expect("a mod has the focus");
    assert_eq!(window.selected(), [now]);
}
