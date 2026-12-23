//! Adding mods (section 6.4 of the plan): the `Add ▾` menu, the overlay
//! while files drag over the window, and the add sheet. The sheet shows
//! what kjk found in each file before anything changes. It steps through
//! several files one at a time. At the end it adds the accepted files as
//! one revision for each game.

use super::ask::{Held, SWITCHED};
use super::inspector::{body, radio, section_label};
use super::*;
use crate::adding::{self, Failure, Outcome, Remedy};
use crate::service::names::{plain, quoted};
use crate::service::view::{and_list, count, Inspection};
use crate::service::{Answer, Progress, Query};
use serde_json::{json, Value};
use std::path::Path;

/// How wide the add sheet is.
const SHEET_WIDTH: f32 = 560.0;

/// The file kinds that the file picker offers.
pub(super) const KINDS: [&str; 4] = ["zip", "7z", "rar", "kjkmod"];

/// One file of the sheet and what kjk found in it.
pub(super) struct Item {
    file: PathBuf,
    /// The key of the game whose active profile gets the mod.
    game: String,
    state: Found,
    /// The install option the player picked.
    option: Option<String>,
    /// What the dry run said about the add, once it answered.
    outcome: Option<Outcome>,
    /// Whether the player accepted it for the add at the end.
    accepted: bool,
}

enum Found {
    Reading,
    Ready(Box<Inspection>),
    Failed(Failure),
}

impl Item {
    fn new(file: PathBuf, game: &str) -> Item {
        Item {
            file,
            game: game.to_string(),
            state: Found::Reading,
            option: None,
            outcome: None,
            accepted: false,
        }
    }

    fn ready(&self) -> bool {
        matches!(self.state, Found::Ready(_))
    }

    /// Takes kjk's answer about the file. A mod for the other game is not
    /// added until the player says so.
    fn read(&mut self, answer: Answer) {
        self.state = match answer {
            Err(refusal) => Found::Failed(adding::classify(&refusal, &self.file)),
            Ok(value) => {
                let found: Inspection = serde_json::from_value(value).unwrap_or_default();
                match adding::wrong_game(&found, &self.game) {
                    Some(other) => Found::Failed(Failure::WrongGame(other)),
                    None => {
                        self.option = found.options().first().map(|o| o.name.clone());
                        Found::Ready(Box::new(found))
                    }
                }
            }
        };
    }

    /// The item and what kjk found in it, once kjk read it.
    fn with_found(&mut self) -> Option<(&mut Item, Inspection)> {
        let Found::Ready(found) = &self.state else {
            return None;
        };
        let found = (**found).clone();
        Some((self, found))
    }

    fn command(&self) -> Value {
        adding::add_command(&self.file, self.option.as_deref())
    }
}

/// The open add sheet.
pub(super) struct Sheet {
    items: Vec<Item>,
    /// The file the sheet shows.
    at: usize,
    /// The profile that Mods showed when the sheet opened. The sheet closes
    /// when Mods shows another one.
    profile: Option<String>,
    /// The key of the game whose mods kjk is adding now.
    adding: Option<String>,
    /// How many mods the sheet added so far, for each game's key.
    added: Vec<(String, usize)>,
    /// The mods whose missing files kjk put back in place of an add.
    restored: Vec<String>,
    /// Why kjk refused the add.
    problem: Option<String>,
    /// Whether the service went away before it answered. The sheet asks
    /// again about the current file once the service runs.
    ask_again: bool,
    /// Whether the main button did not work the last time. It gets the focus
    /// when it works, so the answer of kjk can come before or after the sheet
    /// opens.
    main_waits: bool,
}

/// What the player did in the sheet.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Cancel,
    Accept,
    Skip,
    Option(String),
    Remedy(Remedy),
}

/// The question about the current file that the sheet asks once more.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Question {
    Inspect,
    DryRun,
}

/// The sheet's main button and its Skip button.
#[derive(Debug, PartialEq)]
struct Buttons {
    main: String,
    /// What the main button does, or `None` while it cannot be pressed.
    act: Option<Act>,
    skip: Option<String>,
}

impl Sheet {
    fn new(files: Vec<PathBuf>, game: &str, profile: Option<String>) -> Sheet {
        Sheet {
            items: files
                .into_iter()
                .map(|file| Item::new(file, game))
                .collect(),
            at: 0,
            profile,
            adding: None,
            added: Vec::new(),
            restored: Vec::new(),
            problem: None,
            ask_again: false,
            main_waits: true,
        }
    }

    /// Whether kjk is adding the sheet's mods now.
    pub(super) fn adding(&self) -> bool {
        self.adding.is_some()
    }

    /// Whether the sheet stays open while Mods shows `profile`. While kjk is
    /// adding, it stays, so that the player reads how the add went.
    pub(super) fn stays_for(&self, profile: Option<&str>) -> bool {
        self.adding() || (profile.is_some() && self.profile.as_deref() == profile)
    }

