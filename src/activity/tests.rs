use super::*;
use crate::service::names::Names;
use crate::service::view::{Connected, Health, Listing, Predicted, Profile, PERSON};
use serde_json::json;
use std::sync::Arc;

/// A history line: `rev` by `actor` with `summary`, in `session` when an
/// AI made it.
fn line(rev: u64, actor: &str, summary: &str, session: Option<&str>) -> HistoryLine {
    HistoryLine {
        rev,
        time: rev,
        actor: actor.into(),
        ai: actor != PERSON,
        session: session.map(str::to_string),
        untrusted_metadata: json!({ "summary": summary }),
        ..HistoryLine::default()
    }
}

/// `line` as a change to `profiles`.
fn on_profiles(mut line: HistoryLine, profiles: &[&str]) -> HistoryLine {
    line.profiles = Some(profiles.iter().map(|p| p.to_string()).collect());
    line
}

fn revs(lines: &[HistoryLine]) -> Vec<u64> {
    lines.iter().map(|line| line.rev).collect()
}

/// A history from the oldest line to the newest, given as (actor, summary)
/// pairs, returned newest first as the service sends it.
fn history(lines: &[(&str, &str)]) -> Vec<HistoryLine> {
    let mut history: Vec<HistoryLine> = (lines.iter().enumerate())
        .map(|(i, (actor, summary))| line(i as u64 + 1, actor, summary, Some("mcp-1")))
        .collect();
    history.reverse();
    history
}

const C: &str = "Claude Code";

/// The summary of a restore to the revision before the first change, and
/// to revision 1.
const RESTORE_0: &str = "Put the profiles back as they were at revision 0.";
const RESTORE_1: &str = "Put the profiles back as they were at revision 1.";

/// A history as (actor, summary) pairs, the undo stack it leaves, and the
/// revision that a redo applies again.
type StackCase<'a> = (&'a [(&'a str, &'a str)], &'a [u64], Option<u64>);

/// What the Activity dot reads, and whether it shows.
type DotCase<'a> = (Option<&'a Live>, &'a [HistoryLine], &'a [Plan], u64, bool);

#[test]
fn the_undo_stack_follows_kjks_undo_and_redo() {
    const U: (&str, &str) = (PERSON, UNDO_SUMMARY);
    const R: (&str, &str) = (PERSON, REDO_SUMMARY);
    let cases: [StackCase; 8] = [
        (&[(PERSON, "a"), (PERSON, "b")], &[1, 2], None),
        (&[(PERSON, "a"), (PERSON, "b"), U], &[1], Some(2)),
        (&[(PERSON, "a"), (PERSON, "b"), U, U], &[], Some(1)),
        (&[(PERSON, "a"), U, U], &[], Some(1)),
        // A redo puts its own revision on the stack.
        (&[(PERSON, "a"), (PERSON, "b"), U, R], &[1, 4], None),
        // A new change stays, and the change that was taken back does not
        // come back with it.
        (&[(PERSON, "a"), U, (PERSON, "b")], &[3], None),
        (&[(PERSON, "a"), U, (PERSON, "b"), U, R], &[5], None),
        // A restore counts as a change.
        (
            &[(PERSON, "a"), (C, "b"), (PERSON, RESTORE_1)],
            &[1, 2, 3],
            None,
        ),
    ];
    for (lines, expected, redo) in cases {
        let history = history(lines);
        assert_eq!(undo_stack(&history), expected, "{lines:?}");
        assert_eq!(next_redo(&history), redo, "{lines:?}");
        assert_eq!(next_undo(&history), expected.last().copied(), "{lines:?}");
    }
}

#[test]
fn the_service_named_revision_of_an_undo_wins_over_its_summary() {
    let mut history = history(&[(PERSON, "a"), (PERSON, "b"), (PERSON, "c")]);
    let mut undo = line(4, PERSON, "Undid something.", None);
    undo.undo_of = Some(2);
    history.insert(0, undo);
    assert_eq!(undo_stack(&history), [1, 3]);
}

/// A history as (actor, summary) pairs, the revisions to take back, and the
/// revision to restore, everything that the restore takes back, and the
/// changes that the launcher asks about.
type UndoCase<'a> = (
    &'a [(&'a str, &'a str)],
    &'a [u64],
    Option<(u64, &'a [u64], &'a [u64])>,
);

