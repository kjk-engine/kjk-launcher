//! What the Activity panel and the approval banner show, worked out from
//! the service's history and plans: which change the next undo takes back,
//! how to undo the changes of one AI session, which changes a restore takes
//! back, and plain sentences for the commands of a plan.

use crate::game_setup;
use crate::service::names::quoted;
use crate::service::view::{actor_name, and_list, count, HistoryLine, Issue, Live, Plan, View};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

/// The summary of an undo and of a redo in kjk's history, and the start of
/// the summary of a restore. The number of the revision follows it.
pub const UNDO_SUMMARY: &str = "Undid a change.";
pub const REDO_SUMMARY: &str = "Redid a change.";
pub const RESTORE_SUMMARY: &str = "Restored the profiles to revision ";

/// How long after an AI's change the Activity dot stays on, in seconds.
pub const RECENT: u64 = 60;

/// How many mods a sentence names before it only counts the rest.
const NAMED: usize = 4;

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

/// The revision that a restore put the profiles back to.
fn restored_to(line: &HistoryLine) -> Option<u64> {
    let rev = line.summary().strip_prefix(RESTORE_SUMMARY)?;
    rev.trim_end_matches('.').parse().ok()
}

/// What the undo and redo lines of a history did.
#[derive(Default)]
struct Played {
    /// The revisions that undo can take back, oldest first.
    undo: Vec<u64>,
    /// The revisions that redo can apply again. The next one is the last.
    redo: Vec<u64>,
    /// The revision that each undo line took back, when it is known.
    taken: HashMap<u64, Option<u64>>,
    /// The revision to which each restore on the undo stack put the
    /// profiles back, also when a redo applied the restore again.
    restores: HashMap<u64, u64>,
}

/// Plays `history`, which is newest first, as kjk does: a change goes on
/// the undo stack and empties the redo stack, an undo moves its revision to
/// the redo stack, and a redo puts its own revision on the undo stack.
fn play<'a>(history: impl DoubleEndedIterator<Item = &'a HistoryLine>) -> Played {
    let mut played = Played::default();
    for line in history.rev() {
        match step(line) {
            Step::Change => {
                played.undo.push(line.rev);
                played.redo.clear();
                if let Some(to) = restored_to(line) {
                    played.restores.insert(line.rev, to);
                }
            }
            Step::Undo(of) => {
                let known = |rev: u64| played.undo.iter().position(|r| *r == rev);
                let taken = match of {
                    Some(rev) => {
                        known(rev).map(|at| played.undo.remove(at));
                        Some(rev)
                    }
                    None => played.undo.pop(),
                };
                played.redo.extend(taken);
                played.taken.insert(line.rev, taken);
            }
            Step::Redo(of) => {
                let again = match of {
                    Some(rev) => {
                        played.redo.retain(|r| *r != rev);
                        Some(rev)
                    }
                    None => played.redo.pop(),
                };
                played.undo.push(line.rev);
                let to = again.and_then(|rev| played.restores.get(&rev).copied());
                played.restores.extend(to.map(|to| (line.rev, to)));
            }
        }
    }
    played
}

/// The revisions that undo can take back, oldest first. `history` is newest
/// first, as the service sends it. Revisions older than the history are not
/// known, so the stack can be shorter than kjk's.
pub fn undo_stack(history: &[HistoryLine]) -> Vec<u64> {
    play(history.iter()).undo
}

/// The revision that the next undo takes back.
pub fn next_undo(history: &[HistoryLine]) -> Option<u64> {
    undo_stack(history).last().copied()
}

/// The revision that the next redo applies again.
pub fn next_redo(history: &[HistoryLine]) -> Option<u64> {
    play(history.iter()).redo.last().copied()
}

impl Played {
    /// The revisions whose change is still in the profiles. That leaves out
    /// a change that an undo took back, and a change that a restore put
    /// away.
    fn in_effect(&self) -> HashSet<u64> {
        let mut kept = HashSet::new();
        let mut put_back_to = u64::MAX;
        for rev in self.undo.iter().rev().filter(|rev| **rev > 0) {
            if *rev > put_back_to {
                continue;
            }
            kept.insert(*rev);
            if let Some(to) = self.restores.get(rev) {
                put_back_to = put_back_to.min(*to);
            }
        }
        kept
    }
}

