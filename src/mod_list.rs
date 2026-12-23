//! The Mods tab's load order list without its drawing (section 6.3 of
//! `docs/mod-manager-plan.md` in kjk). This module decides which lines the
//! list shows, what the filter keeps, what the selection is, which commands
//! a move, a toggle or a pin sends, which rows replace each other's files,
//! and which rows flash after another program changed them. The window
//! draws what this module decides, and the tests check the decisions
//! without a window.

use crate::game_setup::{self, Part, Unfolded};
use crate::service::view::{Change, Group, Issue, Listing, ModRow, PERSON};
use eframe::egui::{Key, Modifiers};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a row flashes after another program changed it.
pub const FLASH: Duration = Duration::from_secs(2);

/// How long the flash stays at full strength before it fades out.
const FLASH_FULL: Duration = Duration::from_millis(1500);

/// The fold key of the mods that follow a group but belong to no group.
pub const NO_GROUP: &str = "";

/// The underline tabs of the filter strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    All,
    /// Only the mods with a problem or a warning.
    Issues,
}

/// The sub-filters of `Filter ▾` that the launcher can apply by itself.
/// `Updates` and `Workshop` wait for the mod index and for Workshop rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Only {
    /// The player's own mods in My mods.
    Mine,
    /// The mods that are turned off.
    Off,
}

impl Only {
    pub const ALL: [Only; 2] = [Only::Mine, Only::Off];

    pub fn label(self) -> &'static str {
        match self {
            Only::Mine => "My mods",
            Only::Off => "Off",
        }
    }
}

/// What the filter strip keeps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub tab: Tab,
    pub only: Option<Only>,
    /// The words in the search field.
    pub search: String,
    /// The mod slugs whose shipped file names match `search`, from the
    /// service's `files` query.
    pub file_matches: BTreeSet<String>,
    /// The mods of the list that are the player's own mods in My mods.
    pub mine: Arc<BTreeSet<String>>,
}

impl Filter {
    /// Whether the filter hides any mod. While it does, the list cannot be
    /// dragged and `Alt+Up` and `Alt+Down` do nothing.
    pub fn active(&self) -> bool {
        self.tab != Tab::All || self.only.is_some() || !self.search.trim().is_empty()
    }

    fn keeps(&self, only: Only, row: &ModRow) -> bool {
        match only {
            Only::Mine => self.mine.contains(&row.name),
            Only::Off => !row.enabled,
        }
    }

    /// The test that says whether the list shows a mod, from its row and
    /// its marks.
    fn test(&self) -> impl Fn(&ModRow, Option<&Marks>) -> bool + '_ {
        let search = self.search.trim().to_lowercase();
        move |row, marks| {
            (self.tab == Tab::All || flagged(row, marks))
                && self.only.is_none_or(|only| self.keeps(only, row))
                && (search.is_empty()
                    || row.name.to_lowercase().contains(&search)
                    || row.title().to_lowercase().contains(&search)
                    || self.file_matches.contains(&row.name))
        }
    }
}

/// What the list shows beside one mod: its problems, its warnings, and the
/// mods it replaces files of or that replace its files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub problems: usize,
    pub warnings: usize,
    /// The places in `Listing::issues` of the issues that name the mod.
    issues: Vec<usize>,
    /// The earlier mods whose files this mod replaces.
    pub replaces: BTreeSet<String>,
    /// The later mods that replace files of this mod.
    pub replaced_by: BTreeSet<String>,
}

impl Marks {
    /// Whether the mod has a problem or a warning.
    pub fn flagged(&self) -> bool {
        self.problems + self.warnings > 0
    }
}

/// Whether the mod of `row` belongs under the tab Issues.
fn flagged(row: &ModRow, marks: Option<&Marks>) -> bool {
    row.paused.is_some() || marks.is_some_and(Marks::flagged)
}

