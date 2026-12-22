//! What the launcher shows about AI work on Mods (sections 9.4 and 9.5 of
//! the plan): the Activity button and panel, the banner about changes made
//! while the launcher was closed, and the banner of a plan that waits for
//! the player's approval.

use super::inspector::{pad, section_label, side_header};
use super::*;
use crate::activity;
use crate::service::view::{actor_name, count, HistoryLine, Listing, Mode, Plan};
use crate::service::Query;
use serde_json::json;
use std::collections::BTreeSet;

/// How many changes the catch-up banner lists before "and N more".
const LISTED: usize = 3;

/// The keys of undo, for the text at the pointer.
const UNDO_KEYS: &str = if cfg!(target_os = "macos") {
    "Cmd+Z"
} else {
    "Ctrl+Z"
};

/// The room for the Undo button at the end of a row.
const UNDO_ROOM: f32 = 40.0;

/// The approval banner's state.
#[derive(Default)]
pub(super) struct Approval {
    /// The plan the banner shows, kept after it went stale so that the
    /// player sees why it went away.
    pub(super) shown: Option<Plan>,
    pub(super) details: bool,
    /// Plans the player dismissed in this session.
    pub(super) dismissed: BTreeSet<String>,
    /// Why the service refused the player's answer.
    pub(super) problem: Option<String>,
}

impl Ready {
    /// The Activity button of the Mods header, with the AI dot while an AI
    /// is connected, waits for approval, or changed mods in the last
    /// minute.
    pub(super) fn activity_button(&mut self, ui: &mut egui::Ui) {
        let view = self.service.view();
        let now = chrono::Utc::now().timestamp().max(0) as u64;
        let active = activity::ai_active(view.live.as_ref(), &view.history, &view.plans, now);
        let names = activity::ai_names(view.live.as_ref());
        let shown = view.listing.as_ref().map(|l| l.profile.as_str());
        let elsewhere = activity::plans_elsewhere(&view.plans, shown).next();
        let here = (view.plans.iter())
            .find(|plan| plan.waiting() && Some(&plan.plan_id) != elsewhere.map(|p| &p.plan_id));
        let hover = match (here, elsewhere, names.first()) {
            (Some(plan), _, _) => {
                format!("{} waits for your approval.", actor_name(&plan.actor))
            }
            (None, Some(plan), _) => {
                let slug = plan.profile.as_deref().unwrap_or_default();
                format!(
                    "{} waits for your approval in the profile {}.",
                    actor_name(&plan.actor),
                    view.profile_in_words(slug)
                )
            }
            (None, None, Some(name)) => format!("{name} is connected."),
            (None, None, None) => "Open the recent changes and the AI access.".into(),
        };
        let dot = active.then_some(theme::AI);
        if widgets::ghost_button(ui, "Activity", dot)
            .on_hover_text(hover)
            .clicked()
        {
            let wide = ui.ctx().content_rect().width() >= theme::MODS_NARROW;
            let shown = self.mods.side == Some(inspector::Side::Activity);
            if shown && (wide || self.mods.side_over) {
                self.close_side();
            } else {
                self.show_side(inspector::Side::Activity);
            }
        }
        // The dot goes out a minute after the last AI change.
        if active {
            ui.ctx()
                .request_repaint_after(Duration::from_secs(activity::RECENT));
        }
    }

