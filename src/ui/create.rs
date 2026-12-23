//! The Create tab: the mods that the player and their AIs made, with a row
//! for each one. `crate::my_mods` writes the words of the rows.

use super::ask::Elsewhere;
use super::menu::{self, MenuPlace};
use super::mod_tools::Tools;
use super::mods_list::{menu_choice, menu_line, paint_row_back, Mark};
use super::*;
use crate::adding::has_profiles;
use crate::kept::Later;
use crate::my_mods::{self, MyMod};
use crate::service::view::{Access, Listing, ModRow, View};
use crate::service::Query;
use crate::widgets::Cell;
use serde_json::json;
use std::collections::BTreeSet;
use std::path::Path;

/// The feature of a mod service that lists the player's own mods.
pub(super) const MY_MODS: &str = "my_mods";

/// How often the launcher asks for the mods while Create is on the screen
/// and the window has the focus. The service says nothing when a file of a
/// mod changes.
const ASK_EVERY: Duration = Duration::from_secs(5);

/// The Create tab's own state.
#[derive(Default)]
pub(super) struct CreateView {
    /// The mods in the service's last answer.
    pub(super) mods: Option<Arc<Vec<MyMod>>>,
    /// Why the service did not list the mods the last time.
    refused: Option<String>,
    /// The game whose mods the page shows. It shows every mod without one.
    filter: Option<Game>,
    /// Whether the mods can be other ones than in the last answer.
    pub(super) due: bool,
    asked: Option<Instant>,
    seen: Seen,
    /// The open right-click menu, and the folder of its mod.
    pub(super) menu: Option<(MenuPlace, PathBuf)>,
    /// The folder of the mod that the player asked for on Mods. Its row gets
    /// the focus.
    find: Option<PathBuf>,
    /// The folder of the mod whose row had the focus last. The launcher draws
    /// this row also when it is not on the screen.
    focus: Option<PathBuf>,
    pub(super) tools: Tools,
}

/// What the launcher saw on the last frame. A change of any of it can mean
/// that the mods changed too.
#[derive(Clone, Copy, Default, PartialEq)]
struct Seen {
    /// Whether Create was on the screen.
    open: bool,
    /// Whether the window had the focus.
    focused: bool,
    /// The run of the service, and its newest revision.
    run: usize,
    rev: u64,
}

/// What the player can do with a mod, from its row or its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Try,
    OpenStudio,
    OpenFolder,
    Pack,
    ShowInMods,
    AddToProfile,
}

/// What the player did on a row.
enum RowEvent {
    Menu(MenuPlace),
    Act(Act),
}

#[cfg(test)]
impl CreateView {
    /// The mods in the service's last answer.
    pub(super) fn mods(&self) -> Option<Arc<Vec<MyMod>>> {
        self.mods.clone()
    }

    /// When the launcher last asked for the mods.
    pub(super) fn asked(&self) -> Option<Instant> {
        self.asked
    }
}

impl Ready {
    /// Takes the service's answer with the player's own mods.
    pub(super) fn take_my_mods(&mut self) {
        match self.service.take_answer(Query::MyMods) {
            Some(Ok(answer)) => {
                let mods = my_mods::read(&answer);
                self.create.refused = None;
                if self.create.mods.is_none() && self.create.find.is_none() {
                    // The page opened without its rows.
                    self.nav.want_landing |= self.tab == Tab::Create;
                }
                if self.create.mods.as_deref() != Some(&mods) {
                    self.create.mods = Some(Arc::new(mods));
                }
            }
            Some(Err(refusal)) => self.create.refused = Some(refusal.sentence()),
            None => {}
        }
    }

