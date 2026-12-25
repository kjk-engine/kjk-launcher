//! The Game setup rows of the Mods tab without their drawing (section 7.2 of
//! `docs/mod-manager-plan.md` in kjk): which parts of the game there are,
//! what each row says, and how the window shows the player's change before
//! the service answers.

use crate::adding::game_name;
use crate::mod_list::Line;
use crate::service::view::{
    count, AcademyState, Issue, Listing, ModRow, OverrideSetup, Setup, WorkshopItem, WorkshopSetup,
};
use crate::service::PartSwitch;
use std::collections::HashMap;

/// How many Steam Workshop items KOTOR II loads.
pub const MAX_ITEMS: usize = 30;

/// The combat mode of the original games, as the player knows it.
const CLASSIC_COMBAT: &str = "Classic combat";

/// The ID of the mod inside kjk that adds Classic combat.
const CLASSIC: &str = "kjk.kotor.classic_rtwp";

/// The code of the problem that pauses a mod whose requirement is missing.
pub const NEEDS: &str = "M103";

/// The text command that turns Jedi Academy on, as kjk's fixes have it.
pub const ACADEMY_ON: &str = "foundation ja on";

/// How far Game setup is unfolded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Unfolded {
    /// Whether each part of the game shows.
    pub parts: bool,
    /// Whether each Steam Workshop item shows, below its part.
    pub items: bool,
}

/// A part of the game that a profile uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Game,
    JediAcademy,
    Override,
    Workshop,
    MovieDuels,
}

impl Part {
    /// The part that a row of the kind `kind` is.
    fn of_kind(kind: &str) -> Option<Part> {
        match kind {
            "install" => Some(Part::Game),
            "override" => Some(Part::Override),
            "workshop" => Some(Part::Workshop),
            "movie_duels" => Some(Part::MovieDuels),
            _ => None,
        }
    }

    /// The part's name. `game` is the name of the profile's game.
    pub fn title(self, game: &str) -> &str {
        match self {
            Part::Game => game,
            Part::JediAcademy => "Jedi Academy",
            Part::Override => "Override folder",
            Part::Workshop => "Steam Workshop",
            Part::MovieDuels => "Movie Duels",
        }
    }

    /// The `part` that the command `foundation` takes, for a part that the
    /// player can turn on or off.
    pub fn key(self) -> Option<&'static str> {
        match self {
            Part::JediAcademy => Some("ja"),
            Part::Override => Some("override"),
            Part::Workshop => Some("workshop"),
            Part::Game | Part::MovieDuels => None,
        }
    }

    /// Whether a session of the profile uses the part.
    pub fn on(self, listing: &Listing) -> bool {
        match (self, &listing.setup) {
            (Part::JediAcademy, setup) => {
                (setup.as_ref()).is_some_and(|setup| setup.jedi_academy.state == AcademyState::On)
            }
            (Part::Override, Some(setup)) => setup.override_folder.on,
            (Part::Workshop, Some(setup)) => setup.workshop.on,
            _ => (listing.mods.iter())
                .any(|row| row.enabled && Part::of_kind(&row.kind) == Some(self)),
        }
    }

    /// The muted words after the part's name. An older kjk sends nothing to
    /// say here.
    pub fn line(self, listing: &Listing) -> Option<String> {
        let setup = listing.setup.as_ref()?;
        match self {
            Part::JediAcademy => Some(
                match setup.jedi_academy.state {
                    AcademyState::On => "Real-time combat and Jedi Academy assets.",
                    AcademyState::Off => "Classic combat is active.",
                    AcademyState::Missing => "Not installed",
                }
                .into(),
            ),
            Part::Override => Some(override_line(&setup.override_folder)),
            Part::Workshop => Some(workshop_line(&setup.workshop)),
            Part::Game | Part::MovieDuels => None,
        }
    }

    /// The word at the right end of the part's row.
    pub fn tag(self, listing: &Listing) -> String {
        match (self, &listing.setup) {
            (Part::JediAcademy, Some(setup)) => academy_tag(listing, setup),
            _ if self.key().is_none() => "Required".into(),
            _ if self.on(listing) => "On".into(),
            _ => "Off".into(),
        }
    }
}

/// Whether kjk does not find Jedi Academy on this computer.
pub fn academy_missing(listing: &Listing) -> bool {
    (listing.setup.as_ref()).is_some_and(|setup| setup.jedi_academy.state == AcademyState::Missing)
}

/// Whether the mod `name`, which the problem `code` pauses, waits for Jedi
/// Academy. A mod with the same code can also wait for another mod.
fn waits_for_academy(listing: &Listing, code: &str, name: &str) -> bool {
    code == NEEDS
        && !academy_on(listing)
        && (listing.setup.as_ref())
            .is_some_and(|setup| setup.jedi_academy.mods.iter().any(|needs| needs == name))
}