    /// The Activity panel: the AI access, Pause AI, Undo of the newest AI
    /// session and the recent changes of the shown profile.
    pub(super) fn activity_panel(&mut self, ui: &mut egui::Ui, listing: &Listing, back: bool) {
        if side_header(ui, "Activity", &listing.name, back) {
            self.close_side();
        }
        let can_undo = self.service.can_undo();
        let view = self.service.view();
        let access = view.access.unwrap_or_default();
        let next = activity::next_undo(&view.history);
        let session = activity::session_changes(&view.history, &listing.profile);
        let reviewing = match &self.mods.reviewing {
            Some((profile, revs)) if *profile == listing.profile => revs.as_slice(),
            _ => &[],
        };
        let mut mode = None;
        let mut paused = access.paused;
        let (mut undo_line, mut undo_session) = (false, false);
        egui::ScrollArea::vertical()
            .id_salt("activity")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                pad(ui, |ui| {
                    section_label(ui, "AI access");
                    let options: Vec<(Mode, &str)> =
                        Mode::ALL.iter().map(|mode| (*mode, mode.label())).collect();
                    mode = widgets::segmented(ui, Some(access.mode), &options);
                    ui.add_space(theme::SPACE_1);
                    widgets::muted(ui, access.mode.sentence());
                    ui.add_space(theme::SPACE_2);
                    widgets::switch(ui, &mut paused, "Pause AI");
                    if let Some(newest) = session.first() {
                        ui.add_space(theme::SPACE_2);
                        let words = format!("Undo {}", count(session.len(), "AI change"));
                        let button = ui
                            .add_enabled_ui(can_undo, |ui| widgets::compact_button(ui, &words))
                            .inner;
                        undo_session = button
                            .on_hover_text(format!(
                                "Takes back what {} changed in this profile in its newest session.",
                                actor_name(&newest.actor)
                            ))
                            .clicked();
                    }
                    ui.add_space(theme::SPACE_3);
                    let mut any = false;
                    for line in &view.history {
                        if !line.touches(&listing.profile) {
                            continue;
                        }
                        any = true;
                        let marked = reviewing.contains(&line.rev);
                        let undo = (next == Some(line.rev)).then_some(can_undo);
                        undo_line |= log_row(ui, line, marked, undo, &[]);
                    }
                    if !any {
                        widgets::muted(ui, "Nobody changed this profile yet.");
                    }
                });
            });
        if let Some(mode) = mode {
            self.service.set_mode(mode);
        }
        if paused != access.paused {
            self.service.set_paused(paused);
        }
        if undo_line {
            self.undo_newest();
        }
        if undo_session {
            let revs: Vec<u64> = session.iter().map(|line| line.rev).collect();
            let title = format!("Undo {}", count(revs.len(), "AI change"));
            self.undo_revisions(&revs, &title, Vec::new());
        }
    }

    /// The banner about changes made while the launcher was closed, in the
    /// alert bar's place: the changes, then Review, Undo and Dismiss.
    pub(super) fn catch_up_banner(&mut self, ui: &mut egui::Ui, listing: &Listing) {
        let here = self.catch_up_in(&listing.profile);
        let n = here.len();
        let sentence = mod_view::catch_up_sentence(&here);
        let sentence = sentence.trim_end_matches('.').to_string();
        let mut lines: Vec<String> = (here.iter().rev())
            .take(LISTED)
            .map(change_sentence)
            .collect();
        if n > LISTED {
            lines.push(format!("And {} more.", n - LISTED));
        }
        let can_undo = self.service.can_undo();
        let (mut review, mut undo, mut dismiss) = (false, false, false);
        ai_box(ui, |ui| {
            banner_head(ui, &sentence);
            banner_body(ui, |ui| {
                for line in &lines {
                    widgets::wrapped(ui, line, Text::Label, theme::INK_MUTED);
                }
                buttons(ui, |ui| {
                    review = widgets::compact_button(ui, "Review").clicked();
                    let words = format!("Undo {}", count(n, "change"));
                    undo = ui
                        .add_enabled_ui(can_undo, |ui| widgets::compact_button(ui, &words))
                        .inner
                        .clicked();
                    dismiss = widgets::text_button(ui, "Dismiss").clicked();
                });
            });
        });
        let profile = listing.profile.clone();
        if review {
            self.review_in_activity(profile);
        } else if undo {
            self.undo_catch_up(vec![profile]);
        } else if dismiss {
            self.mark_seen(&[profile]);
        }
    }

    /// The changes to `profile` from while the launcher was closed that the
    /// player has not reviewed.
    pub(super) fn catch_up_in(&self, profile: &str) -> Vec<HistoryLine> {
        (self.catch_up.iter())
            .filter(|line| line.touches(profile))
            .cloned()
            .collect()
    }

    /// Opens the Activity panel with the changes to `profile` from while the
    /// launcher was closed marked, and counts them as seen.
    pub(super) fn review_in_activity(&mut self, profile: String) {
        let revs: Vec<u64> = (self.catch_up_in(&profile).iter())
            .map(|line| line.rev)
            .collect();
        self.show_side(inspector::Side::Activity);
        self.mark_seen(std::slice::from_ref(&profile));
        self.mods.reviewing = Some((profile, revs));
    }

    /// Takes back the changes to `profiles` from while the launcher was
    /// closed. They count as seen once the undo goes, and not while the
    /// launcher still asks.
    pub(super) fn undo_catch_up(&mut self, profiles: Vec<String>) {
        let revs: Vec<u64> = (self.catch_up.iter())
            .filter(|line| profiles.iter().any(|profile| line.touches(profile)))
            .map(|line| line.rev)
            .collect();
        let title = format!("Undo {}", count(revs.len(), "change"));
        if !self.undo_revisions(&revs, &title, profiles.clone()) {
            self.mark_seen(&profiles);
            self.notice = Some(Notice::Info("These changes are taken back already.".into()));
        }
    }

    /// The plan that the approval banner shows over the profile `profile`.
    fn banner_plan(&mut self, profile: &str) -> Option<Plan> {
        let plans = &self.service.view().plans;
        let approval = &mut self.mods.approval;
        let plan =
            activity::banner_plan(plans, approval.shown.as_ref(), &approval.dismissed, profile);
        let id = |plan: &Option<Plan>| plan.as_ref().map(|plan| plan.plan_id.clone());
        if id(&plan) != id(&approval.shown) {
            approval.details = false;
            approval.problem = None;
        }
        approval.shown = plan.clone();
        plan
    }

    /// Takes the service's answer to Approve or Reject. The banner shows a
    /// refusal while it still shows the same plan.
    pub(super) fn approval_answer(&mut self) {
        if let Some(answer) = self.service.take_answer(Query::Decide) {
            self.mods.approval.problem = answer.err().map(|refusal| refusal.sentence());
        }
    }

    /// Whether the approval banner has a plan to show.
    pub(super) fn has_plan(&mut self, listing: &Listing) -> bool {
        self.banner_plan(&listing.profile).is_some()
    }

    /// The banner of a plan that waits for the player, or of one that went
    /// out of date, in the alert bar's place.
    pub(super) fn approval_banner(&mut self, ui: &mut egui::Ui, listing: &Listing) {
        let Some(plan) = self.banner_plan(&listing.profile) else {
            return;
        };
        let deciding = self.service.asking(Query::Decide);
        let details = self.mods.approval.details;
        let problem = self.mods.approval.problem.clone();
        let view = self.service.view();
        let profile = match &plan.profile {
            Some(slug) => view.profile_name(slug),
            None => Some(listing.name.as_str()),
        };
        let (mut approve, mut reject, mut dismiss, mut toggle) = (false, false, false, false);
        ai_box(ui, |ui| {
            if plan.waiting() {
                let title = activity::plan_title(&plan);
                bar_with_toggle(ui, &title, details, &mut toggle);
                banner_body(ui, |ui| {
                    let outcome = activity::plan_outcome(&plan, profile);
                    widgets::wrapped(ui, outcome, Text::Label, theme::INK_MUTED);
                    if details {
                        ui.add_space(theme::SPACE_1);
                        for command in plan.commands() {
                            let sentence = activity::command_sentence(&command, view);
                            widgets::wrapped(ui, sentence, Text::Label, theme::INK);
                            code_line(ui, &activity::command_text(&command));
                        }
                        let rule =
                            "If the mod list changes before you approve, kjk cancels this plan.";
                        widgets::wrapped(ui, rule, Text::Label, theme::INK_MUTED);
                    }
                    if let Some(problem) = &problem {
                        widgets::wrapped(ui, problem, Text::Label, theme::ERROR);
                    }
                    buttons(ui, |ui| {
                        ui.add_enabled_ui(!deciding, |ui| {
                            approve = widgets::ai_button(ui, "Approve").clicked();
                            reject = widgets::compact_button(ui, "Reject").clicked();
                        });
                    });
                });
            } else {
                let title = if plan.status == "expired" {
                    "This plan expired.".to_string()
                } else {
                    "This plan is out of date.".to_string()
                };
                banner_head(ui, &title);
                banner_body(ui, |ui| {
                    let why = if plan.status == "expired" {
                        "kjk cancels a plan 24 hours after the AI made it.".to_string()
                    } else {
                        format!(
                            "The profile changed after {} made it.",
                            actor_name(&plan.actor)
                        )
                    };
                    widgets::wrapped(ui, why, Text::Label, theme::INK_MUTED);
                    buttons(ui, |ui| {
                        dismiss = widgets::compact_button(ui, "Dismiss").clicked();
                    });
                });
            }
        });
        let approval = &mut self.mods.approval;
        if toggle {
            approval.details = !approval.details;
        }
        if dismiss {
            approval.dismissed.insert(plan.plan_id.clone());
            approval.shown = None;
        }
        for (pressed, op) in [(approve, "approve"), (reject, "reject")] {
            if pressed {
                approval.problem = None;
                self.service
                    .query(Query::Decide, json!({ "op": op, "plan_id": plan.plan_id }));
            }
        }
    }
}