    /// Runs on every frame. Asks the service for the player's own mods when
    /// they can have changed. `changed` is whether the service told of a
    /// change since the last frame.
    pub(super) fn keep_my_mods(&mut self, ctx: &egui::Context, changed: bool) {
        // Mods says which mods are the player's own, and which of them kjk Studio
        // can open. A mod from the library is none of them.
        let maybe = |row: &ModRow| row.library.is_none() && !row.foundation();
        let for_mods = self.tab == Tab::Mods
            && (self.mods.seen.as_ref()).is_some_and(|listing| listing.mods.iter().any(maybe));
        let focused = ctx.input(|i| i.focused);
        let seen = Seen {
            open: self.tab == Tab::Create,
            focused,
            run: self.service.starts(),
            rev: self.service.view().rev,
        };
        let create = &mut self.create;
        if !seen.open {
            create.menu = None;
        }
        create.due |= changed || seen != create.seen;
        create.seen = seen;
        let shown = seen.open || for_mods;
        if !shown || !self.service.is_ready() || !self.service.has(MY_MODS) {
            return;
        }
        // The answer wakes the window, and a change since the request is
        // still due then.
        if self.service.asking(Query::MyMods) {
            return;
        }
        let age = create.asked.map(|at| at.elapsed());
        let late = seen.open && focused && age.is_none_or(|age| age >= ASK_EVERY);
        if create.due || late {
            create.due = false;
            create.asked = Some(Instant::now());
            (self.service).query(Query::MyMods, json!({ "op": "my_mods" }));
        } else if let Some(age) = age.filter(|_| seen.open && focused) {
            ctx.request_repaint_after(ASK_EVERY - age);
        }
    }

    /// The mods of `listing` that are the player's own. The service's list of
    /// My mods says so. For a kjk without that list, and until the list is
    /// there, the names of the folders do.
    pub(super) fn my_mods_in(&mut self, listing: &Arc<Listing>) -> Arc<BTreeSet<String>> {
        let mods = (self.create.mods.clone()).filter(|_| self.service.has(MY_MODS));
        let mut kept = std::mem::take(&mut self.mods.own);
        let own = kept.get((listing.clone(), mods), |(listing, mods)| {
            let own = |row: &&ModRow| match (mods, self.folder_path(row)) {
                (Some(mods), Some(folder)) => {
                    (mods.iter()).any(|one| my_mods::same_folder(&one.folder, &folder))
                }
                _ => row.in_my_mods(),
            };
            let own = listing.mods.iter().filter(own);
            Arc::new(own.map(|row| row.name.clone()).collect())
        });
        let own = own.clone();
        self.mods.own = kept;
        own
    }