/// The marks of every mod that an issue names. Services with
/// `pair_warnings` send one warning for each pair of mods, and older
/// services send one for each file. The replacement counters count unique
/// partner mods, so both work the same way.
pub fn marks(listing: &Listing) -> HashMap<String, Marks> {
    let position: HashMap<&str, usize> = (listing.mods.iter().enumerate())
        .map(|(at, row)| (row.name.as_str(), at))
        .collect();
    let mut marks: HashMap<String, Marks> = HashMap::new();
    for (at, issue) in listing.issues.iter().enumerate() {
        for name in &issue.mods {
            let mark = marks.entry(name.clone()).or_default();
            mark.issues.push(at);
            if issue.is_problem() {
                mark.problems += 1;
            } else {
                mark.warnings += 1;
            }
        }
        if !issue.replaces() {
            continue;
        }
        for earlier in &issue.mods {
            for later in &issue.mods {
                let (Some(a), Some(b)) =
                    (position.get(earlier.as_str()), position.get(later.as_str()))
                else {
                    continue;
                };
                if a < b {
                    let entry = marks.entry(later.clone()).or_default();
                    entry.replaces.insert(earlier.clone());
                    let entry = marks.entry(earlier.clone()).or_default();
                    entry.replaced_by.insert(later.clone());
                }
            }
        }
    }
    marks
}

/// The status chip of a mod row, besides the name of an AI during a flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    /// The mod's files are gone from the disk (`M109`). The chip is red.
    FilesMissing,
    /// The mod waits while Jedi Academy is off or missing.
    NeedsAcademy,
    /// Another problem pauses the mod, and the game starts without it.
    Paused,
}

impl Chip {
    /// The chip of `row`, a mod of `listing`.
    pub fn of(listing: &Listing, row: &ModRow) -> Option<Chip> {
        match row.paused.as_deref()? {
            "M109" => Some(Chip::FilesMissing),
            _ if game_setup::waits(listing, row) => Some(Chip::NeedsAcademy),
            _ => Some(Chip::Paused),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Chip::FilesMissing => "Files missing",
            Chip::NeedsAcademy => "Needs Jedi Academy",
            Chip::Paused => "Paused",
        }
    }
}

/// The partner tint of a row while another mod is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Partner {
    /// The selected mod replaces files of this earlier mod. The tint is
    /// green.
    Earlier,
    /// This later mod replaces files of the selected mod. The tint is amber.
    Later,
}

/// The partner tint of `name` while `selected` is the only selected mod.
pub fn partner(marks: &HashMap<String, Marks>, selected: &str, name: &str) -> Option<Partner> {
    let mark = marks.get(selected)?;
    if mark.replaces.contains(name) {
        Some(Partner::Earlier)
    } else if mark.replaced_by.contains(name) {
        Some(Partner::Later)
    } else {
        None
    }
}

/// One 28-pixel line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// The Game setup row, folded or unfolded.
    Setup,
    /// A part of the game while Game setup is unfolded.
    Part(Part),
    /// A Steam Workshop item while the items are unfolded, as its index in
    /// `game_setup::items`.
    Item(usize),
    /// A group's header. `key` is the group's name, or `NO_GROUP` for mods
    /// after a group that belong to no group. The header stands above
    /// `count` mods, from the mod at place `first` in the load order (the
    /// first mod is at place 0). `shown` is the number of those mods that
    /// the filter keeps, which the header shows. Without a filter, it is
    /// `count`.
    Group {
        key: String,
        first: usize,
        count: usize,
        shown: usize,
        folded: bool,
    },
    /// A mod, as its index in `Listing::mods` and its priority number. The
    /// first mod is number 1, and a mod with a higher number replaces the
    /// files of mods with lower numbers.
    Mod { index: usize, number: usize },
}

/// The lines of the list, and how many mods the filter shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lines {
    pub lines: Vec<Line>,
    /// How many mods the filter keeps, in folded groups too.
    pub shown: usize,
    /// How many mods the profile has.
    pub total: usize,
}