/// Whether a fix's `commands` do nothing but turn Jedi Academy on.
pub fn turns_academy_on(commands: &[String]) -> bool {
    commands == [ACADEMY_ON]
}

/// Whether kjk pauses the mod of `row` until Jedi Academy is there.
pub fn waits(listing: &Listing, row: &ModRow) -> bool {
    (row.paused.as_deref()).is_some_and(|code| waits_for_academy(listing, code, &row.name))
}

/// Whether `issue` is about a mod that waits for Jedi Academy.
pub fn waits_in(listing: &Listing, issue: &Issue) -> bool {
    (issue.paused.as_deref()).is_some_and(|name| waits_for_academy(listing, &issue.code, name))
}

/// Whether Jedi Academy is on in the profile of `listing`.
pub fn academy_on(listing: &Listing) -> bool {
    (listing.setup.as_ref()).is_some_and(|setup| setup.jedi_academy.state == AcademyState::On)
}

/// The notice after the player turned Jedi Academy on or off, such as
/// `Turned off Jedi Academy. 2 mods are paused.` Without a mod that it
/// pauses or brings back, there is none.
pub fn switch_words(switch: &PartSwitch) -> Option<String> {
    if Some(switch.part.as_str()) != Part::JediAcademy.key() {
        return None;
    }
    let (did, mods, now) = if switch.on {
        ("Turned on", switch.resumes, "back")
    } else {
        ("Turned off", switch.pauses, "paused")
    };
    let are = if mods == 1 { "is" } else { "are" };
    (mods > 0).then(|| format!("{did} Jedi Academy. {} {are} {now}.", count(mods, "mod")))
}

/// The parts of the game in `listing`, from the top. An older kjk names only
/// the parts that are layers of the profile.
pub fn parts(listing: &Listing) -> Vec<Part> {
    let layers = || (listing.mods.iter()).filter_map(|row| Part::of_kind(&row.kind));
    let Some(setup) = &listing.setup else {
        return layers().collect();
    };
    [
        (Part::Game, true),
        (Part::JediAcademy, true),
        (Part::Override, true),
        (Part::Workshop, setup.workshop.supported),
        (
            Part::MovieDuels,
            layers().any(|part| part == Part::MovieDuels),
        ),
    ]
    .into_iter()
    .filter_map(|(part, there)| there.then_some(part))
    .collect()
}

/// The lines below the Game setup row.
pub fn lines(listing: &Listing, open: Unfolded) -> Vec<Line> {
    let mut lines = Vec::new();
    for part in parts(listing).into_iter().filter(|_| open.parts) {
        lines.push(Line::Part(part));
        if part == Part::Workshop && open.items {
            lines.extend((0..items(listing).len()).map(Line::Item));
        }
    }
    lines
}

/// The Steam Workshop items of `listing` in load order.
pub fn items(listing: &Listing) -> &[WorkshopItem] {
    (listing.setup.as_ref()).map_or(&[], |setup| &setup.workshop.items)
}

/// The IDs of the Steam Workshop items in load order.
pub fn item_order(listing: &Listing) -> Vec<String> {
    items(listing).iter().map(|item| item.id.clone()).collect()
}

/// The folded Game setup row's summary: the parts of the game that are on,
/// such as "KOTOR, Jedi Academy, Override folder".
pub fn summary(listing: &Listing, game: &str) -> String {
    (parts(listing).into_iter())
        .filter(|part| part.on(listing))
        .map(|part| part.title(game))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The state at the right end of the Game setup row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    CantStart,
    /// Jedi Academy is off or missing, so the game uses Classic combat.
    Classic,
    Ready,
}

impl State {
    pub fn of(listing: &Listing) -> State {
        if listing.health.cant_start() {
            State::CantStart
        } else if listing.setup.is_some() && !Part::JediAcademy.on(listing) {
            State::Classic
        } else {
            State::Ready
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            State::CantStart => "Can't start",
            State::Classic => CLASSIC_COMBAT,
            State::Ready => "Ready",
        }
    }
}

/// The name of the combat mode `mode` in the game's options, or `None` for a
/// mode that a mod adds.
pub fn mode_name(mode: &str) -> Option<&'static str> {
    match mode {
        "ja" => Some("Jedi Academy"),
        "advanced" => Some("Advanced"),
        "classic" | CLASSIC => Some(CLASSIC_COMBAT),
        _ => None,
    }
}