/// The lines of `history` that a restore to the revision `to` takes back,
/// newest first. These are the changes after `to` that are still in the
/// profiles, and the undos after `to` of a change that is older than `to`.
fn taken_back(history: &[HistoryLine], to: u64) -> Vec<HistoryLine> {
    let played = play(history.iter());
    let in_effect = played.in_effect();
    let undid_older = |rev: u64| match played.taken.get(&rev) {
        Some(Some(taken)) => *taken <= to && !in_effect.contains(taken),
        // The change that this undo took back is older than the history.
        Some(None) => true,
        None => false,
    };
    (history.iter())
        .filter(|line| line.rev > to)
        .filter(|line| in_effect.contains(&line.rev) || undid_older(line.rev))
        .cloned()
        .collect()
}

/// A restore of the profiles of both games, and what it takes back.
#[derive(Clone, Debug, PartialEq)]
pub struct RestorePlan {
    pub to: u64,
    /// Every line that the restore takes back, newest first.
    pub all: Vec<HistoryLine>,
    /// Those of them that the player may not expect. The launcher asks
    /// before a restore that has any.
    pub others: Vec<HistoryLine>,
}

impl RestorePlan {
    fn new(
        history: &[HistoryLine],
        to: u64,
        expected: impl Fn(&HistoryLine) -> bool,
    ) -> RestorePlan {
        let all = taken_back(history, to);
        let others = all.iter().filter(|line| !expected(line)).cloned();
        RestorePlan {
            to,
            others: others.collect(),
            all,
        }
    }

    /// The profiles that the restore changes, for the question about locked
    /// profiles.
    pub fn profiles(&self) -> Vec<String> {
        touched_profiles(&self.all)
    }
}

/// The profiles that `lines` changed, each one once.
pub fn touched_profiles(lines: &[HistoryLine]) -> Vec<String> {
    let profiles: BTreeSet<String> = (lines.iter())
        .flat_map(|line| line.profiles.iter().flatten().cloned())
        .collect();
    profiles.into_iter().collect()
}

/// The restore that takes back `revs`, such as the changes of one AI
/// session: it puts the profiles back as they were before the oldest of
/// them. A revision that is taken back already does not count, and without
/// any other the answer is `None`. The player does not expect the other
/// changes after that one. They also do not expect that one of `revs`
/// changed a profile that `profiles`, the profiles they act on, leaves out.
pub fn undo_plan(
    history: &[HistoryLine],
    revs: &[u64],
    profiles: &[String],
) -> Option<RestorePlan> {
    let in_effect = play(history.iter()).in_effect();
    let first = revs.iter().filter(|rev| in_effect.contains(rev)).min()?;
    let expected = |line: &HistoryLine| revs.contains(&line.rev) && line.only_among(profiles);
    Some(RestorePlan::new(history, first.saturating_sub(1), expected))
}

/// The newest revision, when it is the only one after the revision
/// `before` and the player made it.
pub fn only_change_after(history: &[HistoryLine], before: u64) -> Option<u64> {
    let mut newer = history.iter().filter(|line| line.rev > before);
    match (newer.next(), newer.next()) {
        (Some(line), None) if !line.by_others() => Some(line.rev),
        _ => None,
    }
}

/// kjk's `sentence` about the plan with the id `plan`, in the words of the
/// banner. The player reads "request" there, and the id, such as
/// `p-1766130000-a1b2c3`, says nothing to them.
pub fn about_this_plan(sentence: &str, plan: &str) -> String {
    if plan.is_empty() {
        return sentence.to_string();
    }
    sentence
        .replace(&format!("The plan {plan}"), "This request")
        .replace(&format!("the plan {plan}"), "this request")
}

/// The restore to the revision `to` from the history of `profile`. The
/// player expects that it takes back their own later changes to that
/// profile alone, but not a change that is also in another profile and not
/// the changes that someone else made.
pub fn restore_plan(history: &[HistoryLine], to: u64, profile: &str) -> RestorePlan {
    let expected = |line: &HistoryLine| line.only_in(profile) && !line.by_others();
    RestorePlan::new(history, to, expected)
}