#[test]
fn an_undo_of_changes_names_everything_else_that_it_takes_back() {
    let cases: [UndoCase; 9] = [
        // The player's change after the first AI change goes too.
        (
            &[(PERSON, "a"), (C, "b"), (PERSON, "c"), (C, "d")],
            &[2, 4],
            Some((1, &[4, 3, 2], &[3])),
        ),
        (&[(PERSON, "a"), (C, "b")], &[2], Some((1, &[2], &[]))),
        (&[(PERSON, "a")], &[], None),
        // The player took back revision 3 already, so nobody loses it.
        (
            &[
                (PERSON, "a"),
                (C, "b"),
                (PERSON, "c"),
                (PERSON, UNDO_SUMMARY),
            ],
            &[2],
            Some((1, &[2], &[])),
        ),
        // The AI's own change is taken back already.
        (
            &[(PERSON, "a"), (C, "b"), (PERSON, UNDO_SUMMARY)],
            &[2],
            None,
        ),
        // The undo took back revision 1, which the restore brings back.
        (
            &[(PERSON, "a"), (PERSON, UNDO_SUMMARY), (C, "b")],
            &[3],
            Some((2, &[3], &[])),
        ),
        (
            &[
                (PERSON, "a"),
                (C, "b"),
                (PERSON, UNDO_SUMMARY),
                (PERSON, UNDO_SUMMARY),
                (C, "e"),
            ],
            &[2, 5],
            Some((4, &[5], &[])),
        ),
        // A restore put revisions 2 and 3 away.
        (
            &[(PERSON, "a"), (C, "b"), (C, "c"), (PERSON, RESTORE_1)],
            &[2, 3],
            None,
        ),
        // An undo of that restore brings them back.
        (
            &[
                (PERSON, "a"),
                (C, "b"),
                (C, "c"),
                (PERSON, RESTORE_1),
                (PERSON, UNDO_SUMMARY),
            ],
            &[2, 3],
            Some((1, &[3, 2], &[])),
        ),
    ];
    for (lines, take_back, expected) in cases {
        let plan = undo_plan(&history(lines), take_back, &[]);
        let found = plan.map(|plan| (plan.to, revs(&plan.all), revs(&plan.others)));
        let expected = expected.map(|(to, all, others)| (to, all.to_vec(), others.to_vec()));
        assert_eq!(found, expected, "{lines:?}");
    }
}

/// An undo after the restore's revision took back an older change, so the
/// restore brings that change back, and the launcher says so.
#[test]
fn a_restore_names_the_undo_that_it_reverses() {
    let lines = history(&[(PERSON, "a"), (C, "b"), (PERSON, UNDO_SUMMARY)]);
    let plan = restore_plan(&lines, 2, "restored");
    assert_eq!(revs(&plan.all), [3]);
    // The change that this undo took back is older than the history.
    let cut = [line(9, PERSON, UNDO_SUMMARY, None)];
    assert_eq!(revs(&restore_plan(&cut, 8, "restored").all), [9]);
}

#[test]
fn a_restore_asks_about_other_profiles_and_about_other_peoples_changes() {
    let mine = |rev, profile: &str| on_profiles(line(rev, PERSON, "a", None), &[profile]);
    let ais = |rev, profile: &str| on_profiles(line(rev, C, "a", Some("mcp-1")), &[profile]);
    let history = [
        mine(5, "restored"),
        ais(4, "restored"),
        mine(3, "default-tsl"),
        mine(2, "restored"),
        mine(1, "restored"),
    ];
    let cases: [(u64, &[u64], &[&str]); 3] = [
        (4, &[], &["restored"]),
        (3, &[4], &["restored"]),
        (1, &[4, 3], &["default-tsl", "restored"]),
    ];
    for (to, others, profiles) in cases {
        let plan = restore_plan(&history, to, "restored");
        assert_eq!(revs(&plan.others), others, "{to}");
        assert_eq!(plan.profiles(), profiles, "{to}");
    }
}

