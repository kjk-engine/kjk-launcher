//! What the Game setup rows say, checked without a window.

use super::*;
use crate::mod_list::Chip;
use crate::service::view::ModRow;

/// The rows and the `setup` block of a KOTOR II profile, in the shape in
/// which kjk sends them. The Steam Workshop has the items a, b and c, and
/// the mods x and y need Jedi Academy.
fn tsl() -> Listing {
    let layer =
        |name: &str, kind: &str| serde_json::json!({ "name": name, "kind": kind, "enabled": true });
    let item = |id: &str| serde_json::json!({ "id": id, "on": true, "loads": true, "place": 1 });
    serde_json::from_value(serde_json::json!({
        "game": "tsl",
        "mods": [
            layer("install", "install"),
            layer("override", "override"),
            layer("workshop", "workshop"),
            layer("x", "mod_folder"),
            layer("y", "mod_folder"),
            layer("z", "mod_folder"),
        ],
        "setup": {
            "game": { "game": "tsl", "installed": true, "combat_mode": null },
            "jedi_academy": { "installed": true, "on": true, "state": "on", "mods": ["x", "y"] },
            "override": { "on": true, "files": 60 },
            "workshop": { "supported": true, "on": true, "items": [item("a"), item("b"), item("c")] },
        },
    }))
    .expect("the list reads")
}

fn setup(listing: &mut Listing) -> &mut Setup {
    listing.setup.as_mut().expect("a setup block")
}