impl Lines {
    /// The names of the mod rows in the order the list shows them.
    pub fn names<'a>(&self, listing: &'a Listing) -> Vec<&'a str> {
        (self.lines.iter())
            .filter_map(|line| match line {
                Line::Mod { index, .. } => Some(listing.mods[*index].name.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The position of the row of mod `name`.
    pub fn row_of(&self, listing: &Listing, name: &str) -> Option<usize> {
        self.lines.iter().position(
            |line| matches!(line, Line::Mod { index, .. } if listing.mods[*index].name == name),
        )
    }
}

/// How the list is folded and filtered.
#[derive(Clone, Copy, Debug)]
pub struct Shape<'a> {
    pub filter: &'a Filter,
    /// The keys of the folded groups.
    pub folded: &'a BTreeSet<String>,
    pub setup: Unfolded,
    pub marks: &'a HashMap<String, Marks>,
}

/// The lines of `listing`: Game setup, then each mod in load order under
/// its group's header. A header starts each run of mods of one group. When
/// the profile has groups, mods that follow a group and belong to none get a
/// header of their own, so that they do not seem to belong to the group
/// above. The filter shows the headers of groups with a kept mod only, and
/// it unfolds every group, so that each kept mod shows.
pub fn lines(listing: &Listing, shape: Shape) -> Lines {
    let mut out = Lines {
        lines: vec![Line::Setup],
        ..Lines::default()
    };
    out.lines.extend(game_setup::lines(listing, shape.setup));
    let filtering = shape.filter.active();
    let mods: Vec<(usize, &ModRow)> = (listing.mods.iter().enumerate())
        .filter(|(_, row)| !row.foundation())
        .collect();
    out.total = mods.len();
    let groups = listing.group_names();
    let group_of = |row: &ModRow| groups.get(row.name.as_str()).copied();
    let keeps = shape.filter.test();
    let mut at = 0;
    while at < mods.len() {
        let group = group_of(mods[at].1);
        let run = mods[at..]
            .iter()
            .take_while(|(_, row)| group_of(row) == group)
            .count();
        let header = group.or_else(|| {
            let after_group = at > 0 && listing.groups.as_ref().is_some_and(|g| !g.is_empty());
            after_group.then_some(NO_GROUP)
        });
        let kept: Vec<(usize, usize)> = (at..at + run)
            .filter(|i| {
                let (_, row) = mods[*i];
                keeps(row, shape.marks.get(&row.name))
            })
            .map(|i| (mods[i].0, i + 1))
            .collect();
        out.shown += kept.len();
        let mut folded = false;
        if let Some(key) = header {
            if !(filtering && kept.is_empty()) {
                folded = !filtering && shape.folded.contains(key);
                out.lines.push(Line::Group {
                    key: key.to_string(),
                    first: at,
                    count: run,
                    shown: kept.len(),
                    folded,
                });
            }
        }
        if !folded {
            out.lines.extend(
                kept.into_iter()
                    .map(|(index, number)| Line::Mod { index, number }),
            );
        }
        at += run;
    }
    out
}

/// Everything that the window draws the list from. The window works it out
/// once for each list, filter and fold, and not again for each frame,
/// because a profile can have thousands of mods.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub listing: Arc<Listing>,
    pub filter: Filter,
    folded: BTreeSet<String>,
    setup: Unfolded,
    pub marks: HashMap<String, Marks>,
    pub lines: Lines,
    /// The mods' names in load order.
    pub order: Vec<String>,
    /// The issues in the order of [`alert_order`].
    pub alerts: Vec<usize>,
    /// The keys of the library mods that the profile uses.
    pub library: HashSet<String>,
    /// Where each mod is in `listing.mods`.
    place: HashMap<String, usize>,
}

impl Layout {
    pub fn new(
        listing: Arc<Listing>,
        filter: &Filter,
        folded: &BTreeSet<String>,
        setup: Unfolded,
    ) -> Layout {
        let marks = marks(&listing);
        let shape = Shape {
            filter,
            folded,
            setup,
            marks: &marks,
        };
        Layout {
            lines: lines(&listing, shape),
            order: order(&listing),
            alerts: alert_order(&listing),
            library: (listing.mods.iter())
                .filter_map(|row| row.library.clone())
                .collect(),
            place: (listing.mods.iter().enumerate())
                .map(|(at, row)| (row.name.clone(), at))
                .collect(),
            filter: filter.clone(),
            folded: folded.clone(),
            setup,
            marks,
            listing,
        }
    }

    /// Whether the mod of `row` is one of the player's own mods.
    pub fn is_mine(&self, row: &ModRow) -> bool {
        self.filter.mine.contains(&row.name)
    }

    /// Whether this layout still shows `listing` with the same filter and
    /// the same folds. Two lists are the same only when they are one list
    /// in memory, so the test does not read the mods.
    pub fn fits(
        &self,
        listing: &Arc<Listing>,
        filter: &Filter,
        folded: &BTreeSet<String>,
        setup: Unfolded,
    ) -> bool {
        Arc::ptr_eq(&self.listing, listing)
            && self.setup == setup
            && self.filter == *filter
            && self.folded == *folded
    }

    /// The row of the mod `name`.
    pub fn row(&self, name: &str) -> Option<&ModRow> {
        self.listing.mods.get(*self.place.get(name)?)
    }

