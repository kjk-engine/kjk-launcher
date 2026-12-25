//! Native controller input: hardware polling via patched `gilrs` on a
//! dedicated background thread, a deterministic `PadState` machine for
//! deadzones, hold-to-repeat and right-stick scrolling, and a scripted
//! controller emulator (`emulate`) for automated verification.

pub mod emulate;
pub mod linux;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Left-stick deflection that starts a directional move, and the lower
/// release threshold (hysteresis) that prevents bounce near the edge.
const STICK_PRESS: f32 = 0.45;
const STICK_RELEASE: f32 = 0.28;

/// Hold-to-repeat timing in milliseconds for D-pad and left stick.
const REPEAT_INITIAL_MS: u64 = 360;
const REPEAT_INTERVAL_MS: u64 = 105;

/// Right-stick scroll deadzone and peak speed (points per second).
const SCROLL_DEADZONE: f32 = 0.20;
const SCROLL_MAX_SPEED: f32 = 760.0;

/// Drop buffered hardware events older than this (e.g. after a blocking
/// call or while hidden on Wayland).
pub const STALE_EVENT_AGE: Duration = Duration::from_millis(250);

/// Which controller glyph family to show on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PadKind {
    #[default]
    Xbox,
    PlayStation,
    Nintendo,
    Deck,
}

impl PadKind {
    /// Identifies the pad family from USB vendor/product IDs, Steam Deck
    /// hardware detection, and optional `SteamVirtualGamepadInfo`.
    pub fn from_ids(
        vendor: Option<u16>,
        product: Option<u16>,
        on_deck: bool,
        virtual_hint: Option<PadKind>,
    ) -> Self {
        match (vendor, product) {
            // Steam Virtual Gamepad: prefer Steam's own virtual-pad hint so
            // a DualSense / Switch Pro routed through Steam Input keeps its
            // real glyphs, else Deck glyphs on a Steam Deck.
            (Some(0x28de), Some(0x11ff)) => {
                if let Some(hint) = virtual_hint {
                    hint
                } else if on_deck {
                    PadKind::Deck
                } else {
                    PadKind::Xbox
                }
            }
            (Some(0x054c), _) => PadKind::PlayStation,
            (Some(0x057e), _) => PadKind::Nintendo,
            (Some(0x28de), Some(0x1205)) => PadKind::Deck,
            (Some(0x28de), _) if on_deck => PadKind::Deck,
            _ => PadKind::Xbox,
        }
    }

    /// Parses a glyph family name (for `KJK_LAUNCHER_PAD_KIND`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "xbox" => Some(PadKind::Xbox),
            "playstation" | "ps" | "ps4" | "ps5" | "dualsense" => Some(PadKind::PlayStation),
            "nintendo" | "switch" => Some(PadKind::Nintendo),
            "deck" | "steamdeck" | "steam_deck" => Some(PadKind::Deck),
            _ => None,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            PadKind::Xbox => "Xbox controller",
            PadKind::PlayStation => "PlayStation controller",
            PadKind::Nintendo => "Nintendo controller",
            PadKind::Deck => "Steam Deck",
        }
    }
}

/// Four-way navigation direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDir {
    Up,
    Down,
    Left,
    Right,
}

/// High-level launcher action produced by a controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadAction {
    Move(NavDir),
    Confirm,
    Back,
    PrevTab,
    NextTab,
    /// Y: the version menu on Play, and turning the selected mods on or off
    /// on Mods.
    ActionY,
    Keyboard,
}

/// Normalized gamepad buttons read by `PadState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawButton {
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
}

/// Normalized gamepad axes read by `PadState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawAxis {
    LeftStickX,
    LeftStickY,
    RightStickY,
}

/// Normalized hardware or emulated gamepad event.
#[derive(Clone, Debug, PartialEq)]
pub enum RawEvent {
    Connected { kind: PadKind, name: String },
    Disconnected,
    Button { button: RawButton, pressed: bool },
    Axis { axis: RawAxis, value: f32 },
}

/// Pure, deterministic controller state machine driven by an explicit
/// millisecond clock (`now_ms`). Shared verbatim by real hardware and the
/// scripted emulator.
pub struct PadState {
    pub kind: PadKind,
    pub connected_name: Option<String>,
    dpad_up: bool,
    dpad_down: bool,
    dpad_left: bool,
    dpad_right: bool,
    left_x: f32,
    left_y: f32,
    right_y: f32,
    stick_dir: Option<NavDir>,
    held_dir: Option<NavDir>,
    next_repeat_ms: Option<u64>,
}