/// The changes of the newest AI session in `profile` that are still in the
/// profile, newest first. A session is the AI's connection, or its run of
/// command line changes. When all of them are taken back, the list is empty.
pub fn session_changes(history: &[HistoryLine], profile: &str) -> Vec<HistoryLine> {
    let by_ai = |line: &&HistoryLine| line.ai && line.touches(profile);
    let Some(newest) = history.iter().find(by_ai) else {
        return Vec::new();
    };
    let in_effect = play(history.iter()).in_effect();
    (history.iter())
        .filter(by_ai)
        .filter(|line| line.session == newest.session && line.actor == newest.actor)
        .filter(|line| in_effect.contains(&line.rev))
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
        let name = actor_name(&ai.name);
        if !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// `names` as mods in a sentence, such as `"Robes" and "TSLRCM"`. A long
/// list names the first mods and counts the rest.
fn mods_words(names: &[&str], view: &View) -> String {
    let quote = |name: &&str| view.names.in_quotes(name);
    if names.len() <= NAMED {
        return and_list(&names.iter().map(quote).collect::<Vec<_>>());
    }
    let mut words: Vec<String> = names[..NAMED - 1].iter().map(quote).collect();
    words.push(count(names.len() - words.len(), "other mod"));
    and_list(&words)
}

/// The name of a part of the game that `foundation` turns on or off.
fn part_words(part: &str) -> &str {
    match part {
        "ja" => "Jedi Academy",
        "override" => "the Override folder",
        "workshop" => "the Steam Workshop items",
        _ => "a part of the game",
    }
}

/// A `combat_mode` command as a sentence.
fn combat_words(cmd: &Value, view: &View) -> String {
    match cmd.get("mode").and_then(Value::as_str) {
        None => "Let the game's settings choose the combat mode.".into(),
        Some(mode) => match game_setup::mode_name(mode) {
            Some(name) => format!("Set the combat mode to {name}."),
            None => format!(
                "Use the combat mode of the mod {}.",
                mods_words(&[mode], view)
            ),
        },
    }
}

/// Where a command moves something, with `name` for the thing it names,
/// such as `to just above "Robes"`. `None` for a place that this launcher
/// does not know.
fn place_words(cmd: &Value, name: impl Fn(&str) -> String) -> Option<String> {
    match cmd.get("to")? {
        Value::String(end) => Some(match end.as_str() {
            "top" => "to the top".into(),
            _ => "to the bottom".into(),
        }),
        place => {
            let (side, other) = place.as_object()?.iter().next()?;
            let side = if side == "before" { "above" } else { "below" };
            Some(format!("to just {side} {}", name(other.as_str()?)))
        }
    }
}

/// The text field `key` of a command, or "" without one.
fn field<'a>(cmd: &'a Value, key: &str) -> &'a str {
    cmd.get(key).and_then(Value::as_str).unwrap_or("")
}

/// The texts of the list `key` of a command.
fn list<'a>(cmd: &'a Value, key: &str) -> Vec<&'a str> {
    let items = cmd.get(key).and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// Whether the switch `key` of a command is on.
fn on(cmd: &Value, key: &str) -> bool {
    cmd.get(key).and_then(Value::as_bool) == Some(true)
}

fn rev(cmd: &Value) -> u64 {
    cmd.get("rev").and_then(Value::as_u64).unwrap_or(0)
}