/// One change can be in the profiles of both games, such as a restore.
#[test]
fn a_change_that_is_also_in_another_profile_is_asked_about() {
    let both = ["default-tsl", "restored"];
    let mine = [on_profiles(line(2, PERSON, "a", None), &both)];
    assert_eq!(revs(&restore_plan(&mine, 1, "restored").others), [2]);
    let ais = [on_profiles(line(2, C, "a", Some("mcp-1")), &both)];
    let cases: [(&[&str], &[u64]); 2] = [(&["restored"], &[2]), (&both, &[])];
    for (acted_on, others) in cases {
        let acted_on: Vec<String> = acted_on.iter().map(|p| p.to_string()).collect();
        let plan = undo_plan(&ais, &[2], &acted_on).unwrap();
        assert_eq!(revs(&plan.others), others, "{acted_on:?}");
    }
}

#[test]
fn a_change_can_be_undone_by_its_notice_only_while_it_is_the_newest() {
    type Case<'a> = (&'a [(&'a str, &'a str)], Option<u64>);
    let cases: [Case; 4] = [
        (&[(PERSON, "a"), (PERSON, "deleted")], Some(2)),
        // Another change of the player, or of an AI, came after it.
        (&[(PERSON, "a"), (PERSON, "deleted"), (PERSON, "c")], None),
        (&[(PERSON, "a"), (C, "b")], None),
        // kjk refused the change.
        (&[(PERSON, "a")], None),
    ];
    for (lines, made) in cases {
        assert_eq!(only_change_after(&history(lines), 1), made, "{lines:?}");
    }
}

#[test]
fn a_refusal_names_no_plan_by_its_id() {
    let refusal = "The plan p-17-a1 cannot be approved, because the profile changed.";
    let words = "This plan cannot be approved, because the profile changed.";
    assert_eq!(about_this_plan(refusal, "p-17-a1"), words);
    assert_eq!(about_this_plan(words, ""), words);
}

#[test]
fn the_session_changes_are_the_newest_ai_sessions_changes_still_in_the_profile() {
    let lines = vec![
        line(5, C, "e", Some("mcp-2")),
        line(4, PERSON, UNDO_SUMMARY, None),
        line(3, C, "c", Some("mcp-2")),
        line(2, C, "b", Some("mcp-2")),
        line(1, C, "a", Some("mcp-1")),
    ];
    let found = |h: &[HistoryLine]| revs(&session_changes(h, "restored"));
    // Revision 4 took back revision 3.
    assert_eq!(found(&lines), [5, 2]);
    assert_eq!(found(&lines[2..]), [3, 2]);
    assert!(found(&history(&[(PERSON, "a")])).is_empty());
    // The player took everything back, one by one or with a restore, so no
    // change of the session is left.
    for last in [UNDO_SUMMARY, RESTORE_0] {
        let undone = history(&[(C, "a"), (PERSON, last)]);
        assert!(found(&undone).is_empty(), "{last}");
    }
    // Only the changes to the profile on the screen count.
    let two = [
        on_profiles(line(2, C, "b", None), &["default-tsl"]),
        on_profiles(line(1, C, "a", None), &["restored"]),
    ];
    assert_eq!(found(&two), [1]);
    assert_eq!(revs(&session_changes(&two, "default-tsl")), [2]);
}

#[test]
fn the_ai_dot_shows_for_a_connected_ai_a_waiting_plan_or_a_recent_change() {
    let ai = Live {
        clients: vec![Connected {
            kind: "ai".into(),
            name: "claude-code".into(),
            ..Connected::default()
        }],
        ..Live::default()
    };
    let waiting = Plan {
        status: "waiting".into(),
        ..Plan::default()
    };
    let recent = [line(100, C, "a", None)];
    let cases: [DotCase; 5] = [
        (None, &[], &[], 1000, false),
        (Some(&ai), &[], &[], 1000, true),
        (None, &[], std::slice::from_ref(&waiting), 1000, true),
        (None, &recent, &[], 100 + RECENT, true),
        (None, &recent, &[], 101 + RECENT, false),
    ];
    for (live, history, plans, now, expected) in cases {
        assert_eq!(
            ai_active(live, history, plans, now),
            expected,
            "{now} {live:?}"
        );
    }
    assert_eq!(ai_names(Some(&ai)), [C]);
}

/// A list with two Steam Workshop items, of which only the first has a
/// title.
fn two_items() -> Listing {
    let workshop = json!({ "items": [{ "id": "11", "title": "TSLRCM" }, { "id": "22" }] });
    serde_json::from_value(json!({ "setup": { "workshop": workshop } })).unwrap()
}