    fn current(&self) -> Option<&Item> {
        self.items.get(self.at)
    }

    fn current_mut(&mut self) -> Option<&mut Item> {
        self.items.get_mut(self.at)
    }

    /// Takes an answer about the current file. When the service went away
    /// before it answered, there is no answer, and the sheet remembers to
    /// ask again.
    fn answer(&mut self, answer: Answer) -> Option<Answer> {
        let stopped = matches!(&answer, Err(refusal) if refusal.stopped());
        self.ask_again |= stopped;
        (!stopped).then_some(answer)
    }

    /// What the sheet asks once more, now that the service is `ready`.
    fn again(&mut self, ready: bool) -> Option<Question> {
        if !ready || !std::mem::take(&mut self.ask_again) {
            return None;
        }
        self.question()
    }

    /// What the sheet does not know yet about the current file. A file that
    /// kjk read already is not read again, so it keeps the player's option.
    fn question(&self) -> Option<Question> {
        let item = self.current()?;
        match (&item.state, &item.outcome) {
            (Found::Reading, _) => Some(Question::Inspect),
            (Found::Ready(_), None) => Some(Question::DryRun),
            _ => None,
        }
    }

    /// Reads the current file again from the start, after the player picked
    /// another folder or another game for it.
    fn read_again(&mut self, change: impl FnOnce(&mut Item)) {
        self.problem = None;
        if let Some(item) = self.current_mut() {
            change(item);
            *item = Item::new(std::mem::take(&mut item.file), &item.game);
        }
    }

    /// The sheet's buttons. `update` says whether the current mod updates one
    /// in the profile.
    fn buttons(&self, update: bool) -> Buttons {
        let current = self.current();
        let ready = current.is_some_and(Item::ready) && !self.adding();
        let failed = current.is_some_and(|item| matches!(item.state, Found::Failed(_)));
        let last = self.at + 1 >= self.items.len();
        let others = (self.items.iter().enumerate())
            .filter(|(at, item)| *at != self.at && item.accepted)
            .count();
        let add = |n: usize| format!("Add {}", count(n, "mod"));
        // After a last file that kjk cannot add, the main button adds the
        // files that the player accepted before.
        let rest = last && failed && others > 0;
        let (main, act) = match (last, others) {
            (false, _) => ("Add and go on".to_string(), Act::Accept),
            (true, n) if rest => (add(n), Act::Skip),
            (true, 0) if update => ("Update mod".to_string(), Act::Accept),
            (true, 0) => ("Add mod".to_string(), Act::Accept),
            (true, n) => (add(n + 1), Act::Accept),
        };
        let skip = match (last, others) {
            _ if self.items.len() < 2 || self.adding() || rest => None,
            (true, n) if n > 0 => Some(format!("Skip and add {}", count(n, "mod"))),
            _ => Some("Skip".to_string()),
        };
        Buttons {
            main,
            act: (ready || (rest && !self.adding())).then_some(act),
            skip,
        }
    }

    /// Leaves out the files that the player skipped, once the last file is
    /// decided. Returns the game whose mods are added next, or `None` when
    /// no accepted mod is left.
    fn next_game(&mut self) -> Option<String> {
        self.items.retain(|item| item.accepted);
        self.at = self.items.len().saturating_sub(1);
        self.items.first().map(|item| item.game.clone())
    }

    /// The commands that add the mods of the game `game`.
    fn commands(&self, game: &str) -> Vec<Value> {
        (self.items.iter())
            .filter(|item| item.game == game)
            .map(Item::command)
            .collect()
    }

    /// Takes the answer of the add of one game's mods. The mods that are
    /// added leave the sheet. The mods that kjk refused stay, and the player
    /// must accept them again. A good answer names the mods whose missing
    /// files kjk put back. kjk names them only when it added no mod.
    fn answered(&mut self, answer: Result<Vec<String>, String>) {
        let Some(game) = self.adding.take() else {
            return;
        };
        let refused = match answer {
            Err(refused) => refused,
            Ok(restored) => {
                let before = self.items.len();
                self.items.retain(|item| item.game != game);
                if restored.is_empty() {
                    self.added.push((game, before - self.items.len()));
                }
                self.restored.extend(restored);
                self.at = 0;
                return;
            }
        };
        for item in self.items.iter_mut().filter(|item| item.game == game) {
            item.accepted = false;
        }
        self.at = (self.items.iter())
            .position(|item| item.game == game)
            .unwrap_or(0);
        self.problem = Some(refused);
    }
}

/// The target of a request about the profile `slug` of `game`, or about the
/// active one when the launcher knows none.
pub(super) fn profile_target(slug: Option<&str>, game: &str) -> Value {
    match slug {
        Some(slug) => json!({ "profile": slug }),
        None => json!({ "game": game }),
    }
}

