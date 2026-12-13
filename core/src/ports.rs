//! The traits through which the engine reaches the OS. Implemented by the
//! `autoclick-input` crate (real backends) and by test fakes.

use std::time::{Duration, Instant};

use crate::model::{
    Capabilities, ClickAction, Hotkey, Permission, PermissionStatus, Point, Rect, TargetMode,
};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq, serde::Serialize)]
pub enum InputError {
    #[error("missing permission: {0:?}")]
    PermissionDenied(Permission),
    #[error("not supported on this platform: {0}")]
    Unsupported(&'static str),
    #[error("hotkey is already registered by another application")]
    HotkeyTaken,
    #[error("OS error: {0}")]
    Os(String),
}

/// Sends synthetic mouse input and reports pointer state.
///
/// All methods take `&self` so one backend can be shared between the engine
/// thread and the GUI; implementations use interior mutability if needed.
pub trait InputBackend: Send + Sync {
    fn capabilities(&self) -> Capabilities;

    /// Send one Click Action. With `TargetMode::FixedPoint` the backend moves
    /// the pointer there first and leaves it there. Returns
    /// `InputError::Unsupported` for Fixed Point when `capabilities()` says so.
    fn click(&self, action: ClickAction, target: TargetMode) -> Result<(), InputError>;

    /// The pointer's global logical position, or `None` when the platform
    /// cannot report it (Wayland).
    fn pointer_position(&self) -> Option<Point>;

    /// One rect per monitor in global logical coordinates. Empty when unknown.
    fn screens(&self) -> Vec<Rect>;

    fn permissions(&self) -> PermissionStatus {
        PermissionStatus::Granted
    }

    /// Open the OS settings page where `permission` is granted, if one exists.
    fn open_permission_settings(&self, _permission: Permission) -> Result<(), InputError> {
        Err(InputError::Unsupported(
            "no settings page for this permission",
        ))
    }
}

/// Callback invoked on the listener's own thread each time the hotkey is pressed.
pub type HotkeyCallback = Box<dyn Fn() + Send + Sync + 'static>;

/// Registers the global Toggle Hotkey.
pub trait HotkeyListener: Send {
    /// Replace any existing registration with `hotkey`.
    fn register(&mut self, hotkey: Hotkey, on_press: HotkeyCallback) -> Result<(), InputError>;
    fn unregister(&mut self);
}

/// Monotonic time source, so the engine can be tested with a fake clock.
pub trait Clock: Send + Sync {
    /// Time elapsed since the clock was created.
    fn now(&self) -> Duration;
    fn sleep(&self, d: Duration);
}

pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.start.elapsed()
    }

    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }
}