/// The last part of a path, which names the file or the folder.
fn file_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// A command of a plan as a sentence, such as `Turn off "Robes".` Every
/// text that a mod or an AI wrote stands in quotes. `view` has the names of
/// the mods and of the profiles.
pub fn command_sentence(cmd: &Value, view: &View) -> String {
    let text = |key: &str| field(cmd, key);
    let quote = |key: &str| quoted(text(key));
    let mods = |names: &[&str]| mods_words(names, view);
    let name = || mods(&[text("name")]);
    let many = || mods(&list(cmd, "mods"));
    let profile = |key: &str| view.profile_in_words(text(key));
    let switched = |key: &str| if on(cmd, key) { "on" } else { "off" };
    let item = || {
        format!(
            "the Steam Workshop item {}",
            view.item_in_words(text("item"))
        )
    };
    let moved = |what: String, name: &dyn Fn(&str) -> String| match place_words(cmd, name) {
        Some(place) => format!("Move {what} {place}."),
        None => format!("Move {what}."),
    };
    match text("cmd") {
        "add" => {
            let option = match cmd.get("option").and_then(Value::as_str) {
                Some(option) => format!(" with the install option {}", quoted(option)),
                None => String::new(),
            };
            let off = if on(cmd, "off") { ", turned off" } else { "" };
            format!("Add {}{option}{off}.", quoted(file_name(text("path"))))
        }
        "enable" => format!("Turn on {}.", name()),
        "disable" => format!("Turn off {}.", name()),
        "remove" => format!("Remove {} from the profile.", name()),
        "pin" => format!("Pin {}.", name()),
        "unpin" => format!("Unpin {}.", name()),
        "move" => moved(name(), &|other| mods(&[other])),
        "option" => format!(
            "Set the option {} of {} to {}.",
            quote("key"),
            name(),
            quote("value")
        ),
        "prefer" => format!("Use the copy of {} from {}.", quote("file"), name()),
        "keep" => format!(
            "Always keep {} below {}.",
            mods(&[text("then")]),
            mods(&[text("first")])
        ),
        "ignore" => format!("Ignore the warning {} for {}.", quote("code"), many()),
        "unignore" => format!("Show the warning {} for {} again.", quote("code"), many()),
        "foundation" => format!("Turn {} {}.", switched("on"), part_words(text("part"))),
        "combat_mode" => combat_words(cmd, view),
        "workshop_item" => format!("Turn {} {}.", switched("on"), item()),
        "workshop_move" => moved(item(), &|other| view.item_in_words(other)),
        "group_new" => format!("Make the group {}.", quote("name")),
        "group_rename" => format!("Rename the group {} to {}.", quote("name"), quote("to")),
        "group_remove" => format!("Remove the group {} and keep its mods.", quote("name")),
        "group_add" => format!("Put {} into the group {}.", many(), quote("name")),
        "ungroup" if list(cmd, "mods").len() == 1 => format!("Take {} out of its group.", many()),
        "ungroup" => format!("Take {} out of their groups.", many()),
        "lock" if on(cmd, "on") => "Lock the profile for a playthrough.".into(),
        "lock" => "Unlock the profile.".into(),
        "profile_new" => format!(
            "Make the profile {} for {}.",
            quote("name"),
            crate::adding::game_name(text("game"))
        ),
        "profile_copy" => format!("Copy the profile {} as {}.", profile("from"), quote("name")),
        "profile_use" => format!("Switch to the profile {}.", profile("slug")),
        "profile_rename" => format!(
            "Rename the profile {} to {}.",
            profile("slug"),
            quote("name")
        ),
        "profile_delete" => format!("Delete the profile {}.", profile("slug")),
        "profile_import" => format!(
            "Import a profile from the file {}.",
            quoted(file_name(text("path")))
        ),
        "library_delete" => {
            let id = text("key").split('@').next().unwrap_or_default();
            format!("Delete {} from the library.", mods(&[id]))
        }
        "undo" => "Undo the last change.".into(),
        "redo" => "Redo the last undone change.".into(),
        "restore" => format!(
            "Restore the profiles of both games to revision {}.",
            rev(cmd)
        ),
        _ => format!(
            "Run a command that this launcher does not know: {}.",
            quote("cmd")
        ),
    }
}

/// `text` as one word of kjk's command line. A text that is empty, or that
/// has a space, a quote or a backslash, goes in quotes.
fn word(text: &str) -> String {
    let plain = |c: char| !c.is_whitespace() && c != '"' && c != '\\';
    if !text.is_empty() && text.chars().all(plain) {
        return text.to_string();
    }
    let inside = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{inside}\"")
}