    /// The mod of `names` that loads first.
    pub fn first_of<'a>(&self, names: &'a BTreeSet<String>) -> Option<&'a str> {
        (names.iter())
            .filter_map(|name| Some((self.place.get(name)?, name.as_str())))
            .min()
            .map(|(_, name)| name)
    }

    /// The issues that name the mod `name`, in the order of the list.
    pub fn issues_of(&self, name: &str) -> impl Iterator<Item = &Issue> {
        (self.marks.get(name).into_iter())
            .flat_map(|marks| &marks.issues)
            .filter_map(|at| self.listing.issues.get(*at))
    }

    /// Whether the switch of the group header `line` turns the group's mods
    /// on: it does when one of them is off.
    pub fn turns_group_on(&self, line: &Line) -> bool {
        let Line::Group { first, count, .. } = line else {
            return false;
        };
        let mut mods = self.order.iter().skip(*first).take(*count);
        mods.any(|name| self.row(name).is_some_and(|row| !row.enabled))
    }

    /// The mod whose files kjk uses in `issue`: the one that loads last.
    pub fn winner<'a>(&self, issue: &'a Issue) -> Option<&'a str> {
        (issue.mods.iter())
            .filter_map(|name| Some((self.place.get(name)?, name.as_str())))
            .max()
            .map(|(_, name)| name)
    }

    /// Whether the player can make kjk use the files of the mod `name` in
    /// `issue`. That works only when another mod replaces whole files, and
    /// only when kjk can hide a file of that mod. It cannot hide the files
    /// of a `.kjkmod`.
    pub fn can_prefer(&self, issue: &Issue, name: &str) -> bool {
        let winner = self.winner(issue).filter(|winner| *winner != name);
        ["M202", "M208"].contains(&issue.code.as_str())
            && (winner.and_then(|winner| self.row(winner)))
                .is_some_and(|row| ["mod_folder", "tsl_patch"].contains(&row.kind.as_str()))
    }

    /// The title of the mod `name`, or `name` when the list does not have
    /// the mod.
    pub fn title<'a>(&'a self, name: &'a str) -> &'a str {
        self.row(name).map_or(name, ModRow::title)
    }
}

/// The words of a group header: its name, or "No group".
pub fn group_title(key: &str) -> &str {
    if key == NO_GROUP {
        "No group"
    } else {
        key
    }
}

/// The names of the mods under the group header `line`.
pub fn group_mods(listing: &Listing, line: &Line) -> Vec<String> {
    match line {
        Line::Group { first, count, .. } => order(listing)
            .into_iter()
            .skip(*first)
            .take(*count)
            .collect(),
        _ => Vec::new(),
    }
}

/// The mods' names in load order, without the parts of the game.
pub fn order(listing: &Listing) -> Vec<String> {
    listing.mods().map(|row| row.name.clone()).collect()
}

/// `order` with the selected mods one row up or down. Each run of selected
/// mods trades places with the mod next to it. A run at the top that moves
/// up, or at the bottom that moves down, stays.
pub fn nudge(order: &[String], selected: &BTreeSet<String>, up: bool) -> Vec<String> {
    let mut new = order.to_vec();
    if !up {
        new.reverse();
    }
    for at in 1..new.len() {
        if selected.contains(&new[at]) && !selected.contains(&new[at - 1]) {
            new.swap(at, at - 1);
        }
    }
    if !up {
        new.reverse();
    }
    new
}

/// `order` with the selected mods at the top or at the bottom, in their
/// order.
pub fn to_end(order: &[String], selected: &BTreeSet<String>, top: bool) -> Vec<String> {
    let (picked, rest): (Vec<String>, Vec<String>) = order
        .iter()
        .cloned()
        .partition(|name| selected.contains(name));
    if top {
        [picked, rest].concat()
    } else {
        [rest, picked].concat()
    }
}

/// `order` with the selected mods dropped just above the mod `before`, or
/// at the bottom when `before` is `None`. When the player drops the mods on
/// a selected mod, they go above the first mod below it that is not
/// selected.
pub fn drop_at(order: &[String], selected: &BTreeSet<String>, before: Option<&str>) -> Vec<String> {
    let target = before.and_then(|before| {
        let from = order.iter().position(|name| name == before)?;
        order[from..].iter().find(|name| !selected.contains(*name))
    });
    let (picked, mut rest): (Vec<String>, Vec<String>) = order
        .iter()
        .cloned()
        .partition(|name| selected.contains(name));
    let at = target
        .and_then(|target| rest.iter().position(|name| name == target))
        .unwrap_or(rest.len());
    rest.splice(at..at, picked);
    rest
}

