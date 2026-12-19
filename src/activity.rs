//! What the Activity panel and the approval banner show, worked out from
//! the service's history and plans: which change the next undo takes back,
//! how to undo the changes of one AI session, and plain sentences for the
//! commands of a plan.

use crate::service::view::{count, HistoryLine, Live, Plan, PERSON};
use serde_json::Value;

/// The summary of an undo and of a redo in kjk's history.
pub const UNDO_SUMMARY: &str = "Took back a change.";
pub const REDO_SUMMARY: &str = "Applied a change again.";

/// How long after an AI's change the Activity dot stays on, in seconds.
pub const RECENT: u64 = 60;

/// What a revision did to the undo stack.
enum Step {
    /// A change that undo can take back, including a restore.
    Change,
    /// An undo of the revision it names, or of the newest one.
    Undo(Option<u64>),
    /// A redo of the revision it names, or of the newest undone one.
    Redo(Option<u64>),
}

fn step(line: &HistoryLine) -> Step {
    if line.undo_of.is_some() || line.summary() == UNDO_SUMMARY {
        Step::Undo(line.undo_of)
    } else if line.redo_of.is_some() || line.summary() == REDO_SUMMARY {
        Step::Redo(line.redo_of)
    } else {
        Step::Change
    }
}

/// The revisions that undo can take back, oldest first, as kjk keeps them:
/// a change goes on the stack and empties the redo stack, an undo moves
/// its revision to the redo stack, and a redo puts its own revision on the
/// stack. `history` is newest first, as the service sends it. Revisions
/// older than the history are not known, so the stack can be shorter than
/// kjk's.
pub fn undo_stack(history: &[HistoryLine]) -> Vec<u64> {
    let (mut undo, mut redo): (Vec<u64>, Vec<u64>) = (Vec::new(), Vec::new());
    for line in history.iter().rev() {
        match step(line) {
            Step::Change => {
                undo.push(line.rev);
                redo.clear();
            }
            Step::Undo(of) => {
                let taken = match of {
                    Some(rev) => undo
                        .iter()
                        .position(|r| *r == rev)
                        .map(|at| undo.remove(at)),
                    None => undo.pop(),
                };
                redo.extend(taken);
            }
            Step::Redo(of) => {
                match of {
                    Some(rev) => redo.retain(|r| *r != rev),
                    None => {
                        redo.pop();
                    }
                }
                undo.push(line.rev);
            }
        }
    }
    undo
}

/// The revision that the next undo takes back.
pub fn next_undo(history: &[HistoryLine]) -> Option<u64> {
    undo_stack(history).last().copied()
}

/// How the launcher takes back a set of revisions, such as the changes of
/// one AI session: it puts the profiles back as they were before the
/// oldest of them. `later` are the other revisions after that one, which
/// the restore takes back too, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct UndoPlan {
    pub restore_to: u64,
    pub later: Vec<HistoryLine>,
}

/// The plan that takes back `revs`, or `None` when there is nothing to
/// take back.
pub fn undo_plan(history: &[HistoryLine], revs: &[u64]) -> Option<UndoPlan> {
    let first = *revs.iter().min()?;
    Some(UndoPlan {
        restore_to: first.saturating_sub(1),
        later: (history.iter())
            .filter(|line| line.rev > first && !revs.contains(&line.rev))
            .cloned()
            .collect(),
    })
}

/// The changes of the newest AI session that undo can still take back,
/// newest first. A session is the AI's connection, or its run of command
/// line changes.
pub fn session_changes(history: &[HistoryLine]) -> Vec<HistoryLine> {
    let stack = undo_stack(history);
    let open = |line: &&HistoryLine| line.ai && stack.contains(&line.rev);
    let Some(newest) = history.iter().find(open) else {
        return Vec::new();
    };
    let session = newest.session.clone();
    (history.iter())
        .filter(open)
        .filter(|line| line.session == session && line.actor == newest.actor)
        .cloned()
        .collect()
}

/// Whether the Activity button shows its AI dot: an AI is connected, a
/// plan waits, or an AI changed mods within `RECENT` seconds of `now`.
pub fn ai_active(live: Option<&Live>, history: &[HistoryLine], plans: &[Plan], now: u64) -> bool {
    live.is_some_and(|live| live.ais().next().is_some())
        || plans.iter().any(Plan::waiting)
        || (history.iter()).any(|line| line.ai && line.time + RECENT >= now)
}

/// The names of the connected AIs, for the Activity button's pointer text.
pub fn ai_names(live: Option<&Live>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for ai in live.into_iter().flat_map(Live::ais) {
        if !names.contains(&ai.name) {
            names.push(ai.name.clone());
        }
    }
    names
}

