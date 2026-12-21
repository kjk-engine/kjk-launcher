//! What the launcher shows about AI work on Mods (sections 9.4 and 9.5 of
//! the plan): the Activity button and panel, the banner about changes made
//! while the launcher was closed, and the banner of a plan that waits for
//! the player's approval.

use super::inspector::{pad, section_label, side_header};
use super::*;
use crate::activity::{self, UndoPlan};
use crate::service::view::{count, HistoryLine, Listing, Mode, Plan};
use crate::service::Query;
use serde_json::json;
use std::collections::BTreeSet;

/// How many changes the catch-up banner lists before "and N more".
const LISTED: usize = 3;

/// The question before an undo that takes back more than the player
/// asked for.
pub(super) struct UndoAsk {
    pub(super) title: String,
    pub(super) plan: UndoPlan,
    /// How many changes the player asked to take back.
    pub(super) asked: usize,
}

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
        let waiting = view.plans.iter().find(|plan| plan.waiting());
        let hover = match (waiting, names.first()) {
            (Some(plan), _) => format!("{} waits for your approval.", plan.actor),
            (None, Some(name)) => format!("{name} is connected."),
            (None, None) => "Open the recent changes and the AI access.".into(),
        };
        let dot = active.then_some(theme::AI);
        if widgets::ghost_button(ui, "Activity", dot)
            .on_hover_text(hover)
            .clicked()
        {
            self.toggle_activity();
        }
        // The dot goes out a minute after the last AI change.
        if active {
            ui.ctx()
                .request_repaint_after(Duration::from_secs(activity::RECENT));
        }
    }

    pub(super) fn toggle_activity(&mut self) {
        if self.mods.side == Some(inspector::Side::Activity) {
            self.close_side();
        } else {
            self.mods.side = Some(inspector::Side::Activity);
        }
    }

    /// The Activity panel: the AI access, Pause AI, Undo of the newest AI
    /// session and the recent changes of the shown profile.
    pub(super) fn activity_panel(&mut self, ui: &mut egui::Ui, listing: &Listing, back: bool) {
        if side_header(ui, "Activity", &listing.name, back) {
            self.close_side();
        }
        let view = self.service.view();
        let access = view.access.unwrap_or_default();
        let history: Vec<HistoryLine> = (view.history.iter())
            .filter(|line| line.touches(&listing.profile))
            .cloned()
            .collect();
        let next = activity::next_undo(&view.history);
        let session = activity::session_changes(&view.history);
        let reviewing = self.mods.reviewing.clone();
        let mut undo_line = false;
        let mut undo_session = false;
        egui::ScrollArea::vertical()
            .id_salt("activity")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                pad(ui, |ui| {
                    section_label(ui, "AI access");
                    let options: Vec<(Mode, &str)> =
                        Mode::ALL.iter().map(|mode| (*mode, mode.label())).collect();
                    if let Some(mode) = widgets::segmented(ui, Some(access.mode), &options) {
                        self.service.set_mode(mode);
                    }
                    ui.add_space(theme::SPACE_1);
                    widgets::muted(ui, access.mode.sentence());
                    ui.add_space(theme::SPACE_2);
                    let mut paused = access.paused;
                    if widgets::switch(ui, &mut paused, "Pause AI").changed() {
                        self.service.set_paused(paused);
                    }
                    if !session.is_empty() {
                        ui.add_space(theme::SPACE_2);
                        let words = format!("Undo {}", count(session.len(), "AI change"));
                        undo_session = widgets::compact_button(ui, &words)
                            .on_hover_text(format!(
                                "Takes back the changes of {}'s newest session in one new change.",
                                session[0].actor
                            ))
                            .clicked();
                    }
                    ui.add_space(theme::SPACE_3);
                    if history.is_empty() {
                        widgets::muted(ui, "Nobody changed this profile yet.");
                    }
                    for line in &history {
                        let marked = reviewing.contains(&line.rev);
                        let is_next = next == Some(line.rev);
                        undo_line |= log_row(ui, line, marked, is_next);
                    }
                });
            });
        if undo_line {
            self.edit_mods(
                crate::service::Edit::Commands(vec![json!({ "cmd": "undo" })]),
                Box::new(|_| {}),
            );
        }
        if undo_session {
            let revs: Vec<u64> = session.iter().map(|line| line.rev).collect();
            let title = format!("Undo {}", count(revs.len(), "AI change"));
            self.undo_revisions(&revs, title);
        }
    }

    /// Takes back the revisions `revs` in one new revision, by putting the
    /// profiles back as they were before the oldest of them. When later
    /// changes would go too, the launcher asks first and names them.
    pub(super) fn undo_revisions(&mut self, revs: &[u64], title: String) {
        let Some(plan) = activity::undo_plan(&self.service.view().history, revs) else {
            return;
        };
        if plan.later.is_empty() {
            self.restore(plan.restore_to);
        } else {
            self.mods.undo_ask = Some(UndoAsk {
                title,
                plan,
                asked: revs.len(),
            });
        }
    }

    fn restore(&mut self, rev: u64) {
        let command = json!({ "cmd": "restore", "rev": rev });
        self.service
            .edit(crate::service::Edit::Commands(vec![command]), |_| {});
    }

    /// The question before an undo that takes back other changes too.
    pub(super) fn undo_dialog(&mut self, ctx: &egui::Context) {
        let Some(ask) = &self.mods.undo_ask else {
            return;
        };
        let (mut undo, mut cancel) = (false, false);
        let title = ask.title.clone();
        let escape = dialogs::dialog(ctx, &title, |ui, first| {
            let words = format!(
                "kjk takes back changes by putting the profiles back as they were at revision {}. That also takes back {} that came after:",
                ask.plan.restore_to,
                count(ask.plan.later.len(), "other change")
            );
            ui.add(egui::Label::new(widgets::text(words, Text::Body, theme::INK)).wrap());
            ui.add_space(theme::SPACE_2);
            for line in ask.plan.later.iter().take(8) {
                log_line(ui, line, false);
            }
            if ask.plan.later.len() > 8 {
                widgets::muted(ui, format!("And {} more.", ask.plan.later.len() - 8));
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                let all = ask.asked + ask.plan.later.len();
                undo = dialogs::main_button(ui, &format!("Undo {}", count(all, "change")), first)
                    .clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.mods.undo_ask = None;
        } else if undo {
            if let Some(ask) = self.mods.undo_ask.take() {
                self.restore(ask.plan.restore_to);
            }
        }
    }

    /// The banner about changes made while the launcher was closed, in the
    /// alert bar's place: the changes, then Review, Undo and Dismiss.
    pub(super) fn catch_up_banner(&mut self, ui: &mut egui::Ui) {
        let sentence = mod_view::catch_up_sentence(&self.catch_up);
        let sentence = sentence.trim_end_matches('.').to_string();
        let mut lines: Vec<String> = (self.catch_up.iter().rev())
            .take(LISTED)
            .map(change_sentence)
            .collect();
        if self.catch_up.len() > LISTED {
            lines.push(format!("And {} more.", self.catch_up.len() - LISTED));
        }
        let n = self.catch_up.len();
        let (mut review, mut undo, mut dismiss) = (false, false, false);
        ai_box(ui, |ui| {
            banner_head(ui, &sentence);
            banner_body(ui, |ui| {
                for line in &lines {
                    ui.add(
                        egui::Label::new(widgets::text(line, Text::Label, theme::INK_MUTED)).wrap(),
                    );
                }
                buttons(ui, |ui| {
                    review = widgets::compact_button(ui, "Review").clicked();
                    undo = widgets::compact_button(ui, &format!("Undo {}", count(n, "change")))
                        .clicked();
                    dismiss = widgets::text_button(ui, "Dismiss").clicked();
                });
            });
        });
        if review {
            self.review_in_activity();
        } else if undo {
            self.undo_catch_up();
        } else if dismiss {
            self.review_changes();
        }
    }

    /// Opens the Activity panel with the changes made while the launcher
    /// was closed marked, and counts them as seen.
    pub(super) fn review_in_activity(&mut self) {
        self.mods.reviewing = self.catch_up.iter().map(|line| line.rev).collect();
        self.mods.side = Some(inspector::Side::Activity);
        self.review_changes();
    }

    /// Takes back the changes made while the launcher was closed.
    pub(super) fn undo_catch_up(&mut self) {
        let revs: Vec<u64> = self.catch_up.iter().map(|line| line.rev).collect();
        let title = format!("Undo {}", count(revs.len(), "change"));
        self.review_changes();
        self.undo_revisions(&revs, title);
    }

    /// The plan the approval banner shows for the shown profile: the one it
    /// shows already, as the service reports it now, or the oldest plan
    /// that waits.
    fn banner_plan(&mut self, listing: &Listing) -> Option<Plan> {
        let view = self.service.view();
        let approval = &mut self.mods.approval;
        if let Some(shown) = approval.shown.take() {
            let now = view.plans.iter().find(|p| p.plan_id == shown.plan_id);
            approval.shown = match now {
                // A waiting plan, and one that went out of date, stay.
                Some(plan)
                    if plan.waiting() || matches!(plan.status.as_str(), "stale" | "expired") =>
                {
                    Some(plan.clone())
                }
                // An approved or rejected plan goes.
                Some(_) => None,
                // A plan that the service forgot while it waited counts as
                // out of date.
                None if shown.waiting() => Some(Plan {
                    status: "stale".into(),
                    ..shown
                }),
                None => Some(shown),
            }
            .filter(|plan| !approval.dismissed.contains(&plan.plan_id));
        }
        if approval.shown.is_none() {
            approval.shown = (view.plans.iter())
                .filter(|plan| plan.waiting() && !approval.dismissed.contains(&plan.plan_id))
                .find(|plan| plan.profile.as_deref().is_none_or(|p| p == listing.profile))
                .cloned();
            approval.details = false;
            approval.problem = None;
        }
        approval.shown.clone()
    }

    /// Whether the approval banner has a plan to show.
    pub(super) fn has_plan(&mut self, listing: &Listing) -> bool {
        self.banner_plan(listing).is_some()
    }

    /// The banner of a plan that waits for the player, or of one that went
    /// out of date, in the alert bar's place.
    pub(super) fn approval_banner(&mut self, ui: &mut egui::Ui, listing: &Listing) {
        let Some(plan) = self.banner_plan(listing) else {
            return;
        };
        if let Some(answer) = self.service.take_answer(Query::Decide) {
            self.mods.approval.problem = answer.err().map(|refusal| refusal.message);
        }
        let deciding = self.service.asking(Query::Decide);
        let details = self.mods.approval.details;
        let problem = self.mods.approval.problem.clone();
        let title_of = |name: &str| {
            listing
                .find(name)
                .map_or(name.to_string(), |r| r.title().to_string())
        };
        let (mut approve, mut reject, mut dismiss, mut toggle) = (false, false, false, false);
        ai_box(ui, |ui| {
            if plan.waiting() {
                let title = activity::plan_title(&plan);
                bar_with_toggle(ui, &title, details, &mut toggle);
                banner_body(ui, |ui| {
                    let outcome = activity::plan_outcome(&plan, &listing.name);
                    ui.add(
                        egui::Label::new(widgets::text(outcome, Text::Label, theme::INK_MUTED))
                            .wrap(),
                    );
                    if details {
                        ui.add_space(theme::SPACE_1);
                        for command in plan.commands() {
                            let sentence = activity::command_sentence(&command, &title_of);
                            ui.label(widgets::text(sentence, Text::Label, theme::INK));
                            code_line(ui, &activity::command_text(&command));
                        }
                        let rev = format!(
                            "Expected revision {}. If the mod list changes before you approve, kjk cancels this plan.",
                            plan.expect_rev
                        );
                        ui.add(
                            egui::Label::new(widgets::text(rev, Text::Label, theme::INK_MUTED))
                                .wrap(),
                        );
                    }
                    if let Some(problem) = &problem {
                        ui.add(
                            egui::Label::new(widgets::text(problem, Text::Label, theme::ERROR))
                                .wrap(),
                        );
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
                        format!("The profile changed after {} made it.", plan.actor)
                    };
                    ui.add(
                        egui::Label::new(widgets::text(why, Text::Label, theme::INK_MUTED)).wrap(),
                    );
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

/// A change made while the launcher was closed as one sentence, such as
/// "Claude Code turned off k1cp."
fn change_sentence(line: &HistoryLine) -> String {
    let summary = line.summary().trim();
    let mut chars = summary.chars();
    let lowered: String = match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => "made a change.".into(),
    };
    format!("{} {lowered}", line.actor)
}

/// One row of the Activity log: the revision, the actor in the AI color
/// for an AI, and the summary. The change that the next undo takes back
/// has an Undo button. Returns true when the player pressed it.
fn log_row(ui: &mut egui::Ui, line: &HistoryLine, marked: bool, next: bool) -> bool {
    let mut undo = false;
    let fill = if marked {
        theme::AI_WASH
    } else {
        egui::Color32::TRANSPARENT
    };
    egui::Frame::new().fill(fill).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_2;
            let (rev, _) = ui.allocate_exact_size(egui::vec2(26.0, 18.0), egui::Sense::hover());
            ui.painter().text(
                rev.left_center(),
                egui::Align2::LEFT_CENTER,
                line.rev.to_string(),
                theme::font(Text::Mono),
                theme::INK_FAINT,
            );
            if next {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    undo = widgets::text_button(ui, "Undo")
                        .on_hover_text(
                            "The next undo takes back this change. Ctrl+Z does the same.",
                        )
                        .clicked();
                    who_and_what(ui, line);
                });
            } else {
                who_and_what(ui, line);
            }
        });
        ui.add_space(theme::SPACE_1);
        widgets::hairline(ui);
    });
    ui.add_space(3.0);
    undo
}

fn who_and_what(ui: &mut egui::Ui, line: &HistoryLine) {
    ui.with_layout(
        egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
        |ui| {
            ui.spacing_mut().item_spacing.x = theme::SPACE_1;
            let color = if line.ai { theme::AI } else { theme::INK_MUTED };
            ui.label(widgets::text(activity::actor_words(line), Text::Label, color).strong());
            ui.add(egui::Label::new(widgets::text(line.summary(), Text::Label, theme::INK)).wrap());
        },
    );
}

/// A history line without an Undo button, for the inspector's Details and
/// for the undo question.
pub(super) fn log_line(ui: &mut egui::Ui, line: &HistoryLine, marked: bool) {
    log_row(ui, line, marked, false);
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