/// A command as kjk's command line takes it, such as `disable robes`, for
/// the plan's details.
pub fn command_text(cmd: &Value) -> String {
    let text = |key: &str| field(cmd, key).to_string();
    // The words that follow the command's own words.
    let fields = |keys: &[&str]| keys.iter().map(|key| text(key)).collect::<Vec<String>>();
    let option = |name: &str, key: &str| match cmd.get(key).and_then(Value::as_str) {
        Some(value) => vec![format!("--{name}"), value.to_string()],
        None => Vec::new(),
    };
    let mods = || {
        list(cmd, "mods")
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let kind = text("cmd");
    let (command, words): (&str, Vec<String>) = match kind.as_str() {
        "add" => {
            let off = if on(cmd, "off") {
                vec!["--off".to_string()]
            } else {
                Vec::new()
            };
            let words = [
                fields(&["path"]),
                option("option", "option"),
                off,
                option("at", "at"),
            ];
            ("add", words.concat())
        }
        "enable" | "disable" | "remove" | "pin" | "unpin" => (kind.as_str(), fields(&["name"])),
        "move" => {
            let mut words = fields(&["name"]);
            match cmd.get("to") {
                Some(Value::Object(place)) => {
                    for (side, other) in place {
                        words.push(side.clone());
                        words.push(other.as_str().unwrap_or("").to_string());
                    }
                }
                _ => words.push(text("to")),
            }
            ("move", words)
        }
        "option" => ("option", fields(&["name", "key", "value"])),
        "prefer" => ("prefer", fields(&["name", "file"])),
        "keep" => ("keep", vec![text("then"), "after".into(), text("first")]),
        "ignore" | "unignore" => (kind.as_str(), [fields(&["code"]), mods()].concat()),
        "foundation" => {
            let switch = if on(cmd, "on") { "on" } else { "off" };
            ("foundation", vec![text("part"), switch.into()])
        }
        "combat_mode" => {
            let mode = cmd.get("mode").and_then(Value::as_str);
            ("combat-mode", vec![mode.unwrap_or("settings").to_string()])
        }
        "workshop_item" if on(cmd, "on") => ("workshop on", fields(&["item"])),
        "workshop_item" => ("workshop off", fields(&["item"])),
        "workshop_move" => match cmd.get("to").and_then(Value::as_object) {
            Some(place) => {
                let to = place.iter().flat_map(|(side, other)| {
                    let other = other.as_str().unwrap_or_default();
                    [format!("--{side}"), other.to_string()]
                });
                (
                    "workshop move",
                    fields(&["item"]).into_iter().chain(to).collect(),
                )
            }
            // The command line has no words for the top and the bottom.
            None => return cmd.to_string(),
        },
        "group_new" => ("group new", fields(&["name"])),
        "group_rename" => ("group rename", fields(&["name", "to"])),
        "group_remove" => ("group remove", fields(&["name"])),
        "group_add" => ("group add", [fields(&["name"]), mods()].concat()),
        "ungroup" => ("ungroup", mods()),
        "lock" => (if on(cmd, "on") { "lock" } else { "unlock" }, Vec::new()),
        "profile_new" => {
            let words = [
                fields(&["name"]),
                option("game", "game"),
                option("from", "from"),
            ];
            ("profile new", words.concat())
        }
        "profile_copy" => ("profile copy", fields(&["from", "name"])),
        "profile_use" => ("profile use", fields(&["slug"])),
        "profile_rename" => ("profile rename", fields(&["slug", "name"])),
        "profile_delete" => ("profile delete", fields(&["slug"])),
        "profile_import" => {
            let words = [fields(&["path"]), option("name", "name")];
            ("profile import", words.concat())
        }
        "library_delete" => ("library delete", fields(&["key"])),
        "restore" => ("restore", vec![rev(cmd).to_string()]),
        // `undo`, `redo`, and a command that this launcher does not know.
        other => return word(other),
    };
    let words: Vec<String> = words.iter().map(|text| word(text)).collect();
    [vec![command.to_string()], words].concat().join(" ")
}

/// The plan that the banner over `profile` shows. The plan `shown`, which
/// the banner shows already, stays while it waits. It also stays when it
/// expired or went out of date, so that the player reads why they cannot
/// approve it. Without such a plan, the banner shows the oldest waiting plan
/// that the player did not put away. A plan for another profile never shows
/// there. A plan that names no profile shows over every profile.
pub fn banner_plan(
    plans: &[Plan],
    shown: Option<&Plan>,
    dismissed: &BTreeSet<String>,
    profile: &str,
) -> Option<Plan> {
    let here = |plan: &Plan| {
        (plan.profile.as_deref()).is_none_or(|for_profile| for_profile == profile)
            && !dismissed.contains(&plan.plan_id)
    };
    let stays = shown.filter(|shown| here(shown)).and_then(|shown| {
        match plans.iter().find(|plan| plan.plan_id == shown.plan_id) {
            Some(plan) if plan.waiting() => Some(plan.clone()),
            Some(plan) if ["stale", "expired"].contains(&plan.status.as_str()) => {
                Some(plan.clone())
            }
            // The player or another program answered the plan.
            Some(_) => None,
            // A plan that the service forgot while it waited counts as out
            // of date.
            None if shown.waiting() => Some(Plan {
                status: "stale".into(),
                ..shown.clone()
            }),
            None => Some(shown.clone()),
        }
    });
    stays.or_else(|| {
        (plans.iter())
            .find(|plan| plan.waiting() && here(plan))
            .cloned()
    })
}

/// The waiting plans that are for another profile than `profile`.
pub fn plans_elsewhere<'a>(
    plans: &'a [Plan],
    profile: Option<&'a str>,
) -> impl Iterator<Item = &'a Plan> {
    (plans.iter()).filter(move |plan| {
        plan.waiting() && plan.profile.is_some() && plan.profile.as_deref() != profile
    })
}

