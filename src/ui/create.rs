//! The Create tab: the mods that the player and their AIs made, with a card
//! for each one. `crate::my_mods` writes the words of the cards.

use super::ask::Elsewhere;
use super::drawings::Drawing;
use super::menu::{self, MenuPlace};
use super::mod_tools::Tools;
use super::mods_list::{menu_choice, menu_line};
use super::pictures::{Loaded, Needs, Pictures, Shown};
use super::*;
use crate::adding::has_profiles;
use crate::kept::Later;
use crate::my_mods::{self, MyMod};
use crate::service::view::{Access, Listing, ModRow, View};
use crate::service::Query;
use serde_json::json;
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
    /// The folder of the mod that the player asked for on Mods. Its card gets
    /// the focus.
    find: Option<PathBuf>,
    /// The folder of the mod whose card had the focus last. The launcher
    /// draws this card also when it is not on the screen.
    focus: Option<PathBuf>,
    pub(super) pictures: Pictures,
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

/// What the player can do with a mod, from its card or its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Try,
    OpenStudio,
    OpenFolder,
    Pack,
    ShowInMods,
    AddToProfile,
}

/// What the player did on a card.
enum CardEvent {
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
    /// Takes the service's answer with the player's own mods. Returns whether
    /// there was one.
    pub(super) fn take_my_mods(&mut self) -> bool {
        match self.service.take_answer(Query::MyMods) {
            Some(Ok(answer)) => {
                let mods = my_mods::read(&answer);
                self.create.refused = None;
                if self.create.mods.is_none() && self.create.find.is_none() {
                    // The page opened without its cards.
                    self.nav.want_landing |= self.tab == Tab::Create;
                }
                if self.create.mods.as_deref() != Some(&mods) {
                    self.create.mods = Some(Arc::new(mods));
                }
                true
            }
            Some(Err(refusal)) => {
                self.create.refused = Some(refusal.sentence());
                false
            }
            None => false,
        }
    }

    /// Runs on every frame. Asks the service for the player's own mods when
    /// they can have changed. `changed` is whether the service told of a
    /// change since the last frame.
    pub(super) fn keep_my_mods(&mut self, ctx: &egui::Context, changed: bool) {
        // Mods needs the list to know which mods kjk Studio can open.
        let mine = |listing: &Listing| listing.mods.iter().any(ModRow::mine);
        let for_mods = self.tab == Tab::Mods
            && self.can_have_studio()
            && self.mods.seen.as_deref().is_some_and(mine);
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
                            self.card_menu(ctx, menu);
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
        let needs = self.my_mods_section(ui, ctx);
        self.create.pictures.need(ctx, needs);
        self.create_help(ui, ctx);
    }