/// A change as one sentence, such as `Claude Code turned off "Robes".`
fn change_sentence(line: &HistoryLine) -> String {
    format!("{} {}", actor_name(&line.actor), what(line))
}

/// What a change did, as the end of a sentence that starts with the actor.
fn what(line: &HistoryLine) -> String {
    let mut chars = line.summary().trim().chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => "made a change.".into(),
    }
}

/// One row of the Activity log, as high as its text: the revision, the
/// actor in the AI color for an AI, the summary, and the names of
/// `profiles` below it. With `undo`, the row has an Undo button, which the
/// player can press when `undo` is true. Returns true when the player
/// pressed it.
fn log_row(
    ui: &mut egui::Ui,
    line: &HistoryLine,
    marked: bool,
    undo: Option<bool>,
    profiles: &[String],
) -> bool {
    let mut pressed = false;
    let spacing = std::mem::take(&mut ui.spacing_mut().item_spacing.y);
    let wash = ui.painter().add(egui::Shape::Noop);
    let margin = egui::Margin::symmetric(0, theme::SPACE_2 as i8);
    let row = egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_2;
            let (rev, _) = ui.allocate_exact_size(egui::vec2(26.0, 18.0), egui::Sense::hover());
            widgets::paint_centred(
                ui,
                &line.rev.to_string(),
                Text::Mono,
                theme::INK_FAINT,
                rev.left(),
                rev.top() + widgets::x_middle(ui, Text::Label),
            );
            let end = if undo.is_some() {
                UNDO_ROOM + theme::SPACE_2
            } else {
                0.0
            };
            let room = egui::vec2((ui.available_width() - end).max(0.0), 0.0);
            ui.allocate_ui_with_layout(room, egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(room.x);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add(egui::Label::new(who_and_what(line)).wrap());
                if !profiles.is_empty() {
                    let word = if profiles.len() == 1 {
                        "Profile"
                    } else {
                        "Profiles"
                    };
                    let words = format!("{word}: {}", mod_view::and_list(profiles));
                    widgets::wrapped(ui, words, Text::Label, theme::INK_MUTED);
                }
            });
            if let Some(enabled) = undo {
                pressed = ui
                    .add_enabled_ui(enabled, |ui| widgets::text_button(ui, "Undo"))
                    .inner
                    .on_hover_text(format!(
                        "Takes back this change. {UNDO_KEYS} does the same."
                    ))
                    .clicked();
            }
        });
    });
    if marked {
        // The color reaches a little further to both sides than the text.
        let rect = row.response.rect.expand2(egui::vec2(theme::SPACE_2, 0.0));
        let fill = egui::Shape::rect_filled(rect, 0.0, theme::AI_WASH);
        ui.painter().set(wash, fill);
    }
    widgets::hairline(ui);
    ui.spacing_mut().item_spacing.y = spacing;
    pressed
}