/// Every command of kjk, as a sentence and as kjk's command line takes it.
#[test]
fn plan_commands_read_as_sentences_and_as_command_lines() {
    let view = View {
        names: Names::of([("k1cp", "K1 Community Patch"), ("robes", "Robes")]),
        profiles: vec![Profile {
            slug: "default".into(),
            name: "Default".into(),
            ..Profile::default()
        }],
        listing: Some(Arc::new(two_items())),
        ..View::default()
    };
    let k1cp = "\"K1 Community Patch\"";
    let cases = [
        (
            json!({ "cmd": "add", "path": "C:\\Downloads\\enclave.zip", "option": "Full install", "at": "end" }),
            "Add \"enclave.zip\" with the install option \"Full install\".".to_string(),
            "add \"C:\\\\Downloads\\\\enclave.zip\" --option \"Full install\" --at end",
        ),
        (
            json!({ "cmd": "add", "path": "/d/robes/", "off": true }),
            "Add \"robes\", turned off.".into(),
            "add /d/robes/ --off",
        ),
        (
            json!({ "cmd": "enable", "name": "k1cp" }),
            format!("Turn on {k1cp}."),
            "enable k1cp",
        ),
        (
            json!({ "cmd": "disable", "name": "k1cp" }),
            format!("Turn off {k1cp}."),
            "disable k1cp",
        ),
        (
            json!({ "cmd": "remove", "name": "k1cp" }),
            format!("Remove {k1cp} from the profile."),
            "remove k1cp",
        ),
        (
            json!({ "cmd": "pin", "name": "k1cp" }),
            format!("Pin {k1cp}."),
            "pin k1cp",
        ),
        (
            json!({ "cmd": "unpin", "name": "k1cp" }),
            format!("Unpin {k1cp}."),
            "unpin k1cp",
        ),
        (
            json!({ "cmd": "move", "name": "k1cp", "to": { "after": "robes" } }),
            format!("Move {k1cp} to just below \"Robes\"."),
            "move k1cp after robes",
        ),
        (
            json!({ "cmd": "move", "name": "k1cp", "to": { "before": "robes" } }),
            format!("Move {k1cp} to just above \"Robes\"."),
            "move k1cp before robes",
        ),
        (
            json!({ "cmd": "move", "name": "robes", "to": "top" }),
            "Move \"Robes\" to the top.".into(),
            "move robes top",
        ),
        (
            json!({ "cmd": "move", "name": "robes", "to": "bottom" }),
            "Move \"Robes\" to the bottom.".into(),
            "move robes bottom",
        ),
        (
            json!({ "cmd": "option", "name": "k1cp", "key": "color", "value": "dark red" }),
            format!("Set the option \"color\" of {k1cp} to \"dark red\"."),
            "option k1cp color \"dark red\"",
        ),
        (
            json!({ "cmd": "prefer", "name": "k1cp", "file": "a.dlg" }),
            format!("Use the copy of \"a.dlg\" from {k1cp}."),
            "prefer k1cp a.dlg",
        ),
        (
            json!({ "cmd": "keep", "first": "k1cp", "then": "robes" }),
            format!("Always keep \"Robes\" below {k1cp}."),
            "keep robes after k1cp",
        ),
        (
            json!({ "cmd": "ignore", "code": "M202", "mods": ["k1cp", "robes"] }),
            format!("Ignore the warning \"M202\" for {k1cp} and \"Robes\"."),
            "ignore M202 k1cp robes",
        ),
        (
            json!({ "cmd": "unignore", "code": "M202", "mods": ["k1cp", "robes"] }),
            format!("Show the warning \"M202\" for {k1cp} and \"Robes\" again."),
            "unignore M202 k1cp robes",
        ),
        (
            json!({ "cmd": "foundation", "part": "override", "on": false }),
            "Turn off the Override folder.".into(),
            "foundation override off",
        ),
        (
            json!({ "cmd": "foundation", "part": "ja", "on": true }),
            "Turn on Jedi Academy.".into(),
            "foundation ja on",
        ),
        (
            json!({ "cmd": "combat_mode", "mode": "ja" }),
            "Set the combat mode to Real-time.".into(),
            "combat-mode ja",
        ),
        (
            json!({ "cmd": "combat_mode", "mode": "advanced" }),
            "Set the combat mode to Advanced.".into(),
            "combat-mode advanced",
        ),
        (
            json!({ "cmd": "combat_mode", "mode": "classic" }),
            "Set the combat mode to Classic.".into(),
            "combat-mode classic",
        ),
        (
            json!({ "cmd": "combat_mode", "mode": "k1cp" }),
            format!("Use the combat mode of the mod {k1cp}."),
            "combat-mode k1cp",
        ),
        (
            json!({ "cmd": "combat_mode", "mode": null }),
            "Let the game's settings choose the combat mode.".into(),
            "combat-mode settings",
        ),
        (
            json!({ "cmd": "workshop_item", "item": "11", "on": false }),
            "Turn off the Steam Workshop item \"TSLRCM\".".into(),
            "workshop off 11",
        ),
        (
            json!({ "cmd": "workshop_item", "item": "22", "on": true }),
            "Turn on the Steam Workshop item 22.".into(),
            "workshop on 22",
        ),
        (
            json!({ "cmd": "workshop_move", "item": "11", "to": { "before": "22" } }),
            "Move the Steam Workshop item \"TSLRCM\" to just above 22.".into(),
            "workshop move 11 --before 22",
        ),
        (
            json!({ "cmd": "workshop_move", "item": "22", "to": { "after": "11" } }),
            "Move the Steam Workshop item 22 to just below \"TSLRCM\".".into(),
            "workshop move 22 --after 11",
        ),
        (
            json!({ "cmd": "workshop_move", "item": "22", "to": "top" }),
            "Move the Steam Workshop item 22 to the top.".into(),
            // The command line has no words for the top.
            r#"{"cmd":"workshop_move","item":"22","to":"top"}"#,
        ),
        (
            json!({ "cmd": "group_new", "name": "My fixes" }),
            "Make the group \"My fixes\".".into(),
            "group new \"My fixes\"",
        ),
        (
            json!({ "cmd": "group_rename", "name": "Fixes", "to": "Bug fixes" }),
            "Rename the group \"Fixes\" to \"Bug fixes\".".into(),
            "group rename Fixes \"Bug fixes\"",
        ),
        (
            json!({ "cmd": "group_remove", "name": "Fixes" }),
            "Remove the group \"Fixes\" and keep its mods.".into(),
            "group remove Fixes",
        ),
        (
            json!({ "cmd": "group_add", "name": "Fixes", "mods": ["k1cp"] }),
            format!("Put {k1cp} into the group \"Fixes\"."),
            "group add Fixes k1cp",
        ),
        (
            json!({ "cmd": "ungroup", "mods": ["k1cp"] }),
            format!("Take {k1cp} out of its group."),
            "ungroup k1cp",
        ),
        (
            json!({ "cmd": "ungroup", "mods": ["a", "b", "c", "d", "e"] }),
            "Take \"a\", \"b\", \"c\" and 2 other mods out of their groups.".into(),
            "ungroup a b c d e",
        ),
        (
            json!({ "cmd": "lock", "on": true }),
            "Lock the profile for a playthrough.".into(),
            "lock",
        ),
        (
            json!({ "cmd": "lock", "on": false }),
            "Unlock the profile.".into(),
            "unlock",
        ),
        (
            json!({ "cmd": "profile_new", "name": "Dark side", "game": "tsl", "from": "default" }),
            "Make the profile \"Dark side\" for KOTOR II.".into(),
            "profile new \"Dark side\" --game tsl --from default",
        ),
        (
            json!({ "cmd": "profile_copy", "from": "default", "name": "Test" }),
            "Copy the profile \"Default\" as \"Test\".".into(),
            "profile copy default Test",
        ),
        (
            json!({ "cmd": "profile_use", "slug": "default" }),
            "Switch to the profile \"Default\".".into(),
            "profile use default",
        ),
        (
            json!({ "cmd": "profile_rename", "slug": "default", "name": "Main" }),
            "Rename the profile \"Default\" to \"Main\".".into(),
            "profile rename default Main",
        ),
        (
            json!({ "cmd": "profile_delete", "slug": "default" }),
            "Delete the profile \"Default\".".into(),
            "profile delete default",
        ),
        (
            json!({ "cmd": "profile_import", "path": "/d/a b.kjkprofile", "name": "Main" }),
            "Import a profile from the file \"a b.kjkprofile\".".into(),
            "profile import \"/d/a b.kjkprofile\" --name Main",
        ),
        (
            json!({ "cmd": "library_delete", "key": "k1cp@1.10.0" }),
            format!("Delete {k1cp} from the library."),
            "library delete k1cp@1.10.0",
        ),
        (
            json!({ "cmd": "undo" }),
            "Take back the last change.".into(),
            "undo",
        ),
        (
            json!({ "cmd": "redo" }),
            "Apply the last undone change again.".into(),
            "redo",
        ),
        (
            json!({ "cmd": "restore", "rev": 12 }),
            "Put the profiles of both games back as they were at revision 12.".into(),
            "restore 12",
        ),
        (
            json!({ "cmd": "format disk" }),
            "Run a command that this launcher does not know: \"format disk\".".into(),
            "\"format disk\"",
        ),
    ];
    for (cmd, sentence, text) in cases {
        assert_eq!(command_sentence(&cmd, &view), sentence);
        assert_eq!(command_text(&cmd), text);
    }
}

