//! Domain types. Names follow GLOSSARY.md.

use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ClickKind {
    #[default]
    Single,
    Double,
}

/// The synthetic input sent on each tick of a Click Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct ClickAction {
    pub button: MouseButton,
    pub kind: ClickKind,
}

/// A position in the OS's global logical coordinate space.
///
/// Origin and axis direction are whatever the OS reports for its global
/// pointer position; values may be negative on multi-monitor setups.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// An axis-aligned rectangle in global logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.x + self.width && p.y >= self.y && p.y < self.y + self.height
    }

    pub fn corners(&self) -> [Point; 4] {
        let (l, t) = (self.x, self.y);
        let (r, b) = (self.x + self.width, self.y + self.height);
        [
            Point { x: l, y: t },
            Point { x: r, y: t },
            Point { x: l, y: b },
            Point { x: r, y: b },
        ]
    }
}

/// Where each Click Action lands.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum TargetMode {
    #[default]
    Cursor,
    FixedPoint(Point),
}

/// The rule that ends a Click Run on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StopCondition {
    #[default]
    UntilStopped,
    AfterClicks(u64),
    AfterDuration(Duration),
}

/// What the current platform's input backend can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Fixed Point Target Mode is available.
    pub fixed_point: bool,
    /// The backend can read the pointer's global position and the screen
    /// layout. Self-Click Guard and Corner Failsafe depend on this.
    pub pointer_position: bool,
}

impl Capabilities {
    pub const FULL: Self = Self {
        fixed_point: true,
        pointer_position: true,
    };

    pub fn self_click_guard(&self) -> bool {
        self.pointer_position
    }

    pub fn corner_failsafe(&self) -> bool {
        self.pointer_position
    }
}

/// An OS permission the app may need before input works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Permission {
    /// macOS Accessibility (needed to post synthetic events).
    Accessibility,
    /// macOS Input Monitoring (needed by some global hotkey approaches).
    InputMonitoring,
    /// Linux: read/write access to /dev/uinput and /dev/input/event*.
    InputGroup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionStatus {
    Granted,
    Missing(Vec<Permission>),
}

/// A key that can be bound as the Toggle Hotkey.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Key {
    /// Function key F1..=F24.
    F(u8),
    /// ASCII letter, stored uppercase.
    Letter(char),
    /// Digit 0..=9 on the main row.
    Digit(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Command on macOS, Windows key elsewhere.
    pub meta: bool,
}

/// The global shortcut that toggles a Click Run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hotkey {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self {
            key: Key::F(6),
            modifiers: Modifiers::default(),
        }
    }
}