impl PadState {
    pub fn new(kind: PadKind) -> Self {
        Self {
            kind,
            connected_name: None,
            dpad_up: false,
            dpad_down: false,
            dpad_left: false,
            dpad_right: false,
            left_x: 0.0,
            left_y: 0.0,
            right_y: 0.0,
            stick_dir: None,
            held_dir: None,
            next_repeat_ms: None,
        }
    }

    /// Processes one `RawEvent` at `now_ms`, returning any discrete actions
    /// triggered immediately.
    pub fn step(&mut self, now_ms: u64, event: RawEvent) -> Vec<PadAction> {
        let mut actions = Vec::new();
        match event {
            RawEvent::Connected { kind, name } => {
                self.kind = kind;
                self.connected_name = Some(name);
            }
            RawEvent::Disconnected => {
                self.reset_held();
            }
            RawEvent::Button { button, pressed } => match button {
                RawButton::DPadUp => {
                    self.dpad_up = pressed;
                    self.update_direction(now_ms, &mut actions);
                }
                RawButton::DPadDown => {
                    self.dpad_down = pressed;
                    self.update_direction(now_ms, &mut actions);
                }
                RawButton::DPadLeft => {
                    self.dpad_left = pressed;
                    self.update_direction(now_ms, &mut actions);
                }
                RawButton::DPadRight => {
                    self.dpad_right = pressed;
                    self.update_direction(now_ms, &mut actions);
                }
                RawButton::South if pressed => actions.push(PadAction::Confirm),
                RawButton::East if pressed => actions.push(PadAction::Back),
                RawButton::West if pressed => actions.push(PadAction::Keyboard),
                RawButton::North if pressed => actions.push(PadAction::ActionY),
                RawButton::LeftShoulder if pressed => actions.push(PadAction::PrevTab),
                RawButton::RightShoulder if pressed => actions.push(PadAction::NextTab),
                _ => {}
            },
            RawEvent::Axis { axis, value } => match axis {
                RawAxis::LeftStickX => {
                    self.left_x = value;
                    self.update_stick_dir();
                    self.update_direction(now_ms, &mut actions);
                }
                RawAxis::LeftStickY => {
                    self.left_y = value;
                    self.update_stick_dir();
                    self.update_direction(now_ms, &mut actions);
                }
                RawAxis::RightStickY => {
                    self.right_y = value;
                }
            },
        }
        actions
    }

    /// Advances hold-to-repeat timers to `now_ms` and returns `(repeat_actions,
    /// right_stick_scroll_velocity_pts_per_sec)`. Positive velocity scrolls
    /// down (stick pulled down), negative scrolls up (stick pushed up).
    pub fn tick(&mut self, now_ms: u64) -> (Vec<PadAction>, f32) {
        let mut actions = Vec::new();
        if let (Some(dir), Some(due)) = (self.held_dir, self.next_repeat_ms) {
            if now_ms >= due {
                actions.push(PadAction::Move(dir));
                self.next_repeat_ms = Some(now_ms + REPEAT_INTERVAL_MS);
            }
        }
        (actions, self.scroll_velocity())
    }

    /// Current right-stick scroll velocity in points per second.
    /// Stick pushed down (`right_y < 0`) yields positive scroll offset delta.
    pub fn scroll_velocity(&self) -> f32 {
        let mag = self.right_y.abs();
        if mag <= SCROLL_DEADZONE {
            return 0.0;
        }
        let norm = ((mag - SCROLL_DEADZONE) / (1.0 - SCROLL_DEADZONE)).clamp(0.0, 1.0);
        let speed = norm.powf(1.6) * SCROLL_MAX_SPEED;
        if self.right_y < 0.0 {
            speed
        } else {
            -speed
        }
    }

    /// Time until the next repeat tick, if a direction is held.
    pub fn until_next_repeat(&self, now_ms: u64) -> Option<Duration> {
        let due = self.next_repeat_ms?;
        Some(Duration::from_millis(due.saturating_sub(now_ms)))
    }

    /// Clears all held buttons and sticks (called on focus loss or disconnect).
    pub fn reset_held(&mut self) {
        self.dpad_up = false;
        self.dpad_down = false;
        self.dpad_left = false;
        self.dpad_right = false;
        self.left_x = 0.0;
        self.left_y = 0.0;
        self.right_y = 0.0;
        self.stick_dir = None;
        self.held_dir = None;
        self.next_repeat_ms = None;
    }