#[test]
fn the_banner_shows_only_plans_for_the_profile_on_the_screen() {
    let plan = |id: &str, profile: Option<&str>, status: &str| Plan {
        plan_id: id.into(),
        profile: profile.map(str::to_string),
        status: status.into(),
        ..Plan::default()
    };
    let plans = [
        plan("a", Some("default-tsl"), "waiting"),
        plan("b", Some("restored"), "stale"),
        plan("c", Some("restored"), "waiting"),
        plan("d", None, "waiting"),
        plan("e", Some("restored"), "approved"),
    ];
    let waiting = |id| Some(plan(id, Some("restored"), "waiting"));
    // The plan that shows now, the plans that the player put away, the
    // profile on the screen, and the plan to show with its status.
    let cases = [
        (None, "", "restored", Some(("c", "waiting"))),
        (None, "c", "restored", Some(("d", "waiting"))),
        (waiting("c"), "", "restored", Some(("c", "waiting"))),
        (waiting("c"), "c", "restored", Some(("d", "waiting"))),
        // The plan is for the other profile, so its banner does not stay.
        (
            Some(plans[0].clone()),
            "",
            "restored",
            Some(("c", "waiting")),
        ),
        (
            Some(plans[0].clone()),
            "",
            "default-tsl",
            Some(("a", "waiting")),
        ),
        // A plan that went out of date stays until the player dismisses it.
        (waiting("b"), "", "restored", Some(("b", "stale"))),
        (waiting("b"), "b", "restored", Some(("c", "waiting"))),
        // An answered plan makes room for the next one.
        (waiting("e"), "", "restored", Some(("c", "waiting"))),
        // The service does not know this plan any more.
        (waiting("f"), "", "restored", Some(("f", "stale"))),
    ];
    for (shown, dismissed, profile, expected) in cases {
        let dismissed: BTreeSet<String> = dismissed.chars().map(String::from).collect();
        let found = banner_plan(&plans, shown.as_ref(), &dismissed, profile);
        let found = (found.as_ref()).map(|p| (p.plan_id.as_str(), p.status.as_str()));
        assert_eq!(found, expected, "{shown:?} in {profile}");
    }
    let elsewhere: Vec<&str> = plans_elsewhere(&plans, Some("restored"))
        .map(|plan| plan.plan_id.as_str())
        .collect();
    assert_eq!(elsewhere, ["a"]);
}