/// The actor as the Activity panel names it: "You" for the player.
pub fn actor_words(line: &HistoryLine) -> &str {
    if line.actor == PERSON {
        "You"
    } else {
        &line.actor
    }
}

/// A command of a plan as a sentence, with each mod by its title, such as
/// "Turn off Robes." `title` gives a mod's title from its name.
pub fn command_sentence(cmd: &Value, title: &dyn Fn(&str) -> String) -> String {
    let text = |key: &str| cmd.get(key).and_then(Value::as_str).unwrap_or("");
    let name = || title(text("name"));
    match text("cmd") {
        "add" => {
            let path = text("path");
            let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
            match cmd.get("option").and_then(Value::as_str) {
                Some(option) => format!("Add {file}, {option}."),
                None => format!("Add {file}."),
            }
        }
        "enable" => format!("Turn on {}.", name()),
        "disable" => format!("Turn off {}.", name()),
        "move" => match cmd.get("to") {
            Some(Value::Object(place)) => match place.iter().next() {
                Some((side, Value::String(other))) => {
                    format!("Move {} {side} {}.", name(), title(other))
                }
                _ => format!("Move {}.", name()),
            },
            Some(Value::String(end)) => format!("Move {} to the {end}.", name()),
            _ => format!("Move {}.", name()),
        },
        "remove" => format!("Remove {}.", name()),
        "pin" => format!("Pin {}.", name()),
        "unpin" => format!("Unpin {}.", name()),
        "option" => format!("Set {} of {} to {}.", text("key"), name(), text("value")),
        "prefer" => format!("Use {}'s copy of {}.", name(), text("file")),
        "keep" => format!(
            "Keep {} after {}.",
            title(text("then")),
            title(text("first"))
        ),
        "undo" => "Take back the last change.".into(),
        "redo" => "Apply the last undone change again.".into(),
        "restore" => format!(
            "Put the profiles back as they were at revision {}.",
            cmd.get("rev").and_then(Value::as_u64).unwrap_or(0)
        ),
        other => format!("Run the command {other}."),
    }
}

/// A command as kjk's command line writes it, such as `disable robes`, for
/// the plan's details.
pub fn command_text(cmd: &Value) -> String {
    let word = |value: &Value| match value {
        Value::String(text) => text.clone(),
        Value::Object(place) => (place.iter())
            .map(|(side, other)| format!("{side} {}", other.as_str().unwrap_or("")))
            .collect::<Vec<_>>()
            .join(" "),
        other => other.to_string(),
    };
    let fields: Vec<(&String, &Value)> = cmd
        .as_object()
        .map(|fields| fields.iter().filter(|(key, _)| *key != "cmd").collect())
        .unwrap_or_default();
    let named = |key: &str| ["name", "path", "slug", "key"].contains(&key);
    let mut words = vec![cmd.get("cmd").map(word).unwrap_or_default()];
    words.extend(
        (fields.iter())
            .filter(|(key, _)| named(key))
            .map(|(_, value)| word(value)),
    );
    words.extend(
        (fields.iter())
            .filter(|(key, _)| !named(key))
            .map(|(key, value)| format!("--{key} {}", word(value))),
    );
    words.join(" ")
}

/// The banner's title for a plan, such as "Claude Code wants to make 3
/// changes".
pub fn plan_title(plan: &Plan) -> String {
    let n = plan.commands().len().max(1);
    if n == 1 {
        format!("{} wants to make a change", plan.actor)
    } else {
        format!("{} wants to make {}", plan.actor, count(n, "change"))
    }
}

/// What the profile is like after the plan, such as "After these changes,
/// Restored and fixed is still ready to play. It has 1 warning."
pub fn plan_outcome(plan: &Plan, profile: &str) -> String {
    let these = if plan.commands().len() > 1 {
        "these changes"
    } else {
        "this change"
    };
    let Some(health) = &plan.predicted.health else {
        return format!("kjk did not say how {profile} looks after {these}.");
    };
    let mut text = if health.cant_start() {
        format!("After {these}, {profile} cannot start.")
    } else if health.problems > 0 {
        format!("After {these}, {profile} starts, and kjk pauses the mods with problems.")
    } else {
        format!("After {these}, {profile} is still ready to play.")
    };
    let counts: Vec<String> = [(health.problems, "problem"), (health.warnings, "warning")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| count(n, word))
        .collect();
    if !counts.is_empty() {
        text.push_str(&format!(" It has {}.", counts.join(" and ")));
    }
    if plan.reason == "saves_need_mod" {
        let saves = plan.saves_count.unwrap_or(0);
        text.push_str(&format!(
            " {} {} a mod that this plan removes.",
            count(saves, "save"),
            if saves == 1 { "uses" } else { "use" }
        ));
    }
    text
}

#[cfg(test)]
mod tests;