    /// The Create tab, which scrolls as a whole. Until the mod service
    /// answers, it shows the same state of the service as Mods.
    pub(super) fn create_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let delta = if self.keys_taken() {
            0.0
        } else {
            self.pending_scroll_delta
        };
        // The menu goes back when it stays open.
        let menu = self.create.menu.take();
        play::scrolling(ui, "create_page_scroll", delta, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(
                    theme::SPACE_8 as i8,
                    theme::SPACE_4 as i8,
                ))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    match self.no_service() {
                        Some(why) => self.service_panel(ui, ctx, why),
                        None if self.service.has(MY_MODS) => {
                            self.create_page(ui, ctx);
                            self.my_mod_menu(ctx, menu);
                        }
                        None => self.create_needs_newer_kjk(ui, ctx),
                    }
                });
        });
    }

    /// The selected kjk has a mod service, which cannot list the player's
    /// own mods yet.
    fn create_needs_newer_kjk(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let line = format!(
            "Create needs kjk {} or newer. You selected {}.",
            mod_link::SERVICE_SINCE,
            self.selected_title()
        );
        self.other_kjk(ui, ctx, "Create needs a newer kjk", vec![line], true);
    }

    /// The page while the service answers.
    fn create_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.spacing_mut().item_spacing.y = 0.0;
        self.studio_row(ui, ctx);
        self.my_mods_section(ui, ctx);
        self.create_help(ui, ctx);
    }

    /// The player's own mods, under one header row.
    fn my_mods_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.my_mods_header(ui);
        ui.add_space(theme::SPACE_2);
        let Some(mods) = self.create.mods.clone() else {
            let words =
                (self.create.refused.clone()).unwrap_or_else(|| "Loading your mods…".into());
            widgets::muted(ui, words);
            return;
        };
        if mods.is_empty() {
            widgets::panel(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme::SPACE_1;
                let words = "You have no mods here yet.";
                ui.label(widgets::text(words, Text::Heading, theme::INK));
                let access = self.service.view().access;
                let stopped = access.and_then(Access::only_reads);
                widgets::muted(ui, how_to_make(self.can_have_studio(), stopped));
            });
            return;
        }
        self.find_row(ctx, &mods);
        let filter = self.create.filter;
        let shown: Vec<&MyMod> = mods.iter().filter(|one| one.shows_for(filter)).collect();
        if let Some(game) = filter.filter(|_| shown.is_empty()) {
            widgets::muted(
                ui,
                format!("You have no mods for {} here yet.", game.name()),
            );
            return;
        }
        for (one, event) in self.rows(ui, &shown) {
            match event {
                RowEvent::Menu(place) => self.create.menu = Some((place, one.folder.clone())),
                RowEvent::Act(act) => self.my_mod_act(ctx, one, act),
            }
        }
    }

    /// Opens Create with the focus on the row of the mod in `folder`.
    pub(super) fn show_in_create(&mut self, folder: PathBuf) {
        self.open_tab(Tab::Create);
        self.create.find = Some(folder);
    }

    /// Puts the focus on the row that the player asked for on Mods, with no
    /// filter that hides it. The page scrolls to the row.
    fn find_row(&mut self, ctx: &egui::Context, mods: &[MyMod]) {
        let Some(folder) = self.create.find.take() else {
            return;
        };
        let folders = mods.iter().map(|one| one.folder.clone()).collect();
        let found = self.find_folder(ctx, &folder, folders);
        let here = |one: &&MyMod| found == Search::Found(one.folder.clone());
        let Some(one) = mods.iter().find(here) else {
            // The mod can be newer than the list, which is on its way then.
            let later = self.create.due || self.service.asking(Query::MyMods);
            if later || found == Search::Looking {
                self.create.find = Some(folder);
            }
            return;
        };
        if !one.shows_for(self.create.filter) {
            self.create.filter = None;
        }
        ctx.memory_mut(|m| m.request_focus(mod_id(one)));
        self.create.focus = Some(one.folder.clone());
    }

    /// The one of `folders` that is the folder `wanted`. The names count
    /// first. When none fits, another thread follows the links in the names.
    pub(super) fn find_folder(
        &mut self,
        ctx: &egui::Context,
        wanted: &Path,
        folders: Vec<PathBuf>,
    ) -> Search {
        let mut all = folders.iter();
        if let Some(one) = all.find(|one| my_mods::same_folder(one, wanted)) {
            return Search::Found(one.clone());
        }
        let key = (wanted.to_path_buf(), folders);
        let look = |(wanted, folders): &(PathBuf, Vec<PathBuf>)| {
            crate::folders::same_on_disk(wanted, folders)
        };
        match self.looked.same.get(ctx, key.clone(), look) {
            Some((known, found)) if *known == key => {
                (found.clone()).map_or(Search::Nowhere, Search::Found)
            }
            _ => Search::Looking,
        }
    }

    /// Whether the control `id` is the row of a mod, whose menu opens with
    /// every button that presses a control.
    pub(super) fn is_my_mod(&self, id: egui::Id) -> bool {
        let mods = self.create.mods.iter().flat_map(|mods| mods.iter());
        self.tab == Tab::Create && mods.into_iter().any(|one| mod_id(one) == id)
    }

    /// The row with the section's name, the filter by game and `Open folder`.
    fn my_mods_header(&mut self, ui: &mut egui::Ui) {
        let mut open = false;
        let size = egui::vec2(ui.available_width(), theme::SEGMENTED);
        let middle = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, middle, |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_3;
            widgets::section_label(ui, "My mods");
            let of_game = |game: Game| (Some(game), game.name());
            let options = [(None, "All"), of_game(Game::K1), of_game(Game::Tsl)];
            if let Some(filter) = widgets::segmented(ui, Some(self.create.filter), &options) {
                self.create.filter = filter;
            }
            if !self.gamescope {
                widgets::at_end(ui, egui::Align::Center, |ui| {
                    let button = widgets::compact_button(ui, "Open folder");
                    widgets::describe(ui, &button, "My mods");
                    open = button.clicked();
                });
            }
        });
        if open {
            if let Some(hello) = self.service.hello() {
                let mods = self.create.mods.as_deref().map_or(&[][..], Vec::as_slice);
                launch::open_folder(&my_mods::home(mods, &hello.root));
            }
        }
    }

    /// The rows of `mods`, and what the player did on them. The launcher draws
    /// only the rows that the player can see or go to with a key or a
    /// controller.
    fn rows<'a>(&mut self, ui: &mut egui::Ui, mods: &[&'a MyMod]) -> Vec<(&'a MyMod, RowEvent)> {
        let step = theme::LIST_ROW;
        let size = egui::vec2(ui.available_width(), step * mods.len() as f32);
        let (space, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        // The controls below keep their ids when other rows show, because the
        // rows are in a `Ui` of their own.
        let ui = &mut ui.new_child(egui::UiBuilder::new().id_salt("rows").max_rect(space));
        let near = near_rows(ui.clip_rect().y_range(), space.top(), step);

        let focus = (self.create.focus.as_ref())
            .and_then(|folder| mods.iter().position(|one| one.folder == *folder));
        let mut focused = None;
        let mut events = Vec::new();
        let ctx = ui.ctx().clone();
        let page = Page {
            ready: self,
            view: self.service.view(),
            columns: self.columns(ui, mods, space),
        };
        for (at, one) in mods.iter().enumerate() {
            let next_to_focus = focus.is_some_and(|focus| focus.abs_diff(at) <= 1);
            let an_end = at == 0 || at + 1 == mods.len();
            if !(near.contains(&at) || next_to_focus || an_end) {
                continue;
            }
            let top = space.top() + step * at as f32;
            let rect = egui::Rect::from_x_y_ranges(space.x_range(), top..=top + step);
            let has_focus = nav::has_focus_in(&ctx, || {
                let event = page.row(ui, rect, one, at == 0);
                events.extend(event.map(|event| (*one, event)));
            });
            if has_focus {
                focused = Some(one.folder.clone());
            }
        }
        self.create.focus = focused.or(self.create.focus.take());
        events
    }

    /// Where the parts of the rows of `mods` are, which have the width of
    /// `space`.
    fn columns(&self, ui: &egui::Ui, mods: &[&MyMod], space: egui::Rect) -> Columns {
        let cell = |words, style| Cell::new(words, style, theme::INK);
        let cells: Vec<Vec<Cell>> = (mods.iter())
            .map(|one| {
                let game = one.game_tag().unwrap_or_default();
                let (name, game) = (cell(one.name(), Text::Body), cell(game, Text::Label));
                vec![name, game, cell("", Text::Label)]
            })
            .collect();
        let starts = widgets::columns(ui, &cells);
        let try_it = space.right() - theme::COMPACT - widgets::ghost_width(ui, TRY);
        let studio = if self.can_have_studio() && mods.iter().any(|one| one.studio) {
            try_it - widgets::ghost_width(ui, studio::OPEN_STUDIO)
        } else {
            try_it
        };
        Columns {
            game: space.left() + starts[1],
            about: space.left() + starts[2],
            studio,
            try_it,
        }
    }

    /// The menu of a mod that was open on the last frame, if there was one.
    fn my_mod_menu(&mut self, ctx: &egui::Context, menu: Option<(MenuPlace, PathBuf)>) {
        let Some((place, folder)) = menu else {
            return;
        };
        let again = |(new, of): &(MenuPlace, PathBuf)| *of == folder && place.same_button(new);
        if self.create.menu.as_ref().is_some_and(again) {
            // A second click on the button closes its menu.
            self.create.menu = None;
            return;
        }
        // The folder can go away while its menu is open.
        let mods = self.create.mods.clone().unwrap_or_default();
        let Some(one) = mods.iter().find(|one| one.folder == folder) else {
            return;
        };
        let (picked, open) = place.show(ctx, "create menu", |ui| self.my_mod_menu_items(ui, one));
        if let Some(act) = picked {
            if place.by_key() && self.stops_its_control(act) {
                // The menu can be of the button that stops working.
                ctx.memory_mut(|m| m.request_focus(mod_id(one)));
            }
            self.my_mod_act(ctx, one, act);
        }
        if open {
            self.create.menu = Some((place, folder));
        }
    }

    fn my_mod_menu_items(&self, ui: &mut egui::Ui, one: &MyMod) -> Option<Act> {
        let mut picked = None;
        let mut item = |ui: &mut egui::Ui, words: &str, act: Act, cannot: Option<String>| {
            if menu_choice(ui, words, cannot) {
                picked = Some(act);
            }
        };
        if let Some(error) = one.error() {
            let room = egui::Margin::symmetric(theme::SPACE_2 as i8, theme::SPACE_1 as i8);
            (egui::Frame::new().inner_margin(room)).show(ui, |ui| {
                widgets::wrapped(ui, error, Text::Label, theme::INK_MUTED);
            });
            menu_line(ui);
        }
        for (act, words, cannot) in self.tools_of(one) {
            item(ui, words, act, cannot);
        }
        match self.place_in_mods(one) {
            Some(InMods::Shown) => {
                menu_line(ui);
                item(ui, "Show in Mods", Act::ShowInMods, None);
            }
            Some(InMods::CanAdd(profile)) => {
                menu_line(ui);
                let cannot = self.adding().then(|| ask::ADDING.to_string());
                item(ui, &format!("Add to {profile}"), Act::AddToProfile, cannot);
            }
            None => {}
        }
        picked
    }

    /// What the player can do with a mod and its files, and why something does
    /// not work now. The menu has all of it, and the row has a button for
    /// `Open Studio` and for `Try`. A mod has `Open Studio` when kjk Studio can
    /// show it. Steam Deck Game Mode has no place for the windows of kjk Studio
    /// and of a folder.
    fn tools_of(&self, one: &MyMod) -> Vec<(Act, &'static str, Option<String>)> {
        let mut tools = vec![(Act::Try, TRY, self.cannot_try(one))];
        if one.studio && self.can_have_studio() {
            let cannot = self.cannot_open_studio();
            tools.push((Act::OpenStudio, studio::OPEN_STUDIO, cannot));
        }
        if !self.gamescope {
            tools.push((Act::OpenFolder, "Open folder", None));
        }
        tools.push((Act::Pack, "Pack", self.cannot_pack(one)));
        tools
    }

    /// Whether the button that does `act` stops working for some time. The focus
    /// goes to the row of the mod then.
    fn stops_its_control(&self, act: Act) -> bool {
        match act {
            Act::Try => true,
            // Without kjk Studio a question opens, and the button still works.
            Act::OpenStudio => self.has_studio(),
            _ => false,
        }
    }

    /// Where the mod is in the active profile of its game. `None` is for a
    /// mod that no profile can have: a mod for Jedi Academy, a folder that
    /// kjk cannot read, and a mod of a game without an active profile.
    fn place_in_mods(&self, one: &MyMod) -> Option<InMods> {
        let game = one.game.as_deref().filter(|game| has_profiles(game))?;
        let view = self.service.view();
        let active = view.active(game)?;
        Some(if one.used_by.iter().any(|slug| slug == active) {
            InMods::Shown
        } else {
            InMods::CanAdd(profile_name(view, active))
        })
    }

    fn my_mod_act(&mut self, ctx: &egui::Context, one: &MyMod, act: Act) {
        match act {
            Act::Try => self.try_mod(ctx, one),
            Act::Pack => self.pack_mod(ctx, one),
            Act::OpenStudio => self.open_studio(ctx, Some((&one.folder, one.name()))),
            Act::OpenFolder => self.open_mod_folder(ctx, &one.folder, one.name()),
            Act::ShowInMods => {
                if let Some(game) = &one.game {
                    self.show_in_mods(game, one.folder.clone());
                }
            }
            Act::AddToProfile => {
                if let Some(game) = one.game.clone() {
                    let undo = Some(one.name().to_string());
                    self.add_to_active(Elsewhere { game, undo }, json!(one.folder));
                }
            }
        }
    }

    /// Opens the folder of a mod, unless someone deleted it a moment ago.
    /// Another thread looks for it, and `folder_gone` then says that it is not
    /// there.
    pub(super) fn open_mod_folder(&self, ctx: &egui::Context, folder: &Path, name: &str) {
        let (folder, name) = (folder.to_path_buf(), name.to_string());
        let (gone, ctx) = (self.gone.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            if crate::folders::is_there(&folder) {
                launch::open_folder(&folder);
            } else {
                let _ = gone.send(name);
                ctx.request_repaint();
            }
        });
    }

    /// Says that the folder of a mod, which the player wanted to open, is gone.
    pub(super) fn folder_gone(&mut self) {
        let Some(name) = self.gone.1.try_iter().last() else {
            return;
        };
        let name = crate::service::names::quoted(&name);
        let words = format!("The folder of {name} is not there any more.");
        self.notice = Some(Notice::Warn(words));
        self.create.due = true;
        self.mods.folder = Later::default();
    }
}

