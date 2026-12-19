use super::*;
use crate::service::view::{Connected, Health, Predicted};
use serde_json::json;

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

/// A history as (actor, summary) pairs, and the undo stack it leaves.
type StackCase<'a> = (&'a [(&'a str, &'a str)], &'a [u64]);

/// What the Activity dot reads, and whether it shows.
type DotCase<'a> = (Option<&'a Live>, &'a [HistoryLine], &'a [Plan], u64, bool);

#[test]
fn the_undo_stack_follows_kjks_undo_and_redo() {
    let cases: [StackCase; 6] = [
        (&[(PERSON, "a"), (PERSON, "b")], &[1, 2]),
        (
            &[(PERSON, "a"), (PERSON, "b"), (PERSON, UNDO_SUMMARY)],
            &[1],
        ),
        (
            &[
                (PERSON, "a"),
                (PERSON, UNDO_SUMMARY),
                (PERSON, UNDO_SUMMARY),
            ],
            &[],
        ),
        // A redo puts its own revision on the stack.
        (
            &[
                (PERSON, "a"),
                (PERSON, "b"),
                (PERSON, UNDO_SUMMARY),
                (PERSON, REDO_SUMMARY),
            ],
            &[1, 4],
        ),
        // A new change empties the redo stack.
        (
            &[
                (PERSON, "a"),
                (PERSON, UNDO_SUMMARY),
                (PERSON, "b"),
                (PERSON, REDO_SUMMARY),
            ],
            &[3, 4],
        ),
        // A restore counts as a change.
        (
            &[
                (PERSON, "a"),
                (C, "b"),
                (PERSON, "Put the profiles back as they were at revision 1."),
            ],
            &[1, 2, 3],
        ),
    ];
    for (lines, expected) in cases {
        let history = history(lines);
        assert_eq!(undo_stack(&history), expected, "{lines:?}");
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

#[test]
fn undo_plan_restores_before_the_oldest_revision_and_names_the_others() {
    let history = history(&[(PERSON, "a"), (C, "b"), (PERSON, "c"), (C, "d")]);
    let plan = undo_plan(&history, &[2, 4]).unwrap();
    assert_eq!(plan.restore_to, 1);
    assert_eq!(
        plan.later.iter().map(|l| l.rev).collect::<Vec<_>>(),
        [3],
        "the player's change after the first AI change goes too"
    );
    assert!(undo_plan(&history, &[4]).unwrap().later.is_empty());
    assert!(undo_plan(&history, &[]).is_none());
}

#[test]
fn the_session_changes_are_the_newest_ai_sessions_changes_still_on_the_stack() {
    let mut lines = vec![
        line(5, C, "e", Some("mcp-2")),
        line(4, PERSON, UNDO_SUMMARY, None),
        line(3, C, "c", Some("mcp-2")),
        line(2, C, "b", Some("mcp-2")),
        line(1, C, "a", Some("mcp-1")),
    ];
    // Revision 4 took back revision 3.
    let revs = |h: &[HistoryLine]| session_changes(h).iter().map(|l| l.rev).collect::<Vec<_>>();
    assert_eq!(revs(&lines), [5, 2]);
    lines.drain(..2);
    assert_eq!(revs(&lines), [3, 2]);
    assert!(revs(&history(&[(PERSON, "a")])).is_empty());
}

#[test]
fn the_ai_dot_shows_for_a_connected_ai_a_waiting_plan_or_a_recent_change() {
    let ai = Live {
        clients: vec![Connected {
            kind: "ai".into(),
            name: C.into(),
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

#[test]
fn plan_commands_read_as_sentences_and_as_command_lines() {
    let title = |name: &str| match name {
        "k1cp" => "K1 Community Patch".to_string(),
        other => other.to_string(),
    };
    let cases = [
        (
            json!({ "cmd": "add", "path": "C:\\Downloads\\enclave.zip", "option": "Full install", "at": "end" }),
            "Add enclave.zip, Full install.",
            "add C:\\Downloads\\enclave.zip --at end --option Full install",
        ),
        (
            json!({ "cmd": "disable", "name": "k1cp" }),
            "Turn off K1 Community Patch.",
            "disable k1cp",
        ),
        (
            json!({ "cmd": "move", "name": "k1cp", "to": { "after": "robes" } }),
            "Move K1 Community Patch after robes.",
            "move k1cp --to after robes",
        ),
        (
            json!({ "cmd": "move", "name": "robes", "to": "top" }),
            "Move robes to the top.",
            "move robes --to top",
        ),
        (
            json!({ "cmd": "prefer", "name": "k1cp", "file": "a.dlg" }),
            "Use K1 Community Patch's copy of a.dlg.",
            "prefer k1cp --file a.dlg",
        ),
    ];
    for (cmd, sentence, text) in cases {
        assert_eq!(command_sentence(&cmd, &title), sentence);
        assert_eq!(command_text(&cmd), text);
    }
}

fn plan(commands: usize, health: Option<Health>, reason: &str) -> Plan {
    Plan {
        actor: C.into(),
        reason: reason.into(),
        saves_count: Some(12),
        predicted: Predicted {
            health,
            ..Predicted::default()
        },
        untrusted_metadata: json!({ "commands": vec![json!({ "cmd": "undo" }); commands] }),
        ..Plan::default()
    }
}

#[test]
fn a_plan_says_who_wants_what_and_how_the_profile_looks_after() {
    let health = |state: &str, problems, warnings| Health {
        state: state.into(),
        problems,
        warnings,
        ..Health::default()
    };
    let profile = "Restored and fixed";
    let cases = [
        (
            plan(3, Some(health("ready", 0, 1)), "ask_first"),
            "Claude Code wants to make 3 changes",
            "After these changes, Restored and fixed is still ready to play. It has 1 warning.",
        ),
        (
            plan(1, Some(health("ready", 0, 0)), "ask_first"),
            "Claude Code wants to make a change",
            "After this change, Restored and fixed is still ready to play.",
        ),
        (
            plan(1, Some(health("cant_start", 1, 2)), "saves_need_mod"),
            "Claude Code wants to make a change",
            "After this change, Restored and fixed cannot start. It has 1 problem and 2 warnings. 12 saves use a mod that this plan removes.",
        ),
        (
            plan(2, None, "ask_first"),
            "Claude Code wants to make 2 changes",
            "kjk did not say how Restored and fixed looks after these changes.",
        ),
    ];
    for (plan, title, outcome) in cases {
        assert_eq!(plan_title(&plan), title);
        assert_eq!(plan_outcome(&plan, profile), outcome);
    }
}