/// A plan of Claude Code with `commands` commands. `solved` and `added` are
/// the codes of the issues that it solves and brings.
fn plan(commands: usize, health: Option<Health>, solved: &[&str], added: &[&str]) -> Plan {
    let issues = |codes: &[&str]| {
        (codes.iter())
            .map(|code| Issue {
                code: code.to_string(),
                ..Issue::default()
            })
            .collect()
    };
    Plan {
        actor: "claude-code".into(),
        reason: "ask_first".into(),
        saves_count: Some(12),
        predicted: Predicted {
            health,
            issues_solved: issues(solved),
            issues_added: issues(added),
            ..Predicted::default()
        },
        untrusted_metadata: json!({ "commands": vec![json!({ "cmd": "undo" }); commands] }),
        ..Plan::default()
    }
}

#[test]
fn a_plan_says_who_wants_what_and_what_the_change_does() {
    let health = |state: &str, problems, warnings, paused: &[&str]| {
        Some(Health {
            state: state.into(),
            problems,
            warnings,
            paused: paused.iter().map(|p| p.to_string()).collect(),
            ..Health::default()
        })
    };
    let needs_mod = |plan: Plan| Plan {
        reason: "saves_need_mod".into(),
        ..plan
    };
    let name = Some("Default");
    let cases = [
        (
            plan(1, health("ready", 0, 0, &[]), &["M202"], &[]),
            name,
            "Claude Code wants to make a change",
            "This solves 1 warning. After this change, \"Default\" is ready to play.",
        ),
        (
            plan(3, health("ready", 0, 1, &[]), &["M202", "M109"], &[]),
            name,
            "Claude Code wants to make 3 changes",
            "This solves 1 problem and 1 warning. After these changes, \"Default\" is ready to play. It still has 1 warning.",
        ),
        (
            plan(1, health("ready", 1, 2, &["robes"]), &[], &["M103", "M202"]),
            name,
            "Claude Code wants to make a change",
            "This brings 1 new problem and 1 new warning. After this change, \"Default\" starts, and kjk pauses 1 mod. It has 2 warnings.",
        ),
        (
            plan(1, health("ready", 0, 1, &[]), &["M201"], &["M202"]),
            None,
            "Claude Code wants to make a change",
            "This solves 1 warning and brings 1 new warning. After this change, the profile is ready to play. It has 1 warning.",
        ),
        (
            needs_mod(plan(1, health("cant_start", 1, 2, &[]), &[], &[])),
            name,
            "Claude Code wants to make a change",
            "After this change, \"Default\" cannot start. It still has 1 problem and 2 warnings. 12 saves use a mod that this plan turns off or removes.",
        ),
        (
            plan(2, None, &[], &[]),
            name,
            "Claude Code wants to make 2 changes",
            "kjk did not say how \"Default\" is after these changes.",
        ),
    ];
    for (plan, profile, title, outcome) in cases {
        assert_eq!(plan_title(&plan), title);
        assert_eq!(plan_outcome(&plan, profile, &View::default()), outcome);
    }
}

