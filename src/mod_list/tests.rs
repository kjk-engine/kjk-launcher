//! The list's decisions, checked without a window. Mod names are single
//! letters, so that an order reads as a word: "abcde".

use super::*;
use crate::service::view::{Group, Issue};

/// Game setup as one row.
const FOLDED: Unfolded = Unfolded {
    parts: false,
    items: false,
};

/// The names of a word's letters, such as `["a", "b"]` for "ab".
fn names(word: &str) -> Vec<String> {
    word.chars().map(|c| c.to_string()).collect()
}

fn set(word: &str) -> BTreeSet<String> {
    names(word).into_iter().collect()
}

fn word(names: &[String]) -> String {
    names.concat()
}

fn row(name: &str, kind: &str) -> ModRow {
    ModRow {
        name: name.into(),
        kind: kind.into(),
        enabled: true,
        ..ModRow::default()
    }
}

/// A profile with the game and its Override folder, then one mod for each
/// letter of `mods`, all turned on.
fn listing(mods: &str) -> Listing {
    let parts = [row("install", "install"), row("override", "override")];
    Listing {
        profile: "restored".into(),
        rev: 3,
        mods: parts
            .into_iter()
            .chain(names(mods).iter().map(|name| row(name, "mod_folder")))
            .collect(),
        ..Listing::default()
    }
}

fn issue(code: &str, mods: &str) -> Issue {
    Issue {
        code: code.into(),
        severity: if code.starts_with("M1") {
            "problem"
        } else {
            "warning"
        }
        .into(),
        mods: names(mods),
        ..Issue::default()
    }
}

fn group(name: &str, mods: &str) -> Group {
    Group {
        name: name.into(),
        mods: names(mods),
    }
}