/// What the launcher knows about a folder that it looks for.
#[derive(Debug, PartialEq)]
pub(super) enum Search {
    Found(PathBuf),
    Nowhere,
    /// Another thread still looks at the disk.
    Looking,
}

/// Where a mod is in the active profile of its game.
enum InMods {
    /// The profile has the mod, so Mods shows it.
    Shown,
    /// The profile with this name does not have the mod.
    CanAdd(String),
}

/// How the player gets a first mod. `studio` says whether kjk Studio can open,
/// and `stopped` says why an AI may only read.
fn how_to_make(studio: bool, stopped: Option<&str>) -> String {
    match (studio, stopped) {
        (true, None) => "Make one in kjk Studio, or ask your AI to make one.".into(),
        (false, None) => "Ask your AI to make one, such as a new lightsaber.".into(),
        (studio, Some(why)) => {
            let own = if studio {
                "Make one in kjk Studio. "
            } else {
                ""
            };
            format!("{own}Your AI cannot make one, because {why}.")
        }
    }
}

fn mod_id(one: &MyMod) -> egui::Id {
    egui::Id::unique("my mod").with(&one.folder)
}

/// The rows that are on the screen, with one more above and one more below.
/// `seen` is the part of the page on the screen, `top` is where the first row
/// starts, and a row is `step` high.
fn near_rows(seen: egui::Rangef, top: f32, step: f32) -> std::ops::RangeInclusive<usize> {
    let row = |y: f32| ((y - top) / step).floor().max(0.0) as usize;
    row(seen.min).saturating_sub(1)..=row(seen.max) + 1
}