/// What the launcher does once the sheet closes: the game that Mods opens,
/// and the notice about mods that went to a profile which Mods did not show.
/// `added` is the number of mods for each game's key, `shown` is the game of
/// the Mods tab, and `profile_of` names the profile that got a game's mods.
fn after_add(
    added: &[(String, usize)],
    shown: &str,
    profile_of: impl Fn(&str) -> String,
) -> (Option<Game>, Option<String>) {
    let elsewhere = added.iter().find(|(game, _)| game != shown);
    let Some((other, _)) = elsewhere else {
        return (None, None);
    };
    let all_there = added.iter().all(|(game, _)| game == other);
    let places: Vec<String> = (added.iter())
        .map(|(game, n)| {
            format!(
                "{} to the {} profile {}",
                count(*n, "mod"),
                adding::game_name(game),
                quoted(&profile_of(game))
            )
        })
        .collect();
    (
        Game::from_key(other).filter(|_| all_there),
        Some(format!("Added {}.", and_list(&places))),
    )
}

impl Ready {
    /// The `Add ▾` button of the Mods header and its menu.
    pub(super) fn add_menu(&mut self, ui: &mut egui::Ui) {
        let button = widgets::compact_primary_menu(ui, "Add");
        let mut picked = None;
        widgets::menu(
            &button,
            |menu| menu.width(240.0).align(egui::RectAlign::BOTTOM_END),
            |ui| {
                let items = [
                    ("Choose file", "Or drop here"),
                    ("Choose folder", ""),
                    ("Open library", ""),
                ];
                for (at, (words, note)) in items.into_iter().enumerate() {
                    if mods_list::menu_item(ui, words, note, false, true).clicked() {
                        picked = Some(at);
                    }
                }
            },
        );
        match picked {
            Some(0) => self.choose_path(ui.ctx(), PathFor::ModFiles),
            Some(1) => self.choose_path(ui.ctx(), PathFor::ModFolder),
            Some(2) => self.open_pane(panes::Pane::Library),
            _ => {}
        }
    }

    /// Reads the unpacked `folder` in place of the file that the sheet shows.
    pub(super) fn unpacked_chosen(&mut self, folder: PathBuf) {
        if let Some(sheet) = &mut self.mods.sheet {
            sheet.read_again(|item| item.file = folder);
            self.inspect_current();
        }
    }

    /// Opens Mods and the add sheet for `files`, or adds them to the end of
    /// the open sheet.
    pub(super) fn add_files(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        let game = self.mods_game().key();
        // On Mods the control that opened the sheet gets the focus back.
        if self.tab != Tab::Mods {
            self.open_tab(Tab::Mods);
        }
        if let Some(sheet) = &mut self.mods.sheet {
            let more = files.into_iter().map(|file| Item::new(file, game));
            sheet.items.extend(more);
            return;
        }
        let profile = self.service.view().shown_in(game);
        self.mods.sheet = Some(Sheet::new(files, game, profile));
        self.inspect_current();
    }

    /// The target of an add to the profile of `game` that Mods shows.
    fn shown_target(&self, game: &str) -> Value {
        profile_target(self.service.view().shown_in(game).as_deref(), game)
    }

    /// The name of the profile of `game` that Mods shows.
    fn shown_name(&self, game: &str) -> String {
        (self.service.view().shown_line(game))
            .and_then(|line| line.name)
            .unwrap_or_else(|| adding::game_name(game).to_string())
    }

    /// Asks kjk what the sheet's current file has in it.
    fn inspect_current(&mut self) {
        let Some(item) = self.mods.sheet.as_ref().and_then(Sheet::current) else {
            return;
        };
        let request = json!({ "op": "inspect", "path": item.file });
        self.service.cancel(Query::DryRun);
        self.service.query(Query::Inspect, request);
    }

    /// Asks kjk what adding the current file would change.
    fn dry_run_current(&mut self) {
        let Some(item) = self.mods.sheet.as_ref().and_then(Sheet::current) else {
            return;
        };
        let (target, command) = (self.shown_target(&item.game), item.command());
        (self.service).apply_query(Query::DryRun, target, vec![command]);
    }

    /// Takes the service's answers for the open sheet. When the service went
    /// away before it answered, the sheet asks again once the service runs.
    fn sheet_answers(&mut self) {
        let inspected = self.service.take_answer(Query::Inspect);
        let dry_run = self.service.take_answer(Query::DryRun);
        let ready = self.service.is_ready();
        let Some(sheet) = &mut self.mods.sheet else {
            return;
        };
        if let Some(answer) = inspected.and_then(|answer| sheet.answer(answer)) {
            if let Some(item) = sheet.current_mut() {
                item.read(answer);
                if item.ready() {
                    self.dry_run_current();
                }
            }
        } else if let Some(answer) = dry_run.and_then(|answer| sheet.answer(answer)) {
            if let Some((item, found)) = sheet.current_mut().and_then(Item::with_found) {
                item.outcome = Some(match &answer {
                    Ok(reply) => {
                        let about = (found.id.as_str(), found.name());
                        let added = self.service.issues_in(reply, "issues_added", about);
                        Outcome::new(&found, added, &adding::restored(reply))
                    }
                    Err(refusal) => Outcome::refused(refusal),
                });
            }
        } else {
            let question = sheet.again(ready);
            self.ask(question);
        }
        self.add_answered();
    }

