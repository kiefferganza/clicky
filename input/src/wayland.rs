//! Wayland backend (ADR-0002): clicks go through a virtual `uinput` mouse and
//! the Toggle Hotkey is read from `/dev/input/event*` without grabbing.

mod hotkey;
mod keymap;
mod mouse;

use autoclick_core::{
    Capabilities, ClickAction, HotkeyListener, InputBackend, InputError, Permission,
    PermissionStatus, Point, Rect, TargetMode,
};

use crate::stub::WAYLAND_CAPABILITIES;

pub fn backend() -> Result<Box<dyn InputBackend>, InputError> {
    Ok(Box::new(WaylandBackend {
        mouse: mouse::VirtualMouse::default(),
    }))
}

pub fn hotkey_listener() -> Result<Box<dyn HotkeyListener>, InputError> {
    Ok(Box::new(hotkey::EvdevHotkeyListener::default()))
}

struct WaylandBackend {
    mouse: mouse::VirtualMouse,
}

impl InputBackend for WaylandBackend {
    fn capabilities(&self) -> Capabilities {
        WAYLAND_CAPABILITIES
    }

    fn click(&self, action: ClickAction, target: TargetMode) -> Result<(), InputError> {
        match target {
            TargetMode::Cursor => self.mouse.click(action),
            TargetMode::FixedPoint(_) => Err(InputError::Unsupported("Fixed Point on Wayland")),
        }
    }

    fn pointer_position(&self) -> Option<Point> {
        None
    }

    fn screens(&self) -> Vec<Rect> {
        Vec::new()
    }

    fn permissions(&self) -> PermissionStatus {
        if mouse::uinput_writable() && hotkey::any_keyboard_readable() {
            PermissionStatus::Granted
        } else {
            PermissionStatus::Missing(vec![Permission::InputGroup])
        }
    }
}

/// EACCES and EPERM both mean the user lacks `input` group access.
fn map_io_error(e: std::io::Error) -> InputError {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            InputError::PermissionDenied(Permission::InputGroup)
        }
        _ if e.raw_os_error() == Some(1) => InputError::PermissionDenied(Permission::InputGroup),
        _ => InputError::Os(e.to_string()),
    }
}