    fn update_stick_dir(&mut self) {
        let (ax, ay) = (self.left_x.abs(), self.left_y.abs());
        let strongest = ax.max(ay);
        let threshold = if self.stick_dir.is_some() {
            STICK_RELEASE
        } else {
            STICK_PRESS
        };
        if strongest < threshold {
            self.stick_dir = None;
            return;
        }
        self.stick_dir = Some(if ay >= ax {
            if self.left_y > 0.0 {
                NavDir::Up
            } else {
                NavDir::Down
            }
        } else if self.left_x > 0.0 {
            NavDir::Right
        } else {
            NavDir::Left
        });
    }

    fn current_dir(&self) -> Option<NavDir> {
        // D-pad takes priority over the analog stick.
        if self.dpad_up && !self.dpad_down {
            Some(NavDir::Up)
        } else if self.dpad_down && !self.dpad_up {
            Some(NavDir::Down)
        } else if self.dpad_left && !self.dpad_right {
            Some(NavDir::Left)
        } else if self.dpad_right && !self.dpad_left {
            Some(NavDir::Right)
        } else {
            self.stick_dir
        }
    }

    fn update_direction(&mut self, now_ms: u64, out: &mut Vec<PadAction>) {
        let next = self.current_dir();
        if next != self.held_dir {
            self.held_dir = next;
            if let Some(dir) = next {
                out.push(PadAction::Move(dir));
                self.next_repeat_ms = Some(now_ms + REPEAT_INITIAL_MS);
            } else {
                self.next_repeat_ms = None;
            }
        }
    }
}

/// One message delivered from the hardware poller thread to the UI thread.
#[derive(Clone, Debug)]
pub enum PollerMsg {
    Action {
        at: Instant,
        kind: PadKind,
        action: PadAction,
    },
    Scroll {
        at: Instant,
        kind: PadKind,
        velocity: f32,
    },
    DeviceStatus {
        connected: Option<(PadKind, String)>,
    },
}

/// Hardware gamepad poller running on its own thread. Owns `gilrs::Gilrs`
/// exclusively and drops it completely when `stop()` is called (for example
/// before spawning `kjk` under Steam).
pub struct PadPoller {
    rx: mpsc::Receiver<PollerMsg>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl PadPoller {
    /// Starts the hardware gamepad thread and wakes `ctx` immediately on
    /// any controller event.
    pub fn start(ctx: eframe::egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let handle = thread::Builder::new()
            .name("kjk-launcher-pad".into())
            .spawn(move || run_poller(tx, stop_flag, ctx))
            .ok();
        Self { rx, stop, handle }
    }

    /// Drains all pending messages from the poller thread without blocking.
    pub fn poll(&self) -> Vec<PollerMsg> {
        let mut out = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            out.push(msg);
        }
        out
    }

    /// Stops the poller thread and waits for `gilrs::Gilrs` to be dropped
    /// completely.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PadPoller {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_poller(tx: mpsc::Sender<PollerMsg>, stop: Arc<AtomicBool>, ctx: eframe::egui::Context) {
    let mut gilrs = match gilrs::GilrsBuilder::new()
        .with_force_feedback(false)
        .add_env_mappings(true)
        .build()
    {
        Ok(g) => g,
        Err(err) => {
            crate::log::line(format!("gamepad init skipped: {err}"));
            return;
        }
    };

    let on_deck = crate::couch::on_steam_deck();
    let default_kind = if on_deck {
        PadKind::Deck
    } else {
        PadKind::Xbox
    };
    let mut state = PadState::new(default_kind);
    let epoch = Instant::now();

    // Report any already-connected gamepad right away.
    if let Some((slot, (_id, gp))) = gilrs
        .gamepads()
        .enumerate()
        .find(|(_, (_, g))| g.is_connected())
    {
        let kind = pad_kind_of(&gp, on_deck, slot);
        let name = gp.name().to_string();
        state.kind = kind;
        state.connected_name = Some(name.clone());
        crate::log::line(format!(
            "gamepad connected: {name} ({kind:?}, vid={:?}, pid={:?})",
            gp.vendor_id(),
            gp.product_id()
        ));
        let _ = tx.send(PollerMsg::DeviceStatus {
            connected: Some((kind, name)),
        });
        ctx.request_repaint();
    }

    let mut last_scroll_vel = 0.0_f32;
    let mut last_scroll_sent = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        let now_ms = epoch.elapsed().as_millis() as u64;
        let wait = if last_scroll_vel.abs() > 1.0 {
            Duration::from_millis(16)
        } else if let Some(repeat) = state.until_next_repeat(now_ms) {
            repeat.min(Duration::from_millis(40))
        } else {
            Duration::from_millis(40)
        };