/// The commands that put the mods in `moved` where `new` has them: one
/// `move` for each, from the top down. The first mod goes to the top, and
/// every other one goes just after the mod above it in `new`. Each moved
/// mod gets its command, because a mod that keeps its place among the moved
/// mods can still need one.
pub fn move_commands(new: &[String], moved: &BTreeSet<String>) -> Vec<Value> {
    placed(
        new,
        moved,
        |name, to| json!({ "cmd": "move", "name": name, "to": to }),
    )
}

/// The command that puts the Steam Workshop item `id` where `new` has it.
pub fn move_item(new: &[String], id: &str) -> Vec<Value> {
    placed(
        new,
        &BTreeSet::from([id.to_string()]),
        |item, to| json!({ "cmd": "workshop_move", "item": item, "to": to }),
    )
}

/// A `command` for each name in `moved`, from the top down, with the place
/// that `new` has for it.
fn placed(
    new: &[String],
    moved: &BTreeSet<String>,
    command: impl Fn(&str, Value) -> Value,
) -> Vec<Value> {
    (new.iter().enumerate())
        .filter(|(_, name)| moved.contains(*name))
        .map(|(at, name)| {
            let to = match at {
                0 => json!("top"),
                _ => json!({ "after": new[at - 1] }),
            };
            command(name, to)
        })
        .collect()
}

/// Puts the mods of `listing` in the order `new`, as the window shows a
/// move before the service answers. The parts of the game keep their
/// places.
pub fn reorder(listing: &mut Listing, new: &[String]) {
    let mut rows: HashMap<String, ModRow> = (listing.mods.iter())
        .filter(|row| !row.foundation())
        .map(|row| (row.name.clone(), row.clone()))
        .collect();
    let mut next = new.iter();
    for slot in listing.mods.iter_mut().filter(|row| !row.foundation()) {
        if let Some(row) = next.next().and_then(|name| rows.remove(name)) {
            *slot = row;
        }
    }
}

/// One command `cmd` for each mod in `names`, such as `pin` or `remove`.
pub fn each(cmd: &str, names: &[String]) -> Vec<Value> {
    names
        .iter()
        .map(|name| json!({ "cmd": cmd, "name": name }))
        .collect()
}

/// Whether turning the mods `names` on or off turns them on: it does when
/// one of them is off.
pub fn turns_on(listing: &Listing, names: &[String]) -> bool {
    let names = name_set(names);
    (listing.mods.iter()).any(|row| !row.enabled && names.contains(row.name.as_str()))
}

fn name_set(names: &[String]) -> HashSet<&str> {
    names.iter().map(String::as_str).collect()
}

/// The commands that turn the mods `names` on or off, in load order. A mod
/// that already is in that state gets no command.
pub fn switch_commands(listing: &Listing, names: &[String], on: bool) -> Vec<Value> {
    let names = name_set(names);
    let changing: Vec<String> = (listing.mods.iter())
        .filter(|row| row.enabled != on && names.contains(row.name.as_str()))
        .map(|row| row.name.clone())
        .collect();
    each(if on { "enable" } else { "disable" }, &changing)
}

/// Sets each of `names` on or off in `listing`, as the window shows the
/// change before the service answers.
pub fn set_enabled(listing: &mut Listing, names: &[String], on: bool) {
    let names = name_set(names);
    for row in &mut listing.mods {
        if names.contains(row.name.as_str()) {
            row.enabled = on;
        }
    }
}

/// Puts the mods `names` into the group `group`, as the window shows the
/// change before the service answers. The list makes the group when it has
/// no group of that name. A mod leaves the group it was in before, and each
/// group lists its mods in load order.
pub fn put_in_group(listing: &mut Listing, group: &str, names: &[String]) {
    take_out_of_groups(listing, names);
    let place: HashMap<&str, usize> = (listing.mods.iter().enumerate())
        .map(|(at, row)| (row.name.as_str(), at))
        .collect();
    let groups = listing.groups.get_or_insert_with(Vec::new);
    let index = match groups.iter().position(|g| g.name == group) {
        Some(index) => index,
        None => {
            groups.push(Group {
                name: group.to_string(),
                mods: Vec::new(),
            });
            groups.len() - 1
        }
    };
    let mods = &mut groups[index].mods;
    mods.extend(names.iter().cloned());
    mods.sort_by_key(|name| place.get(name.as_str()).copied());
}