    /// Takes the answer of an add, and adds the mods of the next game.
    fn add_answered(&mut self) {
        let Some(sheet) = self.mods.sheet.as_mut().filter(|sheet| sheet.adding()) else {
            return;
        };
        let Some(answer) = self.service.take_answer(Query::Add) else {
            return;
        };
        let answer = answer
            .map(|reply| adding::restored(&reply))
            .map_err(|refusal| refusal.sentence());
        let go_on = answer.is_ok();
        sheet.answered(answer);
        if go_on {
            self.add_accepted();
        } else {
            self.ask_current();
        }
    }

    /// Adds the accepted files, one request for each game, or closes the
    /// sheet when no accepted file is left.
    fn add_accepted(&mut self) {
        let Some(sheet) = &mut self.mods.sheet else {
            return;
        };
        sheet.problem = None;
        match sheet.next_game() {
            Some(game) => {
                let profile = self.service.view().shown_in(&game);
                let profiles: Vec<String> = profile.iter().cloned().collect();
                self.change(&profiles, Held::Add(profile));
            }
            None => self.close_sheet(),
        }
    }

    /// Sends the add of the next game's mods, once the player agreed to
    /// every question about it. `profile` is the profile that these questions
    /// were about.
    pub(super) fn add_next(&mut self, profile: Option<&str>) {
        let Some(game) = self.mods.sheet.as_mut().and_then(Sheet::next_game) else {
            return;
        };
        let target = self.shown_target(&game);
        let switched = self.service.view().shown_in(&game).as_deref() != profile;
        self.stop_reading();
        let Some(sheet) = &mut self.mods.sheet else {
            return;
        };
        let commands = sheet.commands(&game);
        sheet.adding = Some(game);
        if switched {
            sheet.answered(Err(SWITCHED.into()));
            self.ask_current();
        } else {
            self.service.apply_query(Query::Add, target, commands);
        }
    }

    /// Drops the answers that the sheet still waits for about its file.
    fn stop_reading(&mut self) {
        for query in [Query::Inspect, Query::DryRun] {
            self.service.cancel(query);
        }
    }

    /// Asks the service what the sheet does not know yet about its file.
    fn ask_current(&mut self) {
        let question = self.mods.sheet.as_ref().and_then(Sheet::question);
        self.ask(question);
    }

    fn ask(&mut self, question: Option<Question>) {
        match question {
            Some(Question::Inspect) => self.inspect_current(),
            Some(Question::DryRun) => self.dry_run_current(),
            None => {}
        }
    }

    /// Closes the sheet. Mods opens the other game when every mod that the
    /// sheet added went there.
    fn close_sheet(&mut self) {
        self.stop_reading();
        let Some(sheet) = self.mods.sheet.take() else {
            return;
        };
        let shown = self.mods_game().key();
        let (game, words) = after_add(&sheet.added, shown, |game| self.shown_name(game));
        if let Some(game) = game {
            self.show_mods_of(game);
        }
        let restored = adding::restored_words(&sheet.restored, &self.service.view().names);
        let words: Vec<String> = restored.into_iter().chain(words).collect();
        if !words.is_empty() {
            self.notice = Some(Notice::Info(words.join(" ")));
        }
    }

