//! Deterministic scripted controller emulator (`KJK_LAUNCHER_PAD`).
//!
//! Feeds synthetic `RawEvent`s through the exact same `PadState` state
//! machine as real hardware using a deterministic 16 ms virtual frame clock,
//! so automated tests and screenshot runs exercise deadzones, hold-to-repeat,
//! right-stick scrolling, modality switching, and controller glyphs without
//! wall-clock flakiness.

use super::{PadAction, PadKind, PadState, RawAxis, RawButton, RawEvent};

/// Virtual frame step in milliseconds (~60 Hz).
pub const FRAME_MS: u64 = 16;

/// One scripted controller step in `KJK_LAUNCHER_PAD`.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Press a button for one frame and release on the next frame.
    Tap(RawButton),
    /// Hold a button for `frames` frames (exercises hold-to-repeat on D-pad).
    Hold(RawButton, u32),
    /// Deflect the left stick in a direction (`x`, `y`) for `frames` frames.
    LeftStick { x: f32, y: f32, frames: u32 },
    /// Deflect the right stick vertically (`y`: positive up, negative down)
    /// for `frames` frames.
    RightStick { y: f32, frames: u32 },
    /// Wait `frames` frames without changing inputs.
    Wait(u32),
}

/// Deterministic controller script player tied to `Shot`'s frame counter.
pub struct PadScript {
    pub kind: PadKind,
    steps: Vec<Step>,
    state: PadState,
    now_ms: u64,
    connected: bool,
    /// Active multi-frame step: `(step_index, remaining_frames_after_start)`.
    active: Option<(usize, u32)>,
    next_step: usize,
    /// Number of completed top-level steps (used by `Shot` for numbered captures).
    completed: usize,
    /// Frames remaining in the settle pause after completing a step.
    settle: u32,
}

impl PadScript {
    /// Parses `KJK_LAUNCHER_PAD` (and optional `KJK_LAUNCHER_PAD_KIND`) from
    /// the environment. Returns `None` when `KJK_LAUNCHER_PAD` is unset or
    /// empty.
    pub fn from_env() -> Option<Self> {
        let raw = std::env::var("KJK_LAUNCHER_PAD").ok()?;
        let steps = parse(&raw);
        if steps.is_empty() {
            return None;
        }
        let kind = std::env::var("KJK_LAUNCHER_PAD_KIND")
            .ok()
            .and_then(|s| PadKind::from_name(&s))
            .unwrap_or_else(|| {
                if crate::couch::on_steam_deck() || crate::couch::in_gamescope() {
                    PadKind::Deck
                } else {
                    PadKind::Xbox
                }
            });
        Some(Self::new(kind, steps))
    }

    pub fn new(kind: PadKind, steps: Vec<Step>) -> Self {
        Self {
            kind,
            steps,
            state: PadState::new(kind),
            now_ms: 0,
            connected: false,
            active: None,
            next_step: 0,
            completed: 0,
            settle: 0,
        }
    }

    /// Total steps in the script.
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// Whether every scripted step and its settle frames have finished.
    pub fn finished(&self) -> bool {
        self.active.is_none() && self.next_step >= self.steps.len() && self.settle == 0
    }

    /// Advances the virtual clock by one frame (16 ms), returning any
    /// `PadAction`s emitted, the current right-stick scroll velocity (pt/s),
    /// and `Some(step_number)` (1-based) on the frame right after a step
    /// settles so `Shot` can capture `<stem>-NN.png`.
    pub fn advance(&mut self) -> (Vec<PadAction>, f32, Option<usize>) {
        self.now_ms += FRAME_MS;
        let mut actions = Vec::new();
        let mut shot_step = None;

        if !self.connected {
            self.connected = true;
            actions.extend(self.state.step(
                self.now_ms,
                RawEvent::Connected {
                    kind: self.kind,
                    name: format!("Emulated {}", self.kind.display_name()),
                },
            ));
        }

        if let Some((idx, remaining)) = self.active {
            if remaining == 0 {
                // Release the active input.
                self.release_step(&self.steps[idx].clone(), &mut actions);
                self.active = None;
                self.completed += 1;
                self.settle = 9;
            } else {
                self.active = Some((idx, remaining - 1));
            }
        } else if self.settle > 0 {
            self.settle -= 1;
            // Capture mid-settle so the next step never starts while an async
            // GPU screenshot readback is still pending.
            if self.settle == 4 {
                shot_step = Some(self.completed);
            }
        } else if self.next_step < self.steps.len() {
            let idx = self.next_step;
            self.next_step += 1;
            let step = self.steps[idx].clone();
            let hold = self.start_step(&step, &mut actions);
            self.active = Some((idx, hold));
        }

        let (tick_actions, scroll_vel) = self.state.tick(self.now_ms);
        actions.extend(tick_actions);
        (actions, scroll_vel, shot_step)
    }