/// Takes the mods `names` out of their groups.
pub fn take_out_of_groups(listing: &mut Listing, names: &[String]) {
    let names = name_set(names);
    for group in listing.groups.iter_mut().flatten() {
        group.mods.retain(|name| !names.contains(name.as_str()));
    }
}

/// Gives the group `name` the new name `to`.
pub fn rename_group(listing: &mut Listing, name: &str, to: &str) {
    for group in listing.groups.iter_mut().flatten() {
        if group.name == name {
            group.name = to.to_string();
        }
    }
}

/// The selected mods, by name, so that the selection stays when a new list
/// arrives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    names: BTreeSet<String>,
    /// Where `Shift+Click` and `Shift+Up` start their range.
    anchor: Option<String>,
    /// The row that `Up` and `Down` move from.
    focus: Option<String>,
}

impl Selection {
    pub fn names(&self) -> &BTreeSet<String> {
        &self.names
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The one selected mod, when exactly one is selected.
    pub fn single(&self) -> Option<&str> {
        match self.names.len() {
            1 => self.names.first().map(String::as_str),
            _ => None,
        }
    }

    pub fn focus(&self) -> Option<&str> {
        self.focus.as_deref()
    }

    /// The selected mods among `names`, in the order of `names`.
    pub fn among<S: AsRef<str>>(&self, names: &[S]) -> Vec<String> {
        (names.iter().map(AsRef::as_ref))
            .filter(|name| self.names.contains(*name))
            .map(str::to_string)
            .collect()
    }

    /// A click selects only `name`.
    pub fn click(&mut self, name: &str) {
        self.names = BTreeSet::from([name.to_string()]);
        self.anchor = Some(name.to_string());
        self.focus = Some(name.to_string());
    }

    /// `Ctrl+Click` (`Cmd+Click` on macOS) adds `name` or takes it out.
    pub fn toggle(&mut self, name: &str) {
        if !self.names.remove(name) {
            self.names.insert(name.to_string());
        }
        self.anchor = Some(name.to_string());
        self.focus = Some(name.to_string());
    }

    /// `Shift+Click` selects the rows from the anchor to `name`, in the
    /// order the list shows them.
    pub fn extend(&mut self, name: &str, visible: &[&str]) {
        let anchor = self.anchor.clone().unwrap_or_else(|| name.to_string());
        let (Some(a), Some(b)) = (
            visible.iter().position(|n| *n == anchor),
            visible.iter().position(|n| *n == name),
        ) else {
            self.click(name);
            return;
        };
        let (from, to) = (a.min(b), a.max(b));
        self.names = visible[from..=to].iter().map(|n| n.to_string()).collect();
        self.anchor = Some(anchor);
        self.focus = Some(name.to_string());
    }

    /// `Up` or `Down` moves the selection one row, and with `Shift` it
    /// extends the selection. With nothing selected, `Down` selects the
    /// first row and `Up` the last one.
    pub fn step(&mut self, visible: &[&str], down: bool, extend: bool) {
        let Some(last) = visible.len().checked_sub(1) else {
            return;
        };
        let at = self
            .focus
            .as_deref()
            .and_then(|focus| visible.iter().position(|n| *n == focus));
        let next = match (at, down) {
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
            (None, true) => 0,
            (None, false) => last,
        };
        if extend && at.is_some() {
            self.extend(visible[next], visible);
        } else {
            self.click(visible[next]);
        }
    }

    /// Selects nothing.
    pub fn clear(&mut self) {
        *self = Selection::default();
    }

    /// Forgets the mods that `listing` no longer has.
    pub fn retain(&mut self, listing: &Listing) {
        let listed: HashSet<&str> = listing.mods.iter().map(|row| row.name.as_str()).collect();
        self.names.retain(|name| listed.contains(name.as_str()));
        for slot in [&mut self.anchor, &mut self.focus] {
            if (slot.as_deref()).is_some_and(|name| !listed.contains(name)) {
                *slot = None;
            }
        }
    }
}

/// What a key does in the list (section 6.3, "Keyboard").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// `Up` or `Down` moves the selection, and `Shift` extends it.
    Step { down: bool, extend: bool },
    /// `Alt+Up` or `Alt+Down` moves the selected mods one row.
    Nudge { up: bool },
    /// `Space` turns the selected mods on or off.
    Switch,
    /// `Enter` opens the inspector.
    Inspect,
    /// `Ctrl+F` (`Cmd+F` on macOS) jumps to the search field.
    Search,
    /// `Ctrl+Z` (`Cmd+Z`) takes back the newest change.
    Undo,
    /// `Ctrl+Shift+Z` (`Cmd+Shift+Z`) applies a taken-back change again.
    Redo,
    /// `Escape` closes what is open, or clears the selection.
    Escape,
}