    /// The add sheet, over a scrim, while it is open.
    pub(super) fn sheet_window(&mut self, ctx: &egui::Context) {
        self.sheet_answers();
        let Some(sheet) = &self.mods.sheet else {
            return;
        };
        let Some(item) = sheet.current() else {
            return;
        };
        let service = &self.service;
        let listing = (service.view().listing.as_deref()).filter(|l| l.game == item.game);
        let update = match (&item.state, listing) {
            (Found::Ready(found), Some(listing)) => adding::updates(found, listing),
            _ => None,
        };
        let title = match &item.state {
            Found::Ready(found) => adding::title(found, update),
            _ => format!("Add {}", quoted(&file_name(&item.file))),
        };
        // An add from the Library must be answered before the sheet adds.
        let busy = !sheet.adding() && service.asking(Query::Add);
        let buttons = sheet.buttons(update.is_some());
        let act = buttons.act.clone().filter(|_| !busy);
        let waits = act.is_none();
        let (came_to_work, moved) = (sheet.main_waits && !waits, self.nav.player_chose(ctx));
        let mut acts = Vec::new();
        let escape = dialogs::dialog_sized(ctx, "add sheet", &title, SHEET_WIDTH, |ui, first| {
            if sheet.items.len() > 1 {
                ui.label(widgets::text(
                    format!("File {} of {}", sheet.at + 1, sheet.items.len()),
                    Text::Label,
                    theme::INK_MUTED,
                ));
            }
            match &item.state {
                Found::Reading => reading(ui, service, &item.file),
                Found::Failed(failure) => failure_card(ui, failure, &mut acts),
                Found::Ready(found) => {
                    let subtitle = adding::subtitle(found, &item.file);
                    widgets::wrapped(ui, subtitle, Text::Label, theme::INK_FAINT);
                    let options = found.options();
                    if options.len() >= 2 {
                        sheet_section(ui, "Install option");
                        for (i, option) in options.iter().enumerate() {
                            let on = item.option.as_deref() == Some(option.name.as_str());
                            let about = option.description.as_deref();
                            if radio(ui, i, &option.name, about, on, i == 0).clicked() && !on {
                                acts.push(Act::Option(option.name.clone()));
                            }
                        }
                    }
                    let outcome = item.outcome.as_ref();
                    let warnings = match outcome {
                        Some(outcome) => outcome.warnings.as_str(),
                        None if service.asking(Query::DryRun) => {
                            "kjk is checking what the mod changes…"
                        }
                        None => "",
                    };
                    if let Some(row) = update {
                        sheet_section(ui, "Update");
                        let restores = outcome.is_some_and(|outcome| outcome.restores);
                        body(ui, update_words(row.title(), restores));
                        widgets::wrapped(ui, warnings, Text::Label, theme::INK_FAINT);
                    } else {
                        let name = quoted(&self.shown_name(&item.game));
                        sheet_section(ui, &format!("Load position in {name}"));
                        let warnings = Some(warnings).filter(|words| !words.is_empty());
                        radio(ui, "place", "End of list", warnings, true, false);
                    }
                    if let Some(waits) = outcome.and_then(|outcome| outcome.waits.as_deref()) {
                        ui.add_space(theme::SPACE_3);
                        dotted(ui, theme::WARN, waits);
                    }
                }
            }
            if let Some(problem) = &sheet.problem {
                ui.add_space(theme::SPACE_2);
                widgets::wrapped(ui, problem, Text::Body, theme::ERROR);
            }
            if sheet.adding() {
                ui.add_space(theme::SPACE_3);
                widgets::muted(ui, "kjk is adding the mods…");
                let progress = service.progress_of(Query::Add);
                widgets::progress(ui, progress.map_or(0.0, fraction));
            }
            ui.add_space(theme::SPACE_6);
            // The row of a dialog is as high as its buttons. The buttons keep
            // their ids, and so the focus, when the words above them change.
            let id = egui::Id::unique("add sheet buttons");
            ui.horizontal(|ui| {
                widgets::at_end_as(ui, id, egui::Align::Center, |ui| {
                    ui.spacing_mut().item_spacing.x = theme::SPACE_2;
                    let cancel = ui.add_enabled_ui(!sheet.adding(), |ui| {
                        widgets::ghost_button(ui, "Cancel", None)
                    });
                    if cancel.inner.clicked() {
                        acts.push(Act::Cancel);
                    }
                    if let Some(words) = &buttons.skip {
                        let skip =
                            ui.add_enabled_ui(!busy, |ui| widgets::secondary_button(ui, words));
                        if skip.inner.clicked() {
                            acts.push(Act::Skip);
                        }
                    }
                    let focus = came_to_work && (first || !moved);
                    let main = ui.add_enabled_ui(!waits, |ui| {
                        dialogs::main_button(ui, &buttons.main, focus)
                    });
                    if main.inner.clicked() {
                        acts.extend(act);
                    }
                });
            });
        });
        if escape && !sheet.adding() {
            acts.push(Act::Cancel);
        }
        if let Some(sheet) = &mut self.mods.sheet {
            sheet.main_waits = waits;
        }
        for act in acts {
            self.sheet_act(ctx, act);
        }
    }

    fn sheet_act(&mut self, ctx: &egui::Context, act: Act) {
        let Some(sheet) = &mut self.mods.sheet else {
            return;
        };
        match act {
            Act::Cancel => self.close_sheet(),
            Act::Option(name) => {
                if let Some(item) = sheet.current_mut() {
                    item.option = Some(name);
                    item.outcome = None;
                }
                self.dry_run_current();
            }
            Act::Accept | Act::Skip => {
                sheet.problem = None;
                if let Some(item) = sheet.current_mut() {
                    item.accepted = act == Act::Accept;
                }
                if sheet.at + 1 < sheet.items.len() {
                    sheet.at += 1;
                    self.stop_reading();
                    self.ask_current();
                } else {
                    self.add_accepted();
                }
            }
            Act::Remedy(Remedy::ChooseFolder) => {
                self.choose_path(ctx, PathFor::Unpacked);
            }
            Act::Remedy(Remedy::OtherGame) => {
                sheet.read_again(|item| item.game = adding::other_game(&item.game).to_string());
                self.inspect_current();
            }
        }
    }