/// The actor and the summary of a change, as one text.
fn who_and_what(line: &HistoryLine) -> egui::text::LayoutJob {
    let color = if line.ai { theme::AI } else { theme::INK_MUTED };
    let mut job = egui::text::LayoutJob::default();
    let who = format!("{} ", actor_name(&line.actor));
    for (words, color) in [(who.as_str(), color), (what(line).as_str(), theme::INK)] {
        let format = egui::TextFormat::simple(theme::font(Text::Label), color);
        job.append(words, 0.0, format);
    }
    job
}

/// A history line without an Undo button, for the inspector's Details and
/// for the undo question.
pub(super) fn log_line(ui: &mut egui::Ui, line: &HistoryLine, profiles: &[String]) {
    log_row(ui, line, false, None, profiles);
}

/// The AI banner's box: an `AI` outline at 34% and an `AI` fill at 12%.
fn ai_box(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: theme::SPACE_4 as i8,
            right: theme::SPACE_4 as i8,
            top: theme::SPACE_1 as i8,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Frame::new()
                .fill(theme::over_ground(theme::AI, 120))
                .stroke(egui::Stroke::new(
                    theme::HAIRLINE,
                    theme::over_ground(theme::AI, 340),
                ))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_MD))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing = egui::vec2(theme::SPACE_2, 0.0);
                    add(ui);
                });
        });
}