    /// The player's own mods, under one header row. Returns what the cards on
    /// the screen need from the disk.
    fn my_mods_section(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Needs {
        self.my_mods_header(ui);
        ui.add_space(theme::SPACE_2);
        let Some(mods) = self.create.mods.clone() else {
            let words =
                (self.create.refused.clone()).unwrap_or_else(|| "Loading your mods…".into());
            widgets::muted(ui, words);
            return Needs::default();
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
            return Needs::default();
        }
        self.find_card(ctx, &mods);
        let filter = self.create.filter;
        let shown: Vec<&MyMod> = mods.iter().filter(|one| one.shows_for(filter)).collect();
        if let Some(game) = filter.filter(|_| shown.is_empty()) {
            widgets::muted(
                ui,
                format!("You have no mods for {} here yet.", game.name()),
            );
            return Needs::default();
        }
        let (events, needs) = self.cards(ui, &shown);
        for (one, event) in events {
            match event {
                CardEvent::Menu(place) => self.create.menu = Some((place, one.folder.clone())),
                CardEvent::Act(act) => self.card_act(ctx, one, act),
            }
        }
        needs
    }

    /// Opens Create with the focus on the card of the mod in `folder`.
    pub(super) fn show_in_create(&mut self, folder: PathBuf) {
        self.open_tab(Tab::Create);
        self.create.find = Some(folder);
    }

    /// Puts the focus on the card that the player asked for on Mods, with no
    /// filter that hides it. The page scrolls to the card.
    fn find_card(&mut self, ctx: &egui::Context, mods: &[MyMod]) {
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
        ctx.memory_mut(|m| m.request_focus(card_id(one)));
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

    /// Whether the control `id` is a card, whose menu opens with every button
    /// that presses a control.
    pub(super) fn is_card(&self, id: egui::Id) -> bool {
        let mods = self.create.mods.iter().flat_map(|mods| mods.iter());
        self.tab == Tab::Create && mods.into_iter().any(|one| card_id(one) == id)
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

    /// The cards of `mods` in rows of equal cards, what the player did on
    /// them, and what they need from the disk. The launcher draws only the
    /// rows that the player can see or go to with a key or a controller.
    fn cards<'a>(
        &mut self,
        ui: &mut egui::Ui,
        mods: &[&'a MyMod],
    ) -> (Vec<(&'a MyMod, CardEvent)>, Needs) {
        let gap = theme::SPACE_3;
        let width = ui.available_width();
        let columns = columns(width);
        let card = (width - gap * (columns - 1) as f32) / columns as f32;
        let rows: Vec<&[&MyMod]> = mods.chunks(columns).collect();
        let step = theme::CARD + gap;
        let size = egui::vec2(width, step * rows.len() as f32 - gap);
        let (space, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        // The controls below keep their ids when other cards show, because the
        // cards are in a `Ui` of their own.
        let ui = &mut ui.new_child(egui::UiBuilder::new().id_salt("cards").max_rect(space));
        let near = near_rows(ui.clip_rect().y_range(), space.top(), step, rows.len());

        let focus = (self.create.focus.as_ref())
            .and_then(|folder| mods.iter().position(|one| one.folder == *folder));
        let row_of_focus = focus.map(|at| at / columns);
        let mut focused = None;
        let mut events = Vec::new();
        let ctx = ui.ctx().clone();
        let page = Page {
            ready: self,
            view: self.service.view(),
        };
        for (at, row) in rows.iter().enumerate() {
            let next_to_focus = row_of_focus.is_some_and(|focus| focus.abs_diff(at) <= 1);
            let an_end = at == 0 || at + 1 == rows.len();
            if !(near.contains(&at) || next_to_focus || an_end) {
                continue;
            }
            for (column, one) in row.iter().enumerate() {
                let corner = egui::vec2((card + gap) * column as f32, step * at as f32);
                let rect =
                    egui::Rect::from_min_size(space.min + corner, egui::vec2(card, theme::CARD));
                let first = at == 0 && column == 0;
                let has_focus = nav::has_focus_in(&ctx, || {
                    let event = page.card(ui, rect, one, first);
                    events.extend(event.map(|event| (*one, event)));
                });
                if has_focus {
                    focused = Some(one.folder.clone());
                }
            }
        }
        let needs = self.needs_of(near.iter().flat_map(|at| rows[*at].iter().copied()));
        self.create.focus = focused.or(self.create.focus.take());
        (events, needs)
    }

    /// The open right-click menu of a card.
    fn card_menu(&mut self, ctx: &egui::Context, menu: Option<(MenuPlace, PathBuf)>) {
        let Some((place, folder)) = menu else {
            return;
        };
        // The folder can go away while its menu is open.
        let mods = self.create.mods.clone().unwrap_or_default();
        let Some(one) = mods.iter().find(|one| one.folder == folder) else {
            return;
        };
        let (picked, open) =
            place.show(ctx, "create card menu", |ui| self.card_menu_items(ui, one));
        if let Some(act) = picked {
            if place.by_key() && self.stops_its_control(act) {
                // The menu can be of the button that stops working.
                ctx.memory_mut(|m| m.request_focus(card_id(one)));
            }
            self.card_act(ctx, one, act);
        }
        if open {
            self.create.menu = Some((place, folder));
        }
    }

    fn card_menu_items(&self, ui: &mut egui::Ui, one: &MyMod) -> Option<Act> {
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
        let mut tools = self.tools_of(one);
        if tools.iter().any(|(act, ..)| *act == Act::OpenStudio) {
            // The card has no room for this one.
            tools.push((Act::OpenFolder, "Open folder", None));
        }
        for (act, words, cannot) in tools {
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

    /// The buttons of a mod, on its card and in its menu, and why a button
    /// does not work now. The second one opens the mod in kjk Studio, or its
    /// folder when kjk Studio cannot show it. Neither has a place for its
    /// window in Steam Deck Game Mode.
    fn tools_of(&self, one: &MyMod) -> Vec<(Act, &'static str, Option<String>)> {
        let open = if one.studio && self.can_have_studio() {
            Some((
                Act::OpenStudio,
                studio::OPEN_STUDIO,
                self.cannot_open_studio(),
            ))
        } else if !self.gamescope {
            Some((Act::OpenFolder, "Open folder", None))
        } else {
            None
        };
        let try_it = (Act::Try, "Try", self.cannot_try(one));
        let pack = (Act::Pack, "Pack", self.cannot_pack(one));
        [Some(try_it), open, Some(pack)]
            .into_iter()
            .flatten()
            .collect()
    }

    /// Whether the control that does `act` stops working for some time. The
    /// focus goes to the card of the mod then.
    fn stops_its_control(&self, act: Act) -> bool {
        match act {
            Act::Try | Act::Pack => true,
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

    fn card_act(&mut self, ctx: &egui::Context, one: &MyMod, act: Act) {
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

fn card_id(one: &MyMod) -> egui::Id {
    egui::Id::unique("create card").with(&one.folder)
}

/// How many cards of the least width go beside each other in `width`.
fn columns(width: f32) -> usize {
    let gap = theme::SPACE_3;
    let fit = (width + gap) / (theme::CARD_MIN + gap);
    (fit as usize).clamp(1, 3)
}

/// The rows of cards that are on the screen from the top, and then the row
/// below and the row above them. `seen` is the part of the page on the
/// screen, `top` is where the first row starts, and `step` is how far the next
/// row is below a row.
fn near_rows(seen: egui::Rangef, top: f32, step: f32, rows: usize) -> Vec<usize> {
    let row = |y: f32| ((y - top) / step).floor().max(0.0) as usize;
    let (first, last) = (row(seen.min), row(seen.max));
    let around = [Some(last + 1), first.checked_sub(1)];
    (first..=last)
        .chain(around.into_iter().flatten())
        .filter(|at| *at < rows)
        .collect()
}

/// The name of the profile `slug`.
fn profile_name(view: &View, slug: &str) -> String {
    view.profile_name(slug).unwrap_or(slug).to_string()
}

/// What every card of the page needs.
struct Page<'a> {
    ready: &'a Ready,
    view: &'a View,
}

impl Page<'_> {
    /// The card of `one` in `rect`: its picture with the tag of the game, its
    /// name, one line about it, and its buttons. `first` is whether it is the
    /// first card of the page.
    fn card(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        one: &MyMod,
        first: bool,
    ) -> Option<CardEvent> {
        let id = card_id(one);
        let card = ui.interact(rect, id, egui::Sense::click());
        let radius = theme::RADIUS_LG;
        (ui.painter()).rect_filled(rect, egui::CornerRadius::same(radius), theme::SURFACE);
        let mut picture = rect;
        picture.max.y = rect.top() + theme::CARD_PICTURE;
        let shown = self.ready.create.pictures.of(one);
        let working = (self.ready.create.tools.word(&one.folder))
            .or_else(|| self.ready.studio.word(&one.folder));
        self.picture(ui, picture, one, &shown);

        let inner = rect.shrink2(theme::CARD_PAD);
        let text = egui::Rect::from_x_y_ranges(
            inner.x_range(),
            (picture.bottom() + theme::CARD_PAD.y)..=(inner.bottom() - theme::COMPACT),
        );
        let full = one.in_full(|slug| profile_name(self.view, slug));
        let hover = self.words(ui, text, one, &full, working);
        let mut about = match (one.error(), one.game_tag()) {
            (Some(error), _) => format!("{CANNOT_READ}. {error}"),
            (None, Some(game)) => format!("{game} · {full}"),
            (None, None) => full,
        };
        let making = matches!(shown, Shown::Making).then_some(MAKING);
        for word in working.into_iter().chain(making) {
            about = format!("{about} · {word}");
        }
        widgets::name(&card, one.name());
        widgets::describe(ui, &card, &about);
        let mut above = rect;
        above.max.y = text.bottom();
        widgets::focus_outline_card(ui, &card, above, first);
        // The keyboard and a controller open the menu of a card with the
        // button that presses a control. A click of the mouse does nothing.
        let pressed = card.clicked() && card.interact_pointer_pos().is_none();
        // X on a controller asks for the menu of a control.
        let menu_of = self.ready.mods.menu_of;
        let mut event = menu::opens(ui, &card, menu_of)
            .or_else(|| pressed.then(|| MenuPlace::of(&card)))
            .map(CardEvent::Menu);
        if !hover.is_empty() {
            ui.interact(text, id.with("text"), egui::Sense::hover())
                .tip(hover);
        }

        let mut line = inner;
        line.min.y = line.max.y - theme::COMPACT;
        // A child has no say in where the page goes on below the cards.
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .scope_id(id.with("buttons"))
                .max_rect(line)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ui.spacing_mut().item_spacing.x = theme::CARD_BUTTONS;
        if let Some(from_button) = self.buttons(&mut ui, one) {
            event = Some(from_button);
        }
        event
    }

    /// The buttons of a card, which say the mod's name to a screen reader.
    fn buttons(&self, ui: &mut egui::Ui, one: &MyMod) -> Option<CardEvent> {
        let mut event = None;
        for (act, words, cannot) in self.ready.tools_of(one) {
            let button = ui.add_enabled_ui(cannot.is_none(), |ui| match act {
                Act::Pack => widgets::ghost_button(ui, words, None),
                _ => widgets::compact_button(ui, words),
            });
            let mut button = button.inner;
            widgets::describe(ui, &button, one.name());
            if let Some(why) = cannot {
                button = button.tip_disabled(why);
            }
            if button.clicked() {
                if button.has_focus() && self.ready.stops_its_control(act) {
                    ui.memory_mut(|m| m.request_focus(card_id(one)));
                }
                event = Some(CardEvent::Act(act));
            } else if let Some(place) = menu::opens(ui, &button, self.ready.mods.menu_of) {
                event = Some(CardEvent::Menu(place));
            }
        }
        event
    }

    /// The top of a card: the picture of the mod or a plain drawing, with the
    /// tag of the mod's game on it.
    fn picture(&self, ui: &egui::Ui, rect: egui::Rect, one: &MyMod, shown: &Shown) {
        let painter = ui.painter();
        painter.rect_filled(rect, TOP, theme::PICTURE);
        match shown {
            Shown::Picture(picture) => paint_picture(painter, rect, picture),
            Shown::None => {
                let drawing = Drawing::of(one.template.as_deref());
                drawing.paint(painter, rect.shrink2(egui::vec2(0.0, theme::SPACE_4)));
            }
            Shown::Making => {
                let (middle, words) = (rect.center(), MAKING);
                let left = middle.x - widgets::width(ui, words, Text::Label) / 2.0;
                widgets::paint_centred(ui, words, Text::Label, theme::INK_FAINT, left, middle.y);
            }
            Shown::Waiting => {}
        }
        painter.hline(
            rect.x_range(),
            rect.bottom() - theme::HAIRLINE / 2.0,
            egui::Stroke::new(theme::HAIRLINE, theme::LINE),
        );
        if let Some(game) = one.game_tag() {
            let left = rect.left() + theme::SPACE_2;
            let middle = rect.top() + theme::SPACE_2 + CHIP_MIDDLE;
            let (fill, ink) = (theme::SURFACE_RAISED, theme::INK_MUTED);
            widgets::paint_chip(ui, game, fill, ink, left, middle);
        }
    }

    /// Paints the name of the mod and the line about it in `rect`. Returns
    /// what the pointer shows on them, which is all that did not fit. `full`
    /// has every maker and every profile. `working` says what kjk does with
    /// the mod now.
    fn words(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        one: &MyMod,
        full: &str,
        working: Option<&str>,
    ) -> String {
        let (left, room) = (rect.left(), rect.width());
        let middle = rect.top() + theme::CARD_NAME / 2.0;
        let (_, cut) = widgets::paint_centred_within(
            ui,
            one.name(),
            Text::Body,
            theme::INK_BRIGHT,
            left,
            middle,
            room,
        );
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
        let middle = rect.top() + theme::CARD_NAME + theme::CARD_LINE / 2.0;
        widgets::paint_centred(ui, &line, Text::Label, color, left, middle);
        let name = cut.then_some(one.name());
        let lines: Vec<&str> = name.into_iter().chain(more).collect();
        lines.join("\n")
    }
}

/// The corners of the top of a card.
const TOP: egui::CornerRadius = egui::CornerRadius {
    nw: theme::RADIUS_LG,
    ne: theme::RADIUS_LG,
    sw: 0,
    se: 0,
};

/// Paints all of `picture` in the middle of `rect`. The colours of its left
/// and its right edge fill the rest.
fn paint_picture(painter: &egui::Painter, rect: egui::Rect, picture: &Loaded) {
    let whole = picture.texture.size_vec2();
    let fit = (rect.size() / whole).min_elem().min(1.0);
    let place = egui::Rect::from_center_size(rect.center(), whole * fit);
    let (left, right) = rect.split_left_right_at_fraction(0.5);
    let [left_edge, right_edge] = picture.edges;
    painter.rect_filled(left, egui::CornerRadius { ne: 0, ..TOP }, left_edge);
    painter.rect_filled(right, egui::CornerRadius { nw: 0, ..TOP }, right_edge);
    // Only a wide picture reaches the round corners of the card.
    let reaches = place.width() > rect.width() - 2.0 * f32::from(theme::RADIUS_LG);
    let corners = if reaches {
        TOP
    } else {
        egui::CornerRadius::ZERO
    };
    let all = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    let shape = egui::epaint::RectShape::filled(place, corners, egui::Color32::WHITE);
    painter.add(shape.with_texture(picture.texture.id(), all));
}

/// The words on a card while kjk makes the mod's picture.
const MAKING: &str = "Making a picture";

/// The line on the card of a folder that kjk cannot read.
const CANNOT_READ: &str = "kjk cannot read this mod";

/// How far the middle of a chip is below its top.
const CHIP_MIDDLE: f32 = 9.0;

/// `first` and `second` with a dot between them, on a line of a card that is
/// `room` wide. When both do not fit, each one keeps at least half of the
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