    /// Whether files that the player drops on the window are added. The add
    /// sheet takes more files while it is open. Any other dialog takes none.
    fn takes_drops(&self) -> bool {
        match &self.mods.sheet {
            Some(sheet) => !sheet.adding() && self.mods.locked.is_none(),
            None => !self.dialog_over(),
        }
    }

    /// The overlay while files drag over the window, on every tab, and the
    /// add sheet when they drop.
    pub(super) fn drop_files(&mut self, ctx: &egui::Context) {
        let (hovered, dropped) = ctx.input(|i| {
            (
                i.raw.hovered_files.len(),
                (i.raw.dropped_files.iter())
                    .map(|file| file.path().to_path_buf())
                    .collect::<Vec<_>>(),
            )
        });
        if (hovered == 0 && dropped.is_empty()) || !self.takes_drops() {
            return;
        }
        if !self.service.is_ready() {
            // Mods says why no mod can be added now.
            if !dropped.is_empty() {
                self.open_tab(Tab::Mods);
            }
            return;
        }
        if !dropped.is_empty() {
            self.add_files(dropped);
            return;
        }
        let title = format!(
            "Drop {} to add to {}",
            count(hovered, "file"),
            quoted(&self.shown_name(self.mods_game().key()))
        );
        let files = match hovered {
            1 => "the file".to_string(),
            2 => "both files".to_string(),
            n => format!("all {n} files"),
        };
        let line = format!("kjk checks {files} before changing your profile.");
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("drop overlay"),
        ));
        painter.rect_filled(screen, egui::CornerRadius::ZERO, theme::SCRIM);
        let box_rect = egui::Rect::from_center_size(screen.center(), egui::vec2(440.0, 120.0));
        painter.rect_filled(
            box_rect,
            egui::CornerRadius::same(theme::RADIUS_LG),
            theme::SURFACE_RAISED,
        );
        painter.extend(egui::Shape::dashed_line(
            &[
                box_rect.left_top(),
                box_rect.right_top(),
                box_rect.right_bottom(),
                box_rect.left_bottom(),
                box_rect.left_top(),
            ],
            egui::Stroke::new(theme::HAIRLINE, theme::CONTROL_BORDER),
            4.0,
            3.0,
        ));
        painter.text(
            box_rect.center() - egui::vec2(0.0, 12.0),
            egui::Align2::CENTER_CENTER,
            plain(title),
            theme::font(Text::Heading),
            theme::INK,
        );
        painter.text(
            box_rect.center() + egui::vec2(0.0, 14.0),
            egui::Align2::CENTER_CENTER,
            plain(line),
            theme::font(Text::Label),
            theme::INK_MUTED,
        );
    }
}

/// How much of a step is done, from 0 to 1.
fn fraction(progress: &Progress) -> f32 {
    if progress.total == 0 {
        return 0.0;
    }
    progress.done as f32 / progress.total as f32
}