/// What `key` with exactly the modifiers `modifiers` does. `command` is
/// `Cmd` on macOS and `Ctrl` elsewhere.
pub fn key_action(key: Key, modifiers: Modifiers) -> Option<KeyAction> {
    let plain = modifiers.is_none();
    let shift_only = modifiers == Modifiers::SHIFT;
    let alt_only = modifiers.alt && !modifiers.shift && !modifiers.command && !modifiers.ctrl;
    let command = modifiers.command && !modifiers.alt;
    match key {
        Key::ArrowUp | Key::ArrowDown => {
            let down = key == Key::ArrowDown;
            if plain || shift_only {
                Some(KeyAction::Step {
                    down,
                    extend: shift_only,
                })
            } else if alt_only {
                Some(KeyAction::Nudge { up: !down })
            } else {
                None
            }
        }
        Key::Space if plain => Some(KeyAction::Switch),
        Key::Enter if plain => Some(KeyAction::Inspect),
        Key::Escape if plain => Some(KeyAction::Escape),
        Key::F if command && !modifiers.shift => Some(KeyAction::Search),
        Key::Z if command && modifiers.shift => Some(KeyAction::Redo),
        Key::Z if command => Some(KeyAction::Undo),
        _ => None,
    }
}

/// Something open on Mods that Escape and B on a controller close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topmost {
    /// The Library or the History, in place of the list.
    Pane,
    /// The side panel in place of the list, in a narrow window.
    SideOver,
    AlertCard,
    /// The side panel beside the list.
    SideBeside,
}

impl Topmost {
    /// What the hint bar of a controller says about B.
    pub fn hint(self) -> &'static str {
        match self {
            Topmost::Pane | Topmost::SideOver => "Back",
            Topmost::AlertCard => "Hide",
            Topmost::SideBeside => "Close",
        }
    }
}

/// The topmost of the open things on Mods, which is all that one press
/// closes: the pane, then the side panel over the list, then the alert card,
/// then the side panel beside the list. `side` is `None` while the side panel
/// is not on screen, and otherwise whether it is over the list.
pub fn topmost(pane: bool, side: Option<bool>, alert_card: bool) -> Option<Topmost> {
    match side {
        _ if pane => Some(Topmost::Pane),
        Some(true) => Some(Topmost::SideOver),
        _ if alert_card => Some(Topmost::AlertCard),
        Some(false) => Some(Topmost::SideBeside),
        None => None,
    }
}

/// How strong a row's flash is `elapsed` after it started: full for 1.5
/// seconds, then fading to nothing at 2 seconds.
pub fn flash_strength(elapsed: Duration) -> f32 {
    if elapsed <= FLASH_FULL {
        1.0
    } else if elapsed >= FLASH {
        0.0
    } else {
        let fade = (FLASH - FLASH_FULL).as_secs_f32();
        (FLASH - elapsed).as_secs_f32() / fade
    }
}

/// The mods that differ between two lists of one profile: mods that are
/// new, mods whose state changed, and mods that moved. A mod moved when it
/// is not part of the longest sequence of mods that kept their order.
pub fn changed(old: &Listing, new: &Listing) -> Vec<String> {
    let before: HashMap<&str, (usize, &ModRow)> = (old.mods().enumerate())
        .map(|(at, row)| (row.name.as_str(), (at, row)))
        .collect();
    let places: Vec<usize> = new
        .mods()
        .filter_map(|row| before.get(row.name.as_str()).map(|(at, _)| *at))
        .collect();
    let kept = rising(&places);
    new.mods()
        .filter(|row| match before.get(row.name.as_str()) {
            None => true,
            Some((at, before)) => before != row || !kept.contains(at),
        })
        .map(|row| row.name.clone())
        .collect()
}