    fn start_step(&mut self, step: &Step, out: &mut Vec<PadAction>) -> u32 {
        match *step {
            Step::Tap(button) => {
                out.extend(self.state.step(
                    self.now_ms,
                    RawEvent::Button {
                        button,
                        pressed: true,
                    },
                ));
                1
            }
            Step::Hold(button, frames) => {
                out.extend(self.state.step(
                    self.now_ms,
                    RawEvent::Button {
                        button,
                        pressed: true,
                    },
                ));
                frames.max(1)
            }
            Step::LeftStick { x, y, frames } => {
                if x != 0.0 {
                    out.extend(self.state.step(
                        self.now_ms,
                        RawEvent::Axis {
                            axis: RawAxis::LeftStickX,
                            value: x,
                        },
                    ));
                }
                if y != 0.0 {
                    out.extend(self.state.step(
                        self.now_ms,
                        RawEvent::Axis {
                            axis: RawAxis::LeftStickY,
                            value: y,
                        },
                    ));
                }
                frames.max(1)
            }
            Step::RightStick { y, frames } => {
                out.extend(self.state.step(
                    self.now_ms,
                    RawEvent::Axis {
                        axis: RawAxis::RightStickY,
                        value: y,
                    },
                ));
                frames.max(1)
            }
            Step::Wait(frames) => frames.max(1),
        }
    }

    fn release_step(&mut self, step: &Step, out: &mut Vec<PadAction>) {
        match *step {
            Step::Tap(button) | Step::Hold(button, _) => {
                out.extend(self.state.step(
                    self.now_ms,
                    RawEvent::Button {
                        button,
                        pressed: false,
                    },
                ));
            }
            Step::LeftStick { .. } => {
                out.extend(self.state.step(
                    self.now_ms,
                    RawEvent::Axis {
                        axis: RawAxis::LeftStickX,
                        value: 0.0,
                    },
                ));
                out.extend(self.state.step(
                    self.now_ms,
                    RawEvent::Axis {
                        axis: RawAxis::LeftStickY,
                        value: 0.0,
                    },
                ));
            }
            Step::RightStick { .. } => {
                out.extend(self.state.step(
                    self.now_ms,
                    RawEvent::Axis {
                        axis: RawAxis::RightStickY,
                        value: 0.0,
                    },
                ));
            }
            Step::Wait(_) => {}
        }
    }
}

/// Parses whitespace-separated tokens into controller steps:
/// - Buttons: `a`, `b`, `x`, `y`, `lb` (`l1`), `rb` (`r1`), `up`, `down`,
///   `left`, `right`
/// - Left stick: `ls_up`, `ls_down`, `ls_left`, `ls_right` (optional `:N` frames)
/// - Right stick scroll: `rs_down`, `rs_up` (optional `:N` frames, default 18)
/// - Holds: `hold:<button>:<frames>` (e.g. `hold:down:35`)
/// - Waits: `wait:<frames>`
pub fn parse(text: &str) -> Vec<Step> {
    text.split_whitespace().filter_map(parse_token).collect()
}