/// The tag of the Jedi Academy row: the combat mode that the profile uses.
/// Without a mode of the profile, the game's settings choose one, and the
/// tag only says that Jedi Academy is on. The row has the name Jedi Academy
/// already, so the tag of that mode has another word.
fn academy_tag(listing: &Listing, setup: &Setup) -> String {
    if setup.jedi_academy.state != AcademyState::On {
        return CLASSIC_COMBAT.into();
    }
    let Some(mode) = setup.game.combat_mode.as_deref() else {
        return "On".into();
    };
    if mode == "ja" {
        return "Real-time".into();
    }
    mode_name(mode)
        .or_else(|| listing.find(mode).map(ModRow::title))
        .unwrap_or("Other combat mode")
        .into()
}

/// How many files the Override folder has, such as "60 files".
fn override_line(folder: &OverrideSetup) -> String {
    match folder.files {
        0 => "No files".into(),
        files => count(files, "file"),
    }
}

/// The two sentences of the card that asks the player once what to do with
/// the Override files of their game folder. `None` when there is nothing to
/// ask, because the folder is empty or off, or because kjk is older.
pub fn override_question(listing: &Listing) -> Option<[String; 2]> {
    let folder = &listing.setup.as_ref()?.override_folder;
    if !folder.on || folder.files == 0 {
        return None;
    }
    let game = game_name(&listing.game);
    let files = count(folder.files, "Override file");
    Some([
        format!("Your {game} folder has {files}."),
        format!("kjk can load these files or leave them out. It never changes or deletes files in your {game} folder."),
    ])
}

/// How many Steam Workshop items there are and how many of them are off,
/// such as "3 items · 1 off".
fn workshop_line(workshop: &WorkshopSetup) -> String {
    let off = workshop.items.iter().filter(|item| !item.on).count();
    match (workshop.items.len(), off) {
        (0, _) => "No items".into(),
        (items, 0) => count(items, "item"),
        (items, off) => format!("{} · {off} off", count(items, "item")),
    }
}

/// Whether the row of `item` says that the game does not load it. While the
/// Steam Workshop is off, no item loads, and the dimmed rows show that.
pub fn left_out(workshop: &WorkshopSetup, item: &WorkshopItem) -> bool {
    workshop.on && item.on && !item.loads
}

/// Turns `part` on or off in `listing`, as the window shows the change
/// before the service answers.
pub fn set_part(listing: &mut Listing, part: Part, on: bool) {
    for row in &mut listing.mods {
        if Part::of_kind(&row.kind) == Some(part) {
            row.enabled = on;
        }
    }
    let Some(setup) = &mut listing.setup else {
        return;
    };
    match part {
        Part::JediAcademy => {
            let academy = &mut setup.jedi_academy;
            academy.on = on;
            if academy.state == AcademyState::Missing {
                return;
            }
            academy.state = match on {
                true => AcademyState::On,
                false => AcademyState::Off,
            };
            let waiting = (listing.mods.iter_mut())
                .filter(|row| row.enabled && academy.mods.contains(&row.name));
            for row in waiting {
                match (on, row.paused.as_deref()) {
                    (true, Some(NEEDS)) => row.paused = None,
                    (false, None) => row.paused = Some(NEEDS.into()),
                    _ => {}
                }
            }
        }
        Part::Override => setup.override_folder.on = on,
        Part::Workshop => {
            setup.workshop.on = on;
            settle(&mut setup.workshop);
        }
        Part::Game | Part::MovieDuels => {}
    }
}

/// Turns the Steam Workshop item `id` on or off in `listing`.
pub fn set_item(listing: &mut Listing, id: &str, on: bool) {
    let Some(setup) = &mut listing.setup else {
        return;
    };
    for item in &mut setup.workshop.items {
        if item.id == id {
            item.on = on;
        }
    }
    settle(&mut setup.workshop);
}

/// Puts the Steam Workshop items of `listing` in the order `new`.
pub fn reorder_items(listing: &mut Listing, new: &[String]) {
    let Some(setup) = &mut listing.setup else {
        return;
    };
    let place: HashMap<&str, usize> = (new.iter().enumerate())
        .map(|(at, id)| (id.as_str(), at))
        .collect();
    let items = &mut setup.workshop.items;
    items.sort_by_key(|item| place.get(item.id.as_str()).copied());
    settle(&mut setup.workshop);
}

/// Works out which items load: the first [`MAX_ITEMS`] that are on.
fn settle(workshop: &mut WorkshopSetup) {
    let mut room = if workshop.on { MAX_ITEMS } else { 0 };
    for item in &mut workshop.items {
        item.loads = item.on && room > 0;
        room -= usize::from(item.loads);
    }
}

#[cfg(test)]
mod tests;