/// The lines below the Game setup row as one short word each.
fn shown(listing: &Listing, parts: bool, items: bool) -> String {
    (lines(listing, Unfolded { parts, items }).iter())
        .map(|line| match line {
            Line::Part(part) => part.title("KOTOR II").to_string(),
            Line::Item(index) => super::items(listing)[*index].id.clone(),
            _ => panic!("{line:?} is no line of Game setup"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn game_setup_shows_the_parts_that_the_service_names() {
    let new = tsl();
    let mut kotor = tsl();
    setup(&mut kotor).workshop = WorkshopSetup::default();
    // An older kjk sends no `setup`.
    let mut old = tsl();
    old.setup = None;
    // kjk makes the layer of the Workshop only when the player changes it.
    let mut no_layer = tsl();
    no_layer.mods.retain(|row| row.kind != "workshop");
    let mut duels = tsl();
    duels.mods.push(ModRow {
        kind: "movie_duels".into(),
        ..ModRow::default()
    });
    let all = "KOTOR II, Jedi Academy, Override folder, Steam Workshop";
    let cases = [
        (&new, false, true, ""),
        (&new, true, false, all),
        (&new, true, true, &format!("{all}, a, b, c")),
        (&no_layer, true, false, all),
        (
            &kotor,
            true,
            true,
            "KOTOR II, Jedi Academy, Override folder",
        ),
        (&duels, true, false, &format!("{all}, Movie Duels")),
        (
            &old,
            true,
            true,
            "KOTOR II, Override folder, Steam Workshop",
        ),
    ];
    for (listing, parts, items, expected) in cases {
        assert_eq!(shown(listing, parts, items), expected);
    }
}

#[test]
fn the_folded_row_names_what_is_on_and_the_combat() {
    let ready = "KOTOR II, Jedi Academy, Override folder, Steam Workshop";
    let without = "KOTOR II, Override folder, Steam Workshop";
    type Change = fn(&mut Listing);
    let cases: [(Change, &str, State); 6] = [
        (|_| {}, ready, State::Ready),
        (
            |list| set_part(list, Part::JediAcademy, false),
            without,
            State::Classic,
        ),
        (
            |list| setup(list).jedi_academy.state = AcademyState::Missing,
            without,
            State::Classic,
        ),
        (
            |list| {
                set_part(list, Part::Override, false);
                set_part(list, Part::Workshop, false);
            },
            "KOTOR II, Jedi Academy",
            State::Ready,
        ),
        (
            |list| {
                list.health.state = "cant_start".into();
                set_part(list, Part::JediAcademy, false);
            },
            without,
            State::CantStart,
        ),
        // An older kjk does not say how it stands with Jedi Academy.
        (|list| list.setup = None, without, State::Ready),
    ];
    for (change, expected, state) in cases {
        let mut list = tsl();
        change(&mut list);
        assert_eq!(summary(&list, "KOTOR II"), expected);
        assert_eq!(State::of(&list), state, "{expected}");
    }
}

#[test]
fn the_jedi_academy_row_names_the_combat_mode() {
    let on = "Real-time combat and Jedi Academy assets.";
    let cases = [
        (AcademyState::On, None, on, "On"),
        (AcademyState::On, Some("ja"), on, "Real-time"),
        (AcademyState::On, Some("advanced"), on, "Advanced"),
        (
            AcademyState::On,
            Some("kjk.kotor.classic_rtwp"),
            on,
            "Classic combat",
        ),
        (AcademyState::On, Some("x"), on, "x"),
        (AcademyState::On, Some("gone"), on, "Other combat mode"),
        (
            AcademyState::Off,
            Some("ja"),
            "Classic combat is active.",
            "Classic combat",
        ),
        (
            AcademyState::Missing,
            None,
            "Not installed",
            "Classic combat",
        ),
    ];
    for (state, mode, line, tag) in cases {
        let mut list = tsl();
        setup(&mut list).jedi_academy.state = state;
        setup(&mut list).game.combat_mode = mode.map(str::to_string);
        assert_eq!(Part::JediAcademy.line(&list).as_deref(), Some(line));
        assert_eq!(Part::JediAcademy.tag(&list), tag, "{state:?} {mode:?}");
        assert_eq!(academy_missing(&list), state == AcademyState::Missing);
    }
}

#[test]
fn the_folders_say_what_is_in_them() {
    let files = [
        (0, "No files"),
        (1, "1 file"),
        (60, "60 files"),
        (1204, "1,204 files"),
        (1_000_000, "1,000,000 files"),
    ];
    for (files, expected) in files {
        let mut list = tsl();
        setup(&mut list).override_folder.files = files;
        assert_eq!(Part::Override.line(&list).as_deref(), Some(expected));
    }
    let items = [
        ("", 3, "3 items"),
        ("a", 3, "3 items · 1 off"),
        ("abc", 3, "3 items · 3 off"),
        ("", 1, "1 item"),
        ("", 0, "No items"),
    ];
    for (off, there, expected) in items {
        let mut list = tsl();
        setup(&mut list).workshop.items.truncate(there);
        for id in off.chars() {
            set_item(&mut list, &id.to_string(), false);
        }
        assert_eq!(Part::Workshop.line(&list).as_deref(), Some(expected));
    }
    let tags = [
        (Part::Game, "Required"),
        (Part::Override, "On"),
        (Part::Workshop, "On"),
    ];
    for (part, expected) in tags {
        assert_eq!(part.tag(&tsl()), expected);
        assert_eq!(part.line(&tsl()).is_none(), part == Part::Game);
    }
}

#[test]
fn the_card_asks_about_the_files_in_the_override_folder() {
    let asks = |game: &str, on: bool, files: usize| {
        let mut list = tsl();
        list.game = game.into();
        setup(&mut list).override_folder = OverrideSetup { on, files };
        override_question(&list)
    };
    let shown = [
        ("tsl", 60, "Your KOTOR II folder has 60 Override files."),
        ("k1", 1, "Your KOTOR folder has 1 Override file."),
        (
            "tsl",
            1204,
            "Your KOTOR II folder has 1,204 Override files.",
        ),
    ];
    for (game, files, expected) in shown {
        let [first, second] = asks(game, true, files).expect("a question");
        assert_eq!(first, expected);
        let folder = if game == "k1" { "KOTOR" } else { "KOTOR II" };
        assert_eq!(second, format!("kjk can load these files or leave them out. It never changes or deletes files in your {folder} folder."));
    }
    assert_eq!(asks("tsl", true, 0), None, "an empty folder");
    assert_eq!(asks("tsl", false, 60), None, "a folder that is off");
    let mut old = tsl();
    old.setup = None;
    assert_eq!(override_question(&old), None, "an older kjk");
}

#[test]
fn a_switch_shows_before_the_service_answers() {
    // The mod y is off, so nothing pauses it, and z does not need Jedi
    // Academy.
    let mut list = tsl();
    list.mods[4].enabled = false;
    let paused = |list: &Listing| -> Vec<String> {
        (list.mods.iter())
            .filter(|row| row.paused.as_deref() == Some(NEEDS))
            .map(|row| row.name.clone())
            .collect()
    };
    for (part, key) in [
        (Part::JediAcademy, "ja"),
        (Part::Override, "override"),
        (Part::Workshop, "workshop"),
    ] {
        assert_eq!(part.key(), Some(key));
        set_part(&mut list, part, false);
        assert!(!part.on(&list), "{part:?}");
        let expected: &[&str] = match part {
            Part::JediAcademy => &["x"],
            _ => &[],
        };
        assert_eq!(paused(&list), expected, "{part:?}");
        set_part(&mut list, part, true);
        assert!(part.on(&list), "{part:?}");
        assert!(paused(&list).is_empty());
    }
    assert_eq!((Part::Game.key(), Part::MovieDuels.key()), (None, None));
    // An older kjk has only the layers.
    let mut old = tsl();
    old.setup = None;
    set_part(&mut old, Part::Override, false);
    assert!(!Part::Override.on(&old) && Part::Workshop.on(&old));
}

#[test]
fn turning_on_a_missing_jedi_academy_does_not_bring_mods_back() {
    let mut list = tsl();
    list.mods[3].paused = Some(NEEDS.into());
    setup(&mut list).jedi_academy.state = AcademyState::Missing;
    set_part(&mut list, Part::JediAcademy, true);
    assert!(academy_missing(&list));
    assert_eq!(list.mods[3].paused.as_deref(), Some(NEEDS));
}

#[test]
fn only_the_first_thirty_items_that_are_on_load() {
    let mut list = tsl();
    setup(&mut list).workshop.items = (0..32)
        .map(|id| WorkshopItem {
            id: id.to_string(),
            on: true,
            ..WorkshopItem::default()
        })
        .collect();
    let left = |list: &Listing| -> Vec<String> {
        let workshop = &list.setup.as_ref().unwrap().workshop;
        (workshop.items.iter())
            .filter(|item| left_out(workshop, item))
            .map(|item| item.id.clone())
            .collect()
    };
    set_part(&mut list, Part::Workshop, true);
    assert_eq!(left(&list), ["30", "31"]);
    set_item(&mut list, "4", false);
    assert_eq!(left(&list), ["31"]);
    let mut order = item_order(&list);
    order.rotate_right(1);
    reorder_items(&mut list, &order);
    assert_eq!(item_order(&list), order);
    assert_eq!(left(&list), ["30"]);
    // While the Steam Workshop is off, no item loads, and the rows do not
    // say it one by one.
    set_part(&mut list, Part::Workshop, false);
    assert!(items(&list).iter().all(|item| !item.loads));
    assert!(left(&list).is_empty());
}

#[test]
fn an_item_without_a_title_shows_its_number() {
    let mut item = WorkshopItem {
        id: "1834631667".into(),
        ..WorkshopItem::default()
    };
    assert_eq!(item.title(), "Workshop item 1834631667");
    item.title = Some("TSLRCM".into());
    assert_eq!(item.title(), "TSLRCM");
    assert_eq!(
        item.page(),
        "https://steamcommunity.com/sharedfiles/filedetails/?id=1834631667"
    );
}

/// The mods x and y need Jedi Academy, and z does not.
#[test]
fn a_mod_waits_only_for_a_jedi_academy_that_is_off_or_missing() {
    let paused = |name: &str, code: &str| ModRow {
        name: name.into(),
        paused: Some(code.into()),
        ..ModRow::default()
    };
    let cases = [
        (AcademyState::Off, "x", NEEDS, true),
        (AcademyState::Missing, "x", NEEDS, true),
        (AcademyState::On, "x", NEEDS, false),
        // Another problem pauses the mod.
        (AcademyState::Off, "x", "M109", false),
        // The mod waits for another mod.
        (AcademyState::Off, "z", NEEDS, false),
    ];
    for (state, name, code, expected) in cases {
        let mut list = tsl();
        setup(&mut list).jedi_academy.state = state;
        let row = paused(name, code);
        let issue = Issue {
            code: code.into(),
            paused: Some(name.into()),
            ..Issue::default()
        };
        assert_eq!(waits(&list, &row), expected, "{state:?} {name} {code}");
        assert_eq!(waits_in(&list, &issue), expected, "{state:?} {name} {code}");
        let chip = Chip::of(&list, &row).map(Chip::label);
        assert_eq!(chip == Some("Needs Jedi Academy"), expected, "{chip:?}");
    }
    let mut old = tsl();
    old.setup = None;
    assert!(!waits(&old, &paused("x", NEEDS)), "an older kjk");
}

#[test]
fn a_switch_of_jedi_academy_says_how_many_mods_it_touched() {
    let cases = [
        (false, 0, 0, None),
        (
            false,
            1,
            0,
            Some("Turned off Jedi Academy. 1 mod is paused."),
        ),
        (
            false,
            2,
            0,
            Some("Turned off Jedi Academy. 2 mods are paused."),
        ),
        (true, 0, 0, None),
        (true, 0, 1, Some("Turned on Jedi Academy. 1 mod is back.")),
        (true, 0, 2, Some("Turned on Jedi Academy. 2 mods are back.")),
    ];
    for (on, pauses, resumes, words) in cases {
        let switch = PartSwitch {
            profile: "default-tsl".into(),
            part: "ja".into(),
            on,
            pauses,
            resumes,
        };
        assert_eq!(switch_words(&switch).as_deref(), words);
    }
}