fn parse_token(raw: &str) -> Option<Step> {
    let lower = raw.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("hold:") {
        let (btn, frames) = rest.split_once(':')?;
        return Some(Step::Hold(parse_button(btn)?, frames.parse().ok()?));
    }
    if let Some(rest) = lower.strip_prefix("wait:") {
        return Some(Step::Wait(rest.parse().ok()?));
    }
    if let Some((name, frames)) = split_frames(&lower) {
        let count = frames.unwrap_or(18);
        return match name {
            "rs_down" => Some(Step::RightStick {
                y: -0.9,
                frames: count,
            }),
            "rs_up" => Some(Step::RightStick {
                y: 0.9,
                frames: count,
            }),
            "ls_up" => Some(Step::LeftStick {
                x: 0.0,
                y: 0.9,
                frames: frames.unwrap_or(2),
            }),
            "ls_down" => Some(Step::LeftStick {
                x: 0.0,
                y: -0.9,
                frames: frames.unwrap_or(2),
            }),
            "ls_left" => Some(Step::LeftStick {
                x: -0.9,
                y: 0.0,
                frames: frames.unwrap_or(2),
            }),
            "ls_right" => Some(Step::LeftStick {
                x: 0.9,
                y: 0.0,
                frames: frames.unwrap_or(2),
            }),
            _ => None,
        };
    }
    parse_button(&lower).map(Step::Tap)
}

fn split_frames(token: &str) -> Option<(&str, Option<u32>)> {
    let (name, count) = match token.split_once(':') {
        Some((n, f)) => (n, Some(f.parse().ok()?)),
        None => (token, None),
    };
    matches!(
        name,
        "rs_down" | "rs_up" | "ls_up" | "ls_down" | "ls_left" | "ls_right"
    )
    .then_some((name, count))
}

fn parse_button(name: &str) -> Option<RawButton> {
    match name {
        "a" | "south" | "cross" => Some(RawButton::South),
        "b" | "east" | "circle" => Some(RawButton::East),
        "x" | "west" | "square" => Some(RawButton::West),
        "y" | "north" | "triangle" => Some(RawButton::North),
        "lb" | "l1" | "l" => Some(RawButton::LeftShoulder),
        "rb" | "r1" | "r" => Some(RawButton::RightShoulder),
        "up" | "dpup" => Some(RawButton::DPadUp),
        "down" | "dpdown" => Some(RawButton::DPadDown),
        "left" | "dpleft" => Some(RawButton::DPadLeft),
        "right" | "dpright" => Some(RawButton::DPadRight),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::NavDir;

    #[test]
    fn parses_script_tokens() {
        let steps = parse("rb down a hold:down:30 ls_right rs_down:12 wait:4 b");
        assert_eq!(steps.len(), 8);
        assert_eq!(steps[0], Step::Tap(RawButton::RightShoulder));
        assert_eq!(steps[3], Step::Hold(RawButton::DPadDown, 30));
        assert_eq!(
            steps[4],
            Step::LeftStick {
                x: 0.9,
                y: 0.0,
                frames: 2
            }
        );
        assert_eq!(
            steps[5],
            Step::RightStick {
                y: -0.9,
                frames: 12
            }
        );
        assert_eq!(steps[6], Step::Wait(4));
    }

    #[test]
    fn script_drives_hold_repeat_and_scroll_deterministically() {
        let mut script = PadScript::new(PadKind::Deck, parse("rb hold:down:35 rs_down:10 a"));
        let mut emitted = Vec::new();
        let mut scrolled_frames = 0;
        let mut shots = Vec::new();
        for _ in 0..200 {
            let (actions, scroll, shot) = script.advance();
            emitted.extend(actions);
            if scroll > 10.0 {
                scrolled_frames += 1;
            }
            if let Some(n) = shot {
                shots.push(n);
            }
            if script.finished() {
                break;
            }
        }
        assert!(script.finished());
        assert_eq!(shots, vec![1, 2, 3, 4]);
        assert!(emitted.contains(&PadAction::NextTab));
        let downs = emitted
            .iter()
            .filter(|a| **a == PadAction::Move(NavDir::Down))
            .count();
        // 35 frames * 16ms = 560ms -> initial press + >= 2 repeats (360ms + 105ms).
        assert!(downs >= 3, "expected repeats, got {downs}");
        assert!(scrolled_frames >= 8, "scrolled_frames={scrolled_frames}");
        assert_eq!(emitted.last(), Some(&PadAction::Confirm));
    }
}