        let first = gilrs.next_event_blocking(Some(wait));
        if stop.load(Ordering::Relaxed) {
            break;
        }

        let mut woke = false;
        let mut next = first;
        while let Some(ev) = next {
            let now = Instant::now();
            let now_ms = epoch.elapsed().as_millis() as u64;
            let gp = gilrs.gamepad(ev.id);
            let slot = usize::from(ev.id);
            let kind = pad_kind_of(&gp, on_deck, slot);
            if let Some(raw) = translate_gilrs(&ev.event, kind, gp.name()) {
                if matches!(raw, RawEvent::Connected { .. }) {
                    crate::log::line(format!(
                        "gamepad connected: {} ({kind:?}, vid={:?}, pid={:?})",
                        gp.name(),
                        gp.vendor_id(),
                        gp.product_id()
                    ));
                    let _ = tx.send(PollerMsg::DeviceStatus {
                        connected: Some((kind, gp.name().to_string())),
                    });
                    woke = true;
                } else if matches!(raw, RawEvent::Disconnected) {
                    crate::log::line(format!("gamepad disconnected: {}", gp.name()));
                    let remaining = gilrs
                        .gamepads()
                        .enumerate()
                        .find(|(_, (id, g))| *id != ev.id && g.is_connected())
                        .map(|(s, (_, g))| (pad_kind_of(&g, on_deck, s), g.name().to_string()));
                    let _ = tx.send(PollerMsg::DeviceStatus {
                        connected: remaining,
                    });
                    woke = true;
                } else {
                    state.kind = kind;
                }
                for action in state.step(now_ms, raw) {
                    let _ = tx.send(PollerMsg::Action {
                        at: now,
                        kind: state.kind,
                        action,
                    });
                    woke = true;
                }
            }
            next = gilrs.next_event();
        }

        let now = Instant::now();
        let now_ms = epoch.elapsed().as_millis() as u64;
        let (repeat_actions, scroll_vel) = state.tick(now_ms);
        for action in repeat_actions {
            let _ = tx.send(PollerMsg::Action {
                at: now,
                kind: state.kind,
                action,
            });
            woke = true;
        }

        let scroll_active = scroll_vel.abs() > 1.0;
        let scroll_changed = (scroll_vel - last_scroll_vel).abs() > 2.0;
        if (scroll_active && last_scroll_sent.elapsed() >= Duration::from_millis(16))
            || (!scroll_active && last_scroll_vel.abs() > 1.0)
            || scroll_changed
        {
            let _ = tx.send(PollerMsg::Scroll {
                at: now,
                kind: state.kind,
                velocity: scroll_vel,
            });
            last_scroll_vel = scroll_vel;
            last_scroll_sent = now;
            woke = true;
        }

        if woke {
            ctx.request_repaint();
        }
    }
}

fn pad_kind_of(gp: &gilrs::Gamepad<'_>, on_deck: bool, slot: usize) -> PadKind {
    let virtual_hint = if gp.vendor_id() == Some(0x28de) && gp.product_id() == Some(0x11ff) {
        crate::couch::steam_virtual_gamepad_kind(slot)
    } else {
        None
    };
    PadKind::from_ids(gp.vendor_id(), gp.product_id(), on_deck, virtual_hint)
}

fn translate_gilrs(event: &gilrs::EventType, kind: PadKind, name: &str) -> Option<RawEvent> {
    use gilrs::{Axis, EventType};
    match *event {
        EventType::Connected => Some(RawEvent::Connected {
            kind,
            name: name.to_string(),
        }),
        EventType::Disconnected => Some(RawEvent::Disconnected),
        EventType::ButtonPressed(b, _) => map_button(b).map(|button| RawEvent::Button {
            button,
            pressed: true,
        }),
        EventType::ButtonReleased(b, _) => map_button(b).map(|button| RawEvent::Button {
            button,
            pressed: false,
        }),
        EventType::AxisChanged(a, value, _) => match a {
            Axis::LeftStickX => Some(RawEvent::Axis {
                axis: RawAxis::LeftStickX,
                value,
            }),
            Axis::LeftStickY => Some(RawEvent::Axis {
                axis: RawAxis::LeftStickY,
                value,
            }),
            Axis::RightStickY => Some(RawEvent::Axis {
                axis: RawAxis::RightStickY,
                value,
            }),
            _ => None,
        },
        _ => None,
    }
}