/// The banner's first line: an AI dot and its title.
fn banner_head(ui: &mut egui::Ui, title: &str) {
    let mut toggle = false;
    bar_line_with(ui, title, None, &mut toggle);
}

/// The banner's first line with `Details` or `Hide details` at its end.
fn bar_with_toggle(ui: &mut egui::Ui, title: &str, open: bool, toggle: &mut bool) {
    let words = if open { "Hide details" } else { "Details" };
    bar_line_with(ui, title, Some(words), toggle);
}

fn bar_line_with(ui: &mut egui::Ui, title: &str, end: Option<&str>, toggle: &mut bool) {
    let size = egui::vec2(
        ui.available_width(),
        theme::ALERT_BAR - 2.0 * theme::HAIRLINE,
    );
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(theme::SPACE_3, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
        |ui| {
            widgets::dot(ui, theme::AI);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(end) = end {
                    *toggle = widgets::text_button(ui, end).clicked();
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(
                        egui::Label::new(widgets::text(title, Text::Body, theme::INK_BRIGHT))
                            .truncate(),
                    );
                });
            });
        },
    );
}

/// The banner's text below its first line: 28 pixels in from the left, as
/// the alert card's.
fn banner_body(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 28,
            right: theme::SPACE_3 as i8,
            top: 2,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = theme::SPACE_1;
            add(ui);
        });
}

/// A row of buttons, 10 pixels below the text above it.
fn buttons(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_2;
        add(ui);
    });
}

/// A command in the mono style on the ground color.
fn code_line(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(theme::GROUND)
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SM))
        .inner_margin(egui::Margin::symmetric(theme::SPACE_1 as i8, 1))
        .show(ui, |ui| {
            ui.add(egui::Label::new(widgets::text(text, Text::Mono, theme::INK_MUTED)).truncate());
        });
}