/// The banner's title for a plan, such as "Claude Code wants to make 3
/// changes".
pub fn plan_title(plan: &Plan) -> String {
    let actor = actor_name(&plan.actor);
    match plan.commands().len() {
        0 | 1 => format!("{actor} wants to make a change"),
        n => format!("{actor} wants to make {}", count(n, "change")),
    }
}

/// "1 problem and 2 warnings" for `issues`, or `None` without any. `new`
/// is a word before each of them, such as "new ". The problems that pause
/// the mods `named` do not count, because the plan's text names those mods.
fn issues_words(issues: &[Issue], named: &[String], new: &str) -> Option<String> {
    let told = |issue: &&Issue| {
        issue
            .paused
            .as_ref()
            .is_some_and(|name| named.contains(name))
    };
    let (problems, warnings): (Vec<&Issue>, Vec<&Issue>) =
        (issues.iter().filter(|issue| !told(issue))).partition(|issue| issue.is_problem());
    counts_words(problems.len(), warnings.len(), new)
}

fn counts_words(problems: usize, warnings: usize, new: &str) -> Option<String> {
    let words: Vec<String> = [(problems, "problem"), (warnings, "warning")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| count(n, &format!("{new}{word}")))
        .collect();
    (!words.is_empty()).then(|| and_list(&words))
}

/// What the plan does to the profile with the name `profile`: the mods that
/// it pauses and brings back, the problems and warnings that it solves and
/// brings, how the profile is after it, and how many saves use a mod that
/// the plan takes away. `view` has the names of the mods.
pub fn plan_outcome(plan: &Plan, profile: Option<&str>, view: &View) -> String {
    let (these, take) = if plan.commands().len() > 1 {
        ("these changes", "turn off, remove or pause")
    } else {
        ("this change", "turns off, removes or pauses")
    };
    let profile = profile.map_or("the profile".into(), quoted);
    let predicted = &plan.predicted;
    let mut sentences: Vec<String> = Vec::new();
    for (does, mods) in [
        ("pauses", &predicted.pauses),
        ("brings back", &predicted.resumes),
    ] {
        if !mods.is_empty() {
            let names: Vec<&str> = mods.iter().map(String::as_str).collect();
            sentences.push(format!("This {does} {}.", mods_words(&names, view)));
        }
    }
    let solves = issues_words(&predicted.issues_solved, &predicted.resumes, "")
        .map(|n| format!("solves {n}"));
    let brings = issues_words(&predicted.issues_added, &predicted.pauses, "new ")
        .map(|n| format!("brings {n}"));
    let added = brings.is_some();
    let does: Vec<String> = solves.into_iter().chain(brings).collect();
    if !does.is_empty() {
        sentences.push(format!("This {}.", and_list(&does)));
    }
    match &predicted.health {
        None => sentences.push(format!("kjk did not say how {profile} is after {these}.")),
        Some(health) => {
            let counts = health.counts();
            sentences.push(if health.cant_start() {
                format!("After {these}, the game cannot start with {profile}.")
            } else if counts.paused > 0 {
                let mods = count(counts.paused, "mod");
                format!("After {these}, the game can start with {profile}, and kjk pauses {mods}.")
            } else {
                format!("After {these}, {profile} is ready to play.")
            });
            if let Some(left) = counts_words(counts.problems, counts.warnings, "") {
                let still = if added { "" } else { "still " };
                sentences.push(format!("The profile {still}has {left}."));
            }
        }
    }
    if plan.reason == "saves_need_mod" {
        let saves = plan.saves_count.unwrap_or(0);
        sentences.push(format!(
            "{} {} a mod that {these} {take}.",
            count(saves, "save"),
            if saves == 1 { "uses" } else { "use" }
        ));
    }
    sentences.join(" ")
}

#[cfg(test)]
mod tests;