fn map_button(button: gilrs::Button) -> Option<RawButton> {
    use gilrs::Button;
    match button {
        Button::South => Some(RawButton::South),
        Button::East => Some(RawButton::East),
        Button::West => Some(RawButton::West),
        Button::North => Some(RawButton::North),
        Button::LeftTrigger => Some(RawButton::LeftShoulder),
        Button::RightTrigger => Some(RawButton::RightShoulder),
        Button::DPadUp => Some(RawButton::DPadUp),
        Button::DPadDown => Some(RawButton::DPadDown),
        Button::DPadLeft => Some(RawButton::DPadLeft),
        Button::DPadRight => Some(RawButton::DPadRight),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gilrs_builds_without_panicking() {
        // Smoke test matching real launcher initialization (force feedback off).
        let _ = gilrs::GilrsBuilder::new()
            .with_force_feedback(false)
            .add_env_mappings(true)
            .build();
    }

    #[test]
    fn pad_kind_detects_vendors_and_steam_virtual() {
        assert_eq!(
            PadKind::from_ids(Some(0x054c), Some(0x0ce6), false, None),
            PadKind::PlayStation
        );
        assert_eq!(
            PadKind::from_ids(Some(0x057e), Some(0x2009), false, None),
            PadKind::Nintendo
        );
        assert_eq!(
            PadKind::from_ids(Some(0x28de), Some(0x1205), false, None),
            PadKind::Deck
        );
        assert_eq!(
            PadKind::from_ids(Some(0x28de), Some(0x11ff), true, None),
            PadKind::Deck
        );
        assert_eq!(
            PadKind::from_ids(
                Some(0x28de),
                Some(0x11ff),
                false,
                Some(PadKind::PlayStation)
            ),
            PadKind::PlayStation
        );
        assert_eq!(
            PadKind::from_ids(Some(0x045e), Some(0x0b12), false, None),
            PadKind::Xbox
        );
    }

    #[test]
    fn stick_hysteresis_and_hold_repeat() {
        let mut pad = PadState::new(PadKind::Xbox);
        // Below press threshold: ignored.
        assert!(pad
            .step(
                0,
                RawEvent::Axis {
                    axis: RawAxis::LeftStickY,
                    value: -0.40,
                }
            )
            .is_empty());
        // Cross press threshold: immediate Move(Down).
        assert_eq!(
            pad.step(
                10,
                RawEvent::Axis {
                    axis: RawAxis::LeftStickY,
                    value: -0.60,
                }
            ),
            vec![PadAction::Move(NavDir::Down)]
        );
        // Still above release threshold (0.35 > 0.28): stays held, no new press yet.
        assert!(pad
            .step(
                100,
                RawEvent::Axis {
                    axis: RawAxis::LeftStickY,
                    value: -0.35,
                }
            )
            .is_empty());
        // Before 360ms delay: no repeat.
        assert!(pad.tick(350).0.is_empty());
        // At 370ms: first repeat fires.
        assert_eq!(pad.tick(370).0, vec![PadAction::Move(NavDir::Down)]);
        // 105ms later: second repeat fires.
        assert_eq!(pad.tick(475).0, vec![PadAction::Move(NavDir::Down)]);
        // Drop below release threshold: cancels repeat.
        assert!(pad
            .step(
                500,
                RawEvent::Axis {
                    axis: RawAxis::LeftStickY,
                    value: -0.10,
                }
            )
            .is_empty());
        assert!(pad.tick(700).0.is_empty());
    }

    #[test]
    fn right_stick_scroll_respects_deadzone_and_sign() {
        let mut pad = PadState::new(PadKind::Deck);
        pad.step(
            0,
            RawEvent::Axis {
                axis: RawAxis::RightStickY,
                value: -0.15,
            },
        );
        assert_eq!(pad.scroll_velocity(), 0.0);

        // Pulling stick down produces positive scroll velocity (scroll down).
        pad.step(
            16,
            RawEvent::Axis {
                axis: RawAxis::RightStickY,
                value: -1.0,
            },
        );
        assert!((pad.scroll_velocity() - SCROLL_MAX_SPEED).abs() < 1.0);

        // Pushing stick up produces negative scroll velocity (scroll up).
        pad.step(
            32,
            RawEvent::Axis {
                axis: RawAxis::RightStickY,
                value: 1.0,
            },
        );
        assert!((pad.scroll_velocity() + SCROLL_MAX_SPEED).abs() < 1.0);
    }
}