/// The name of the profile `slug`.
fn profile_name(view: &View, slug: &str) -> String {
    view.profile_name(slug).unwrap_or(slug).to_string()
}

/// Where the parts of the rows start, so that they line up from row to row.
struct Columns {
    game: f32,
    about: f32,
    /// `Open Studio`, or the same place as `try_it` when no row has it.
    studio: f32,
    try_it: f32,
}

/// What every row of the page needs.
struct Page<'a> {
    ready: &'a Ready,
    view: &'a View,
    columns: Columns,
}

impl Page<'_> {
    /// The row of `one` in `rect`: its name, its game, one line about it, and
    /// its buttons. `first` is whether it is the first row of the page.
    fn row(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        one: &MyMod,
        first: bool,
    ) -> Option<RowEvent> {
        let id = mod_id(one);
        // The words stand below the words of the header, so the fill of the row
        // reaches further than the page on both sides.
        let whole = rect.expand2(egui::vec2(theme::SPACE_3, 0.0));
        let row = ui.interact(whole, id, egui::Sense::click());
        paint_row_back(
            ui.painter(),
            whole,
            false,
            row.contains_pointer(),
            Mark::None,
        );
        let working = (self.ready.create.tools.word(&one.folder))
            .or_else(|| self.ready.studio.word(&one.folder));
        let words = rect.with_max_x(self.columns.studio - theme::SPACE_4);
        let full = one.in_full(|slug| profile_name(self.view, slug));
        let hover = self.words(ui, words, one, &full, working);
        let mut about = match (one.error(), one.game_tag()) {
            (Some(error), _) => format!("{CANNOT_READ}. {error}"),
            (None, Some(game)) => format!("{game} · {full}"),
            (None, None) => full,
        };
        if let Some(working) = working {
            about = format!("{about} · {working}");
        }
        widgets::name(&row, one.name());
        widgets::describe(ui, &row, &about);
        widgets::focus_outline_row(ui, &row, words, first);
        // The keyboard and a controller open the menu of a row with the button
        // that presses a control. A click of the mouse does nothing.
        let pressed = row.clicked() && row.interact_pointer_pos().is_none();
        // X on a controller asks for the menu of a control.
        let menu_of = self.ready.mods.menu_of;
        let event = menu::opens(ui, &row, menu_of)
            .or_else(|| pressed.then(|| MenuPlace::of(&row)))
            .map(RowEvent::Menu);
        if !hover.is_empty() {
            ui.interact(words, id.with("text"), egui::Sense::hover())
                .tip(hover);
        }
        // A child has no say in where the page goes on below the rows.
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .scope_id(id.with("buttons"))
                .max_rect(rect.with_min_x(self.columns.studio))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ui.spacing_mut().item_spacing.x = 0.0;
        self.buttons(&mut ui, one).or(event)
    }

    /// The buttons at the end of a row, which say the mod's name to a screen
    /// reader.
    fn buttons(&self, ui: &mut egui::Ui, one: &MyMod) -> Option<RowEvent> {
        let mut event = None;
        // `Try` is in one column, also when a row has no `Open Studio`.
        let tools = self.ready.tools_of(one);
        for wanted in [Act::OpenStudio, Act::Try] {
            let Some((act, words, cannot)) = tools.iter().find(|(act, ..)| *act == wanted) else {
                ui.add_space(self.columns.try_it - self.columns.studio);
                continue;
            };
            let button = ui.add_enabled_ui(cannot.is_none(), |ui| widgets::quiet_button(ui, words));
            let mut button = button.inner;
            widgets::describe(ui, &button, one.name());
            if let Some(why) = cannot {
                button = button.tip_disabled(why.as_str());
            }
            if button.clicked() {
                if button.has_focus() && self.ready.stops_its_control(*act) {
                    ui.memory_mut(|m| m.request_focus(mod_id(one)));
                }
                event = Some(RowEvent::Act(*act));
            } else if let Some(place) = menu::opens(ui, &button, self.ready.mods.menu_of) {
                event = Some(RowEvent::Menu(place));
            }
        }
        let more = widgets::more_button(ui);
        widgets::describe(ui, &more, one.name());
        let asked = menu::opens(ui, &more, self.ready.mods.menu_of);
        if more.clicked() || asked.is_some() {
            event = Some(RowEvent::Menu(MenuPlace::under(&more)));
        }
        event
    }

    /// Paints the name of the mod, its game and the line about it in `rect`.
    /// Returns what the pointer shows on them, which is all that did not fit.
    /// `full` has every maker and every profile. `working` says what kjk does
    /// with the mod now.
    fn words(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        one: &MyMod,
        full: &str,
        working: Option<&str>,
    ) -> String {
        let middle = rect.center().y;
        let paint = |words: &str, style, color, left: f32, end: f32| {
            widgets::paint_centred_within(ui, words, style, color, left, middle, end - left).1
        };
        let Columns { game, about, .. } = self.columns;
        let end = game - theme::SPACE_4;
        let cut = paint(one.name(), Text::Body, theme::INK_BRIGHT, rect.left(), end);
        let tag = one.game_tag().unwrap_or_default();
        paint(tag, Text::Label, theme::INK_FAINT, game, about);
        let room = rect.right() - about;
        let (line, color, more) = if let Some(error) = one.error() {
            (CANNOT_READ.to_string(), theme::ERROR, Some(error))
        } else if let Some(working) = working {
            (working.to_string(), theme::OK, Some(full))
        } else {
            let place = one.place(|slug| profile_name(self.view, slug));
            let line = match one.maker() {
                Some(maker) => in_two_parts(ui, &maker, &place, room),
                None => widgets::cut_to(ui, &place, Text::Label, room),
            };
            let more = (line != full).then_some(full);
            (line, theme::INK_FAINT, more)
        };
        paint(&line, Text::Label, color, about, rect.right());
        let name = cut.then_some(one.name());
        let lines: Vec<&str> = name.into_iter().chain(more).collect();
        lines.join("\n")
    }
}

const TRY: &str = "Try";

/// The line on the row of a folder that kjk cannot read.
const CANNOT_READ: &str = "kjk cannot read this mod";

/// `first` and `second` with a dot between them, on a line that is `room`
/// wide. When both do not fit, each one keeps at least half of the
/// room that it needs, so that a long name of a maker does not hide the
/// profile.
fn in_two_parts(ui: &egui::Ui, first: &str, second: &str, room: f32) -> String {
    const DOT: &str = " · ";
    let wide = |words: &str| widgets::width(ui, words, Text::Label);
    let room = room - wide(DOT);
    let (one, two) = (wide(first), wide(second));
    let half = room / 2.0;
    let one = if one + two <= room {
        one
    } else {
        one.min((room - two).max(half))
    };
    let cut = |words: &str, room: f32| widgets::cut_to(ui, words, Text::Label, room.ceil());
    format!("{}{DOT}{}", cut(first, one), cut(second, room - one))
}