/// A plan names the mods that it pauses and brings back. The problems that
/// pause these mods are not counted a second time.
#[test]
fn a_plan_names_the_mods_that_it_pauses_and_brings_back() {
    let view = View {
        names: Names::of([
            ("sabers", "Saber Forms Expanded"),
            ("hilts", "Dueling Hilts"),
        ]),
        ..View::default()
    };
    let both = ["sabers", "hilts"];
    // The mods that the plan pauses, the ones it brings back, the codes of
    // the issues that it solves and brings, and the sentences.
    type Case<'a> = (
        &'a [&'a str],
        &'a [&'a str],
        &'a [&'a str],
        &'a [&'a str],
        &'a str,
    );
    let cases: [Case; 4] = [
        (
            &both,
            &[],
            &[],
            &["M103", "M103"],
            "This pauses \"Saber Forms Expanded\" and \"Dueling Hilts\".",
        ),
        (
            &[],
            &both,
            &["M103", "M103"],
            &[],
            "This brings back \"Saber Forms Expanded\" and \"Dueling Hilts\".",
        ),
        (
            &["hilts"],
            &["sabers"],
            &["M103", "M202"],
            &["M103", "M109"],
            "This pauses \"Dueling Hilts\". This brings back \"Saber Forms Expanded\". This solves 1 warning and brings 1 new problem.",
        ),
        // An older kjk does not name the mods, so the problems count.
        (&[], &[], &[], &["M103"], "This brings 1 new problem."),
    ];
    for (pauses, resumes, solved, added, expected) in cases {
        let mut plan = plan(1, None, solved, added);
        let owned = |mods: &[&str]| mods.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        let predicted = &mut plan.predicted;
        predicted.pauses = owned(pauses);
        predicted.resumes = owned(resumes);
        for (issues, mods) in [
            (&mut predicted.issues_added, pauses),
            (&mut predicted.issues_solved, resumes),
        ] {
            for (issue, name) in issues.iter_mut().zip(mods) {
                issue.paused = Some(name.to_string());
            }
        }
        let outcome = plan_outcome(&plan, Some("Default"), &view);
        let after = " kjk did not say how \"Default\" is after this change.";
        assert_eq!(outcome, format!("{expected}{after}"));
    }
}