/// The lines of `listing` as one short word each, such as "setup", "1a",
/// "[Fixes 2]" or "[No group 1]+" for a folded header.
fn shown(listing: &Listing, filter: &Filter, folded: &BTreeSet<String>, parts: bool) -> String {
    let open = Unfolded {
        parts,
        items: false,
    };
    let lines = Layout::new(Arc::new(listing.clone()), filter, folded, open).lines;
    (lines.lines.iter())
        .map(|line| match line {
            Line::Setup => "setup".to_string(),
            Line::Part(part) => part.title("install").to_string(),
            Line::Item(index) => format!("item {index}"),
            Line::Group {
                key, shown, folded, ..
            } => format!(
                "[{} {shown}]{}",
                group_title(key),
                if *folded { "+" } else { "" }
            ),
            Line::Mod { index, number } => format!("{number}{}", listing.mods[*index].name),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lines of `listing` with `filter` and nothing folded.
fn filtered(listing: &Listing, filter: &Filter) -> Lines {
    Layout::new(Arc::new(listing.clone()), filter, &BTreeSet::new(), FOLDED).lines
}

/// Plays `commands` on `order` the way kjk's service does: `top` puts a
/// mod first, and `after` puts it just after the named mod.
fn play(order: &[String], commands: &[Value]) -> Vec<String> {
    let mut order = order.to_vec();
    for command in commands {
        assert_eq!(command["cmd"], "move");
        let name = command["name"].as_str().unwrap().to_string();
        order.retain(|n| *n != name);
        let at = match &command["to"] {
            Value::String(top) if top == "top" => 0,
            to => {
                let after = to["after"].as_str().unwrap();
                order.iter().position(|n| n == after).unwrap() + 1
            }
        };
        order.insert(at, name);
    }
    order
}

#[test]
fn a_nudge_moves_each_run_of_selected_mods_one_row() {
    let cases = [
        ("b", true, "bacde"),
        ("a", true, "abcde"),
        ("ab", true, "abcde"),
        ("bd", true, "badce"),
        ("bc", true, "bcade"),
        ("bc", false, "adbce"),
        ("e", false, "abcde"),
        ("ae", false, "bacde"),
    ];
    for (selected, up, expected) in cases {
        let new = nudge(&names("abcde"), &set(selected), up);
        assert_eq!(word(&new), expected, "{selected} up {up}");
    }
}

#[test]
fn move_to_top_and_bottom_keep_the_selected_mods_in_their_order() {
    let cases = [
        ("bd", true, "bdace"),
        ("bd", false, "acebd"),
        ("a", true, "abcde"),
    ];
    for (selected, top, expected) in cases {
        let new = to_end(&names("abcde"), &set(selected), top);
        assert_eq!(word(&new), expected, "{selected} top {top}");
    }
}

#[test]
fn a_drop_puts_the_mods_above_the_row_under_the_pointer() {
    let cases = [
        ("b", Some("e"), "acdbe"),
        ("de", Some("a"), "deabc"),
        ("bc", Some("c"), "abcde"),
        ("bd", Some("c"), "abdce"),
        ("a", None, "bcdea"),
    ];
    for (selected, before, expected) in cases {
        let new = drop_at(&names("abcde"), &set(selected), before);
        assert_eq!(word(&new), expected, "{selected} before {before:?}");
    }
}

/// Every selection of five mods, moved every way the list moves mods: the
/// service ends with the order the window shows.
#[test]
fn after_the_move_commands_the_service_has_the_order_the_window_shows() {
    let order = names("abcde");
    for mask in 1u32..(1 << order.len()) {
        let selected: BTreeSet<String> = (order.iter().enumerate())
            .filter(|(at, _)| mask & (1 << at) != 0)
            .map(|(_, name)| name.clone())
            .collect();
        let mut news = vec![
            nudge(&order, &selected, true),
            nudge(&order, &selected, false),
            to_end(&order, &selected, true),
            to_end(&order, &selected, false),
            drop_at(&order, &selected, None),
        ];
        news.extend(
            order
                .iter()
                .map(|before| drop_at(&order, &selected, Some(before))),
        );
        for new in news {
            let commands = move_commands(&new, &selected);
            assert_eq!(commands.len(), selected.len());
            assert_eq!(play(&order, &commands), new, "{selected:?}");
        }
    }
}

#[test]
fn the_first_moved_mod_goes_to_the_top_and_the_others_after_their_neighbour() {
    let commands = move_commands(&names("bac"), &set("ba"));
    assert_eq!(
        commands,
        [
            json!({ "cmd": "move", "name": "b", "to": "top" }),
            json!({ "cmd": "move", "name": "a", "to": { "after": "b" } }),
        ]
    );
}

#[test]
fn a_workshop_item_moves_with_one_command() {
    for (new, to) in [
        ("cab", json!("top")),
        ("acb", json!({ "after": "a" })),
        ("abc", json!({ "after": "b" })),
    ] {
        assert_eq!(
            move_item(&names(new), "c"),
            [json!({ "cmd": "workshop_move", "item": "c", "to": to })]
        );
    }
}

#[test]
fn a_reorder_keeps_the_parts_of_the_game_first() {
    let mut list = listing("abc");
    reorder(&mut list, &names("cab"));
    let all: Vec<&str> = list.mods.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(all, ["install", "override", "c", "a", "b"]);
}

#[test]
fn groups_head_each_run_and_fold() {
    let mut list = listing("abcdef");
    list.groups = Some(vec![group("Fixes", "bc"), group("Looks", "e")]);
    let none = BTreeSet::new();
    let all = Filter::default();
    let cases = [
        (
            BTreeSet::new(),
            "setup 1a [Fixes 2] 2b 3c [No group 1] 4d [Looks 1] 5e [No group 1] 6f",
        ),
        (
            BTreeSet::from(["Fixes".to_string(), NO_GROUP.to_string()]),
            "setup 1a [Fixes 2]+ [No group 1]+ [Looks 1] 5e [No group 1]+",
        ),
    ];
    for (folded, expected) in cases {
        assert_eq!(shown(&list, &all, &folded, false), expected);
    }
    // A filter unfolds every group, leaves out headers with no kept mod, and
    // counts only the kept mods.
    let search = Filter {
        search: "C".into(),
        ..Filter::default()
    };
    let folded = BTreeSet::from(["Fixes".to_string()]);
    assert_eq!(shown(&list, &search, &folded, false), "setup [Fixes 1] 3c");
    // Without groups there are no headers, and an open Game setup lists
    // the parts of the game.
    let plain = listing("ab");
    assert_eq!(
        shown(&plain, &all, &none, true),
        "setup install Override folder 1a 2b"
    );
}

#[test]
fn a_group_header_names_the_mods_of_its_run() {
    let mut list = listing("abcdef");
    list.groups = Some(vec![group("Fixes", "bc"), group("Looks", "e")]);
    let lines = filtered(&list, &Filter::default());
    let headers: Vec<String> = (lines.lines.iter())
        .filter(|line| matches!(line, Line::Group { .. }))
        .map(|line| word(&group_mods(&list, line)))
        .collect();
    assert_eq!(headers, ["bc", "d", "e", "f"]);
    // A group's switch turns the group on while one of its mods is off.
    list.mods
        .iter_mut()
        .find(|row| row.name == "c")
        .unwrap()
        .enabled = false;
    let layout = Layout::new(Arc::new(list), &Filter::default(), &BTreeSet::new(), FOLDED);
    let on: Vec<bool> = (layout.lines.lines.iter())
        .filter(|line| matches!(line, Line::Group { .. }))
        .map(|line| layout.turns_group_on(line))
        .collect();
    assert_eq!(on, [true, false, false, false]);
}

#[test]
fn the_filter_keeps_issues_off_mods_my_mods_and_search_matches() {
    let mut list = listing("abcde");
    list.issues = vec![issue("M202", "ab")];
    list.mods[4].paused = Some("M109".into()); // c
    list.mods[5].enabled = false; // d
    list.mods[6].untrusted_metadata = json!({ "title": "Jedi Robes" });
    let cases = [
        (Tab::All, None, "", "abcde"),
        (Tab::Issues, None, "", "abc"),
        (Tab::All, Some(Only::Off), "", "d"),
        (Tab::All, Some(Only::Mine), "", "e"),
        (Tab::All, None, "robes", "e"),
        (Tab::Issues, Some(Only::Off), "", ""),
    ];
    for (tab, only, search, expected) in cases {
        let filter = Filter {
            tab,
            only,
            search: search.into(),
            mine: Arc::new(BTreeSet::from(["e".to_string()])),
            ..Filter::default()
        };
        let lines = filtered(&list, &filter);
        assert_eq!(lines.names(&list).concat(), expected, "{filter:?}");
        assert_eq!(lines.shown, expected.len());
        assert_eq!(lines.total, 5);
        assert_eq!(filter.active(), expected != "abcde");
    }
}

#[test]
fn the_layout_finds_the_issues_and_the_first_mod_without_a_search() {
    let mut list = listing("cab");
    list.issues = vec![
        issue("M202", "ab"),
        issue("M109", "c"),
        issue("M203", "a"),
        issue("M204", "bd"),
    ];
    let layout = Layout::new(Arc::new(list), &Filter::default(), &BTreeSet::new(), FOLDED);
    for (name, expected) in [
        ("a", &["M202", "M203"][..]),
        ("b", &["M202", "M204"]),
        ("c", &["M109"]),
        ("override", &[]),
        ("gone", &[]),
    ] {
        let codes: Vec<&str> = (layout.issues_of(name))
            .map(|issue| issue.code.as_str())
            .collect();
        assert_eq!(codes, expected, "{name}");
    }
    // The mods load in the order c, a, b, and d is not in the list.
    for (selected, first) in [
        ("abcd", Some("c")),
        ("bad", Some("a")),
        ("d", None),
        ("", None),
    ] {
        assert_eq!(layout.first_of(&set(selected)), first, "{selected}");
    }
}

#[test]
fn replacement_warnings_count_mods_and_tint_partners_by_their_place() {
    let mut list = listing("abcd");
    // The service sends one warning for each file, and names the earlier
    // mod first. The order in the warning does not decide who replaces.
    list.issues = vec![
        issue("M202", "bd"),
        issue("M202", "bd"),
        issue("M201", "db"),
        issue("M202", "ad"),
        issue("M109", "c"),
    ];
    let marks = marks(&list);
    let d = &marks["d"];
    assert_eq!(d.replaces, set("ab"));
    assert!(d.replaced_by.is_empty());
    assert_eq!(d.warnings, 4);
    assert_eq!(marks["b"].replaced_by, set("d"));
    assert_eq!(marks["c"].problems, 1);
    let cases = [
        ("b", "d", Some(Partner::Later)),
        ("d", "b", Some(Partner::Earlier)),
        ("d", "a", Some(Partner::Earlier)),
        ("a", "b", None),
        ("c", "d", None),
    ];
    for (selected, name, expected) in cases {
        assert_eq!(
            partner(&marks, selected, name),
            expected,
            "{selected} {name}"
        );
    }
}

#[test]
fn the_selection_follows_clicks_and_keys() {
    let visible: Vec<&str> = vec!["a", "b", "c", "d", "e"];
    // Each step is a click ("c"), a Ctrl+Click ("^c"), a Shift+Click
    // ("+c"), or a key ("down", "up", "shift+down", "shift+up").
    let cases: [(&[&str], &str); 8] = [
        (&["b"], "b"),
        (&["b", "^d"], "bd"),
        (&["b", "^d", "^b"], "d"),
        (&["b", "+d"], "bcd"),
        (&["d", "+b"], "bcd"),
        (&["b", "down", "down"], "d"),
        (&["b", "shift+down", "shift+down", "shift+up"], "bc"),
        (&["up"], "e"),
    ];
    for (steps, expected) in cases {
        let mut selection = Selection::default();
        for step in steps {
            match *step {
                "down" | "up" => selection.step(&visible, *step == "down", false),
                "shift+down" | "shift+up" => selection.step(&visible, *step == "shift+down", true),
                _ => match (step.strip_prefix('^'), step.strip_prefix('+')) {
                    (Some(name), _) => selection.toggle(name),
                    (_, Some(name)) => selection.extend(name, &visible),
                    _ => selection.click(step),
                },
            }
        }
        let chosen: String = selection.names().iter().map(String::as_str).collect();
        assert_eq!(chosen, expected, "{steps:?}");
    }
}

#[test]
fn the_selection_forgets_removed_mods() {
    let mut selection = Selection::default();
    selection.click("b");
    selection.toggle("z");
    selection.retain(&listing("abc"));
    assert_eq!(selection.single(), Some("b"));
    assert_eq!(selection.among(&names("cba")), names("b"));
}

#[test]
fn keys_do_what_the_plan_says_with_exact_modifiers() {
    let none = Modifiers::NONE;
    let shift = Modifiers::SHIFT;
    let alt = Modifiers::ALT;
    let command = Modifiers::COMMAND;
    let command_shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let cases = [
        (
            Key::ArrowDown,
            none,
            Some(KeyAction::Step {
                down: true,
                extend: false,
            }),
        ),
        (
            Key::ArrowUp,
            shift,
            Some(KeyAction::Step {
                down: false,
                extend: true,
            }),
        ),
        (Key::ArrowUp, alt, Some(KeyAction::Nudge { up: true })),
        (Key::ArrowDown, alt, Some(KeyAction::Nudge { up: false })),
        (Key::ArrowDown, alt | shift, None),
        (Key::Space, none, Some(KeyAction::Switch)),
        (Key::Space, shift, None),
        (Key::Enter, none, Some(KeyAction::Inspect)),
        (Key::F, command, Some(KeyAction::Search)),
        (Key::F, none, None),
        (Key::Z, command, Some(KeyAction::Undo)),
        (Key::Z, command_shift, Some(KeyAction::Redo)),
        (Key::Escape, none, Some(KeyAction::Escape)),
    ];
    for (key, modifiers, expected) in cases {
        assert_eq!(
            key_action(key, modifiers),
            expected,
            "{key:?} {modifiers:?}"
        );
    }
}

#[test]
fn switching_turns_every_mod_on_when_one_is_off() {
    let mut list = listing("abc");
    list.mods[2].enabled = false; // a
    let picked = names("ab");
    assert!(turns_on(&list, &picked));
    assert_eq!(
        switch_commands(&list, &picked, true),
        [json!({ "cmd": "enable", "name": "a" })]
    );
    set_enabled(&mut list, &picked, true);
    assert!(!turns_on(&list, &picked));
    assert_eq!(
        switch_commands(&list, &picked, false),
        each("disable", &picked)
    );
}

#[test]
fn a_flash_is_full_for_a_second_and_a_half_then_fades_out_by_two() {
    let cases = [(0, 1.0), (1500, 1.0), (1750, 0.5), (2000, 0.0), (3000, 0.0)];
    for (millis, expected) in cases {
        let strength = flash_strength(Duration::from_millis(millis));
        assert!(
            (strength - expected).abs() < 1e-4,
            "{millis} ms: {strength}"
        );
    }
    let mut flashes = Flashes::default();
    let now = Instant::now();
    let change = Change {
        rev: 4,
        actor: "Claude Code".into(),
        ai: true,
        profiles: vec!["restored".into()],
        mods: Vec::new(),
    };
    flashes.start(&names("b"), &change, now);
    let (flash, strength) = flashes.get("b", now + Duration::from_secs(1)).unwrap();
    assert_eq!(
        (flash.actor.as_str(), flash.ai, strength),
        ("Claude Code", true, 1.0)
    );
    assert!(flashes.get("a", now).is_none());
    assert!(flashes.prune(now + Duration::from_millis(1900)));
    assert!(flashes.get("b", now + FLASH).is_none());
    assert!(!flashes.prune(now + FLASH));
}

#[test]
fn changed_rows_are_new_mods_changed_mods_and_moved_mods() {
    let old = listing("abcd");
    let mut new = listing("abcde");
    reorder(&mut new, &names("dabce"));
    set_enabled(&mut new, &names("b"), false);
    assert_eq!(word(&changed(&old, &new)), "dbe");
    assert!(changed(&old, &old).is_empty());
}

#[test]
fn only_others_changes_to_the_shown_profile_flash() {
    let change = |rev: u64, actor: &str, profiles: &[&str]| Change {
        rev,
        actor: actor.into(),
        ai: actor != PERSON,
        profiles: profiles.iter().map(|p| p.to_string()).collect(),
        mods: Vec::new(),
    };
    let changes = [
        change(4, PERSON, &["restored"]),
        change(5, "Claude Code", &["restored"]),
        change(6, "Claude Code", &["default-tsl"]),
        change(7, "Command line", &[]),
    ];
    let cases = [(3, 4, None), (3, 6, Some(5)), (5, 6, None), (5, 7, Some(7))];
    for (from, to, expected) in cases {
        let found = others_change(&changes, "restored", from, to).map(|c| c.rev);
        assert_eq!(found, expected, "{from}..{to}");
    }
}

#[test]
fn the_alert_bar_shows_problems_before_warnings() {
    let mut list = listing("abc");
    list.issues = vec![issue("M202", "ab"), issue("M109", "c"), issue("M201", "bc")];
    assert_eq!(alert_order(&list), [1, 0, 2]);
}

#[test]
fn chips_name_missing_files_and_other_pauses() {
    let cases = [
        (None, None),
        (Some("M109"), Some(Chip::FilesMissing)),
        (Some("M103"), Some(Chip::Paused)),
    ];
    for (paused, expected) in cases {
        let row = ModRow {
            paused: paused.map(str::to_string),
            ..ModRow::default()
        };
        assert_eq!(Chip::of(&listing(""), &row), expected, "{paused:?}");
    }
}

#[test]
fn file_search_matches_keep_rows_whose_names_do_not_match() {
    let list = listing("abc");
    let filter = Filter {
        search: "vandar.dlg".into(),
        file_matches: BTreeSet::from(["b".to_string()]),
        ..Filter::default()
    };
    let lines = filtered(&list, &filter);
    assert_eq!(lines.names(&list), ["b"]);
    assert!(filter.active());
}

/// A profile with `count` mods. Every tenth mod starts a new group, and
/// each mod replaces files of the mod above it.
fn big(count: usize) -> Listing {
    let name = |at: usize| format!("mod-{at:05}");
    let mut list = listing("");
    list.mods
        .extend((0..count).map(|at| row(&name(at), "mod_folder")));
    list.groups = Some(
        (0..count)
            .step_by(10)
            .map(|first| Group {
                name: format!("Group {first}"),
                mods: (first..count.min(first + 10)).map(name).collect(),
            })
            .collect(),
    );
    list.issues = (1..count)
        .map(|at| Issue {
            mods: vec![name(at - 1), name(at)],
            ..issue("M202", "")
        })
        .collect();
    list
}

/// With 40,000 mods, work that grows with the square of the number of mods
/// takes minutes, and work that grows with the number of mods takes a
/// fraction of a second even on a slow computer. The time limit is far from
/// both.
#[test]
fn a_list_of_forty_thousand_mods_lays_out_in_time() {
    let list = Arc::new(big(40_000));
    let every: Vec<String> = order(&list);
    let started = Instant::now();
    let filter = Filter {
        search: "mod-".into(),
        ..Filter::default()
    };
    for filter in [&Filter::default(), &filter] {
        let layout = Layout::new(list.clone(), filter, &BTreeSet::new(), FOLDED);
        assert_eq!(layout.lines.shown, 40_000);
        assert_eq!(layout.alerts.len(), 39_999);
        assert!(layout.row("mod-39999").is_some());
    }
    let mut selection = Selection {
        names: every.iter().cloned().collect(),
        ..Selection::default()
    };
    selection.retain(&list);
    assert_eq!(selection.names().len(), 40_000);
    let mut new = (*list).clone();
    set_enabled(&mut new, &every, false);
    assert!(turns_on(&new, &every));
    assert_eq!(switch_commands(&new, &every, true).len(), 40_000);
    put_in_group(&mut new, "All", &every);
    assert_eq!(changed(&list, &new).len(), 40_000);
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_layout_stays_until_the_list_the_filter_or_a_fold_changes() {
    let list = Arc::new(big(20));
    let (filter, folded) = (Filter::default(), BTreeSet::new());
    let layout = Layout::new(list.clone(), &filter, &folded, FOLDED);
    let search = Filter {
        search: "1".into(),
        ..Filter::default()
    };
    let fold = BTreeSet::from(["Group 0".to_string()]);
    let same_mods = Arc::new((*list).clone());
    let parts = Unfolded {
        parts: true,
        items: false,
    };
    let items = Unfolded {
        parts: false,
        items: true,
    };
    let cases = [
        (&list, &filter, &folded, FOLDED, true),
        (&same_mods, &filter, &folded, FOLDED, false),
        (&list, &search, &folded, FOLDED, false),
        (&list, &filter, &fold, FOLDED, false),
        (&list, &filter, &folded, parts, false),
        (&list, &filter, &folded, items, false),
    ];
    for (list, filter, folded, setup, expected) in cases {
        assert_eq!(layout.fits(list, filter, folded, setup), expected);
    }
    assert_eq!(layout.title("mod-00003"), "mod-00003");
    assert_eq!(layout.row("gone"), None);
}

#[test]
fn flashed_mods_prefers_touched_mods_and_falls_back_to_diff() {
    let old = listing("abcd");
    let mut new = listing("abcd");
    set_enabled(&mut new, &names("b"), false);
    let with_mods = [
        Change {
            rev: 4,
            actor: PERSON.into(),
            ai: false,
            profiles: vec!["restored".into()],
            mods: vec!["a".into()],
        },
        Change {
            rev: 5,
            actor: "Claude Code".into(),
            ai: true,
            profiles: vec!["default-tsl".into()],
            mods: vec!["d".into()],
        },
        Change {
            rev: 6,
            actor: "Claude Code".into(),
            ai: true,
            profiles: vec!["restored".into()],
            mods: vec!["c".into()],
        },
        Change {
            rev: 7,
            actor: "Codex".into(),
            ai: true,
            profiles: vec!["restored".into()],
            mods: vec!["c".into(), "b".into()],
        },
    ];
    assert_eq!(
        flashed_mods(&with_mods, "restored", 3, 7, &old, &new),
        names("cb")
    );
    let without_mods = [Change {
        rev: 4,
        actor: "Claude Code".into(),
        ai: true,
        profiles: vec!["restored".into()],
        mods: Vec::new(),
    }];
    assert_eq!(
        flashed_mods(&without_mods, "restored", 3, 4, &old, &new),
        names("b")
    );
}

#[test]
fn a_file_can_be_preferred_only_where_kjk_can_hide_the_other_mods_file() {
    // Each case is an issue's code, the kinds of the mods a and b, which
    // load in that order, and the mods whose files the player can choose.
    let cases = [
        ("M202", ["mod_folder", "mod_folder"], "a"),
        ("M208", ["mod_folder", "tsl_patch"], "a"),
        // kjk cannot hide a file that is inside a `.kjkmod`.
        ("M202", ["mod_folder", "kjkmod"], ""),
        ("M202", ["kjkmod", "mod_folder"], "a"),
        // These warnings are not about whole files.
        ("M201", ["mod_folder", "mod_folder"], ""),
        ("M207", ["mod_folder", "mod_folder"], ""),
        ("M109", ["mod_folder", "mod_folder"], ""),
    ];
    for (code, kinds, expected) in cases {
        let mut listing = listing("ab");
        for (row, kind) in listing.mods.iter_mut().skip(2).zip(kinds) {
            row.kind = kind.into();
        }
        // The issue can name the mods in any order.
        let issue = issue(code, "ba");
        let layout = Layout::new(Arc::new(listing), &Filter::default(), &set(""), FOLDED);
        assert_eq!(layout.winner(&issue), Some("b"));
        let offered: Vec<String> = (names("ab").into_iter())
            .filter(|name| layout.can_prefer(&issue, name))
            .collect();
        assert_eq!(word(&offered), expected, "{code} {kinds:?}");
    }
}

#[test]
fn one_press_closes_only_the_topmost_open_thing() {
    let cases = [
        ((true, Some(true), true), Some(Topmost::Pane)),
        ((true, Some(false), true), Some(Topmost::Pane)),
        ((false, Some(true), true), Some(Topmost::SideOver)),
        ((false, Some(false), true), Some(Topmost::AlertCard)),
        ((false, None, true), Some(Topmost::AlertCard)),
        ((false, Some(false), false), Some(Topmost::SideBeside)),
        ((false, None, false), None),
    ];
    for ((pane, side, alert_card), expected) in cases {
        let found = topmost(pane, side, alert_card);
        assert_eq!(found, expected, "{pane} {side:?} {alert_card}");
    }
}