/// The line and the bar while kjk reads `file`.
fn reading(ui: &mut egui::Ui, service: &Client, file: &Path) {
    let file = quoted(&file_name(file));
    let progress = service.progress_of(Query::Inspect);
    let words = match progress.filter(|progress| progress.total > 0) {
        _ if !service.is_ready() => {
            format!("The mod service is not running. kjk reads {file} once the service runs.")
        }
        Some(progress) => format!(
            "kjk is unpacking {file} · {:.0}%",
            fraction(progress) * 100.0
        ),
        None => format!("kjk is reading {file}…"),
    };
    widgets::wrapped(ui, words, Text::Body, theme::INK_MUTED);
    widgets::progress(ui, progress.map_or(0.0, fraction));
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A part of the sheet: a hairline above, then its label.
fn sheet_section(ui: &mut egui::Ui, label: &str) {
    ui.add_space(theme::SPACE_3);
    widgets::hairline(ui);
    section_label(ui, label);
}

/// What an update does with the mod `name`. With `restores`, the version is
/// the one that the profile has, and kjk only puts its missing files back.
fn update_words(name: &str, restores: bool) -> String {
    let name = quoted(name);
    if restores {
        format!("kjk puts the missing files of {name} back into the library. The mod keeps its place in the list, its options, its pin and its group.")
    } else {
        format!("{name} keeps its place in the list, its options, its pin and its group. The old version stays in the library, so Undo can go back to it.")
    }
}

/// A sentence behind a dot in `color`.
fn dotted(ui: &mut egui::Ui, color: egui::Color32, words: &str) {
    ui.horizontal_top(|ui| {
        widgets::dot(ui, color);
        widgets::wrapped(ui, words, Text::Body, theme::INK_BRIGHT);
    });
}

/// The two-line card of a file that kjk cannot add, with its button.
fn failure_card(ui: &mut egui::Ui, failure: &Failure, acts: &mut Vec<Act>) {
    let (what, then) = failure.lines();
    ui.add_space(theme::SPACE_2);
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(egui::Stroke::new(theme::HAIRLINE, theme::LINE))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
        .inner_margin(egui::Margin::symmetric(theme::SPACE_3 as i8, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = theme::SPACE_1;
            dotted(ui, theme::ERROR, &what);
            widgets::wrapped(ui, then, Text::Label, theme::INK_MUTED);
            if let Some((remedy, words)) = failure.remedy() {
                ui.add_space(theme::SPACE_1);
                if widgets::compact_button(ui, &words).clicked() {
                    acts.push(Act::Remedy(remedy));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::Refusal;

    /// What a file of the sheet is in a test.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Is {
        /// The player accepted it.
        Accepted,
        /// kjk read it, and the player did not decide yet.
        Ready,
        Reading,
        Failed,
    }
    use Is::*;

    /// A sheet with one file for each of `items`, a game and a state. It
    /// shows the last file.
    fn sheet(items: &[(&str, Is)]) -> Sheet {
        let mut sheet = Sheet::new(Vec::new(), "k1", Some("restored".into()));
        for (at, (game, is)) in items.iter().enumerate() {
            let mut item = Item::new(PathBuf::from(format!("/mods/{at}.zip")), game);
            item.accepted = *is == Accepted;
            item.state = match is {
                Accepted | Ready => Found::Ready(Box::default()),
                Reading => Found::Reading,
                Failed => Found::Failed(Failure::Damaged),
            };
            sheet.items.push(item);
        }
        sheet.at = items.len().saturating_sub(1);
        sheet
    }

    /// The names of the sheet's files, and whether the player accepted them.
    fn files(sheet: &Sheet) -> Vec<(String, bool)> {
        (sheet.items.iter())
            .map(|item| (file_name(&item.file), item.accepted))
            .collect()
    }

    #[test]
    fn the_buttons_say_how_many_mods_they_add() {
        // The states of the files, of which the last one is on screen, then
        // the main button, what it does, and the Skip button.
        type Case<'a> = (&'a [Is], &'a str, Option<Act>, Option<&'a str>);
        let cases: [Case; 9] = [
            (&[Ready], "Add mod", Some(Act::Accept), None),
            // The add of an accepted mod failed, and the player presses the
            // button again.
            (&[Accepted], "Add mod", Some(Act::Accept), None),
            (&[Reading], "Add mod", None, None),
            (&[Failed], "Add mod", None, None),
            (
                &[Accepted, Ready],
                "Add 2 mods",
                Some(Act::Accept),
                Some("Skip and add 1 mod"),
            ),
            (
                &[Accepted, Accepted, Accepted],
                "Add 3 mods",
                Some(Act::Accept),
                Some("Skip and add 2 mods"),
            ),
            (&[Accepted, Failed], "Add 1 mod", Some(Act::Skip), None),
            (&[Failed, Ready], "Add mod", Some(Act::Accept), Some("Skip")),
            (&[Failed, Failed], "Add mod", None, Some("Skip")),
        ];
        for (states, main, act, skip) in cases {
            let items: Vec<(&str, Is)> = states.iter().map(|is| ("k1", *is)).collect();
            let mut sheet = sheet(&items);
            let expected = Buttons {
                main: main.into(),
                act,
                skip: skip.map(str::to_string),
            };
            assert_eq!(sheet.buttons(false), expected, "{states:?}");
            sheet.adding = Some("k1".into());
            let adding = sheet.buttons(false);
            assert_eq!((adding.act, adding.skip), (None, None), "{states:?}");
        }
        let mut two = sheet(&[("k1", Ready), ("k1", Reading)]);
        assert_eq!(two.buttons(false).act, None);
        two.at = 0;
        assert_eq!(two.buttons(false).main, "Add and go on");
        assert_eq!(sheet(&[("k1", Ready)]).buttons(true).main, "Update mod");
    }

    #[test]
    fn each_mod_goes_to_its_own_game_one_request_after_the_other() {
        let mut sheet = sheet(&[
            ("k1", Accepted),
            ("tsl", Accepted),
            ("k1", Failed),
            ("k1", Accepted),
        ]);
        let mut requests = Vec::new();
        while let Some(game) = sheet.next_game() {
            let paths: Vec<Value> = (sheet.commands(&game).iter())
                .map(|command| command["path"].clone())
                .collect();
            requests.push((game.clone(), paths));
            sheet.adding = Some(game);
            sheet.answered(Ok(Vec::new()));
        }
        assert_eq!(
            requests,
            [
                (
                    "k1".to_string(),
                    vec![json!("/mods/0.zip"), json!("/mods/3.zip")]
                ),
                ("tsl".to_string(), vec![json!("/mods/1.zip")]),
            ]
        );
        assert_eq!(sheet.added, [("k1".into(), 2), ("tsl".into(), 1)]);
    }

    #[test]
    fn a_refused_add_keeps_the_mods_that_are_not_added() {
        let mut sheet = sheet(&[("k1", Accepted), ("tsl", Accepted), ("tsl", Accepted)]);
        for answer in [Ok(Vec::new()), Err("The disk is full.".to_string())] {
            sheet.adding = sheet.next_game();
            sheet.answered(answer);
        }
        assert!(!sheet.adding());
        assert_eq!(sheet.problem.as_deref(), Some("The disk is full."));
        assert_eq!(
            files(&sheet),
            [("1.zip".into(), false), ("2.zip".into(), false)]
        );
        assert_eq!(sheet.at, 0);
        assert_eq!(sheet.added, [("k1".into(), 1)]);
        // The player goes through the two files again.
        assert_eq!(sheet.buttons(false).main, "Add and go on");
    }

    #[test]
    fn a_file_that_kjk_read_already_is_not_read_again() {
        // What the file is, whether its warnings are known, and what the
        // sheet still asks.
        let cases = [
            (Reading, false, Some(Question::Inspect)),
            (Ready, false, Some(Question::DryRun)),
            (Ready, true, None),
            (Failed, false, None),
        ];
        for (is, known, asks) in cases {
            let mut sheet = sheet(&[("k1", is)]);
            sheet.current_mut().unwrap().outcome = known.then(Outcome::default);
            assert_eq!(sheet.question(), asks, "{is:?} {known}");
        }
    }

    #[test]
    fn mods_opens_the_other_game_only_when_every_added_mod_went_there() {
        type Case<'a> = (&'a [(&'a str, usize)], Option<Game>, Option<&'a str>);
        let cases: [Case; 4] = [
            (&[], None, None),
            (&[("k1", 2)], None, None),
            (
                &[("tsl", 1)],
                Some(Game::Tsl),
                Some("Added 1 mod to the KOTOR II profile \"tsl's own\"."),
            ),
            (
                &[("k1", 2), ("tsl", 1)],
                None,
                Some("Added 2 mods to the KOTOR profile \"k1's own\" and 1 mod to the KOTOR II profile \"tsl's own\"."),
            ),
        ];
        for (added, game, words) in cases {
            let added: Vec<(String, usize)> = (added.iter())
                .map(|(game, n)| (game.to_string(), *n))
                .collect();
            let after = after_add(&added, "k1", |game| format!("{game}'s own"));
            assert_eq!(after, (game, words.map(str::to_string)), "{added:?}");
        }
    }

    #[test]
    fn a_file_that_is_read_again_keeps_nothing_of_the_first_time() {
        let mut sheet = sheet(&[("k1", Failed)]);
        sheet.problem = Some("The disk is full.".into());
        let item = sheet.current_mut().unwrap();
        item.option = Some("Full install".into());
        item.outcome = Some(Outcome::default());
        item.accepted = true;
        sheet.read_again(|item| item.game = "tsl".into());
        let item = sheet.current().unwrap();
        assert!(matches!(item.state, Found::Reading));
        assert_eq!((&item.option, &item.outcome), (&None, &None));
        assert!(!item.accepted);
        assert_eq!(item.game, "tsl");
        assert_eq!(file_name(&item.file), "0.zip");
        assert_eq!(sheet.problem, None);
    }

    #[test]
    fn a_file_waits_for_a_service_that_starts_again() {
        let stopped = || Err(Refusal::new(crate::service::STOPPED, "It stopped."));
        for (is, asks) in [(Reading, Question::Inspect), (Ready, Question::DryRun)] {
            let mut sheet = sheet(&[("k1", is)]);
            assert_eq!(sheet.again(true), None, "{is:?}");
            assert_eq!(sheet.answer(stopped()), None);
            assert_eq!(sheet.again(false), None, "the service does not run yet");
            assert_eq!(sheet.again(true), Some(asks));
            assert_eq!(sheet.again(true), None, "the sheet asks once");
            assert!(sheet.answer(Ok(json!({}))).is_some());
            assert_eq!(sheet.again(true), None);
        }
    }

    #[test]
    fn the_sheet_belongs_to_the_profile_it_was_opened_for() {
        let mut sheet = sheet(&[("k1", Ready)]);
        let cases = [
            (Some("restored"), true),
            (Some("other"), false),
            (None, false),
        ];
        for (profile, stays) in cases {
            assert_eq!(sheet.stays_for(profile), stays, "{profile:?}");
        }
        sheet.adding = Some("k1".into());
        for (profile, _) in cases {
            assert!(sheet.stays_for(profile), "{profile:?}");
        }
    }
}