/// The longest rising sequence in `places`, in which each place occurs
/// once. It takes time in proportion to the number of places times its
/// logarithm, so that a list of thousands of mods takes no noticeable time.
fn rising(places: &[usize]) -> HashSet<usize> {
    // `ends[n]` is the position in `places` where the rising sequence of
    // length `n + 1` with the smallest last place ends.
    let mut ends: Vec<usize> = Vec::new();
    let mut previous: Vec<Option<usize>> = Vec::with_capacity(places.len());
    for (at, place) in places.iter().enumerate() {
        let length = ends.partition_point(|end| places[*end] < *place);
        previous.push(length.checked_sub(1).map(|shorter| ends[shorter]));
        match ends.get_mut(length) {
            Some(end) => *end = at,
            None => ends.push(at),
        }
    }
    let mut kept = HashSet::new();
    let mut next = ends.last().copied();
    while let Some(at) = next {
        kept.insert(places[at]);
        next = previous[at];
    }
    kept
}

/// The newest change that someone other than the player made to `profile`
/// after revision `from` and up to revision `to`. The player's own changes
/// never flash.
pub fn others_change<'a>(
    changes: &'a [Change],
    profile: &str,
    from: u64,
    to: u64,
) -> Option<&'a Change> {
    changes
        .iter()
        .filter(|change| change.rev > from && change.rev <= to && change.actor != PERSON)
        .filter(|change| change.profiles.is_empty() || change.profiles.iter().any(|p| p == profile))
        .max_by_key(|change| change.rev)
}

/// The mod names to flash for non-player changes to `profile` between
/// revisions `from` (exclusive) and `to` (inclusive). Prefers `Change::mods`
/// when the service sent it, and falls back to diffing `old` and `new`.
pub fn flashed_mods(
    changes: &[Change],
    profile: &str,
    from: u64,
    to: u64,
    old: &Listing,
    new: &Listing,
) -> Vec<String> {
    let mut touched = Vec::new();
    let mut seen = HashSet::new();
    for change in changes {
        if change.rev <= from || change.rev > to || change.actor == PERSON {
            continue;
        }
        if !change.profiles.is_empty() && !change.profiles.iter().any(|p| p == profile) {
            continue;
        }
        for name in &change.mods {
            if seen.insert(name) {
                touched.push(name.clone());
            }
        }
    }
    if touched.is_empty() {
        changed(old, new)
    } else {
        touched
    }
}

/// A row that flashes: when it started, and who made the change.
#[derive(Clone, Debug, PartialEq)]
pub struct Flash {
    pub started: Instant,
    pub actor: String,
    pub ai: bool,
}

/// The rows that flash, by mod name.
#[derive(Clone, Debug, Default)]
pub struct Flashes {
    rows: HashMap<String, Flash>,
}

impl Flashes {
    /// Starts the flash of each of `names`, for `change`. Each row flashes
    /// once, for two seconds.
    pub fn start(&mut self, names: &[String], change: &Change, now: Instant) {
        for name in names {
            let flash = Flash {
                started: now,
                actor: change.actor.clone(),
                ai: change.ai,
            };
            self.rows.insert(name.clone(), flash);
        }
    }

    /// The flash of `name` and its strength at `now`, while it lasts.
    pub fn get(&self, name: &str, now: Instant) -> Option<(&Flash, f32)> {
        let flash = self.rows.get(name)?;
        let strength = flash_strength(now.saturating_duration_since(flash.started));
        (strength > 0.0).then_some((flash, strength))
    }

    /// Forgets the flashes that ended. Returns whether one still lasts, so
    /// that the window draws again.
    pub fn prune(&mut self, now: Instant) -> bool {
        self.rows
            .retain(|_, flash| now.saturating_duration_since(flash.started) < FLASH);
        !self.rows.is_empty()
    }
}

/// The issues in the order the alert bar pages through them: problems
/// first, then warnings, each in the service's order.
pub fn alert_order(listing: &Listing) -> Vec<usize> {
    let (mut problems, warnings): (Vec<usize>, Vec<usize>) =
        (0..listing.issues.len()).partition(|at| listing.issues[*at].is_problem());
    problems.extend(warnings);
    problems
}

#[cfg(test)]
mod tests;
