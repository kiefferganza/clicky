//! A backend that only logs. Used before real backends exist and to force GUI
//! states in development:
//!
//! - `AUTOCLICK_STUB_CAPS=wayland` reports Wayland capabilities.
//! - `AUTOCLICK_STUB_PERMISSIONS=accessibility,input-monitoring,input-group`
//!   reports those permissions as missing.

use std::sync::Mutex;

use autoclick_core::{
    Capabilities, ClickAction, Hotkey, HotkeyCallback, HotkeyListener, InputBackend, InputError,
    Permission, PermissionStatus, Point, Rect, TargetMode,
};

pub const WAYLAND_CAPABILITIES: Capabilities = Capabilities {
    fixed_point: false,
    pointer_position: false,
};

pub struct StubBackend {
    capabilities: Capabilities,
    missing: Vec<Permission>,
    pointer: Mutex<Point>,
}

impl StubBackend {
    pub fn new(capabilities: Capabilities) -> Self {
        Self {
            capabilities,
            missing: Vec::new(),
            pointer: Mutex::new(Point { x: 500.0, y: 500.0 }),
        }
    }

    pub fn with_missing_permissions(mut self, missing: Vec<Permission>) -> Self {
        self.missing = missing;
        self
    }

    pub fn from_env() -> Self {
        let caps = match std::env::var("AUTOCLICK_STUB_CAPS").as_deref() {
            Ok("wayland") => WAYLAND_CAPABILITIES,
            _ => Capabilities::FULL,
        };
        let missing = std::env::var("AUTOCLICK_STUB_PERMISSIONS")
            .map(|v| parse_permissions(&v))
            .unwrap_or_default();
        Self::new(caps).with_missing_permissions(missing)
    }
}

fn parse_permissions(list: &str) -> Vec<Permission> {
    list.split(',')
        .filter_map(|p| match p.trim() {
            "accessibility" => Some(Permission::Accessibility),
            "input-monitoring" => Some(Permission::InputMonitoring),
            "input-group" => Some(Permission::InputGroup),
            _ => None,
        })
        .collect()
}

impl InputBackend for StubBackend {
    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn click(&self, action: ClickAction, target: TargetMode) -> Result<(), InputError> {
        if let TargetMode::FixedPoint(p) = target {
            if !self.capabilities.fixed_point {
                return Err(InputError::Unsupported("Fixed Point"));
            }
            *self.pointer.lock().unwrap() = p;
        }
        log::info!("stub click {action:?} at {target:?}");
        Ok(())
    }

    fn pointer_position(&self) -> Option<Point> {
        self.capabilities
            .pointer_position
            .then(|| *self.pointer.lock().unwrap())
    }

    fn screens(&self) -> Vec<Rect> {
        if self.capabilities.pointer_position {
            vec![Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            }]
        } else {
            Vec::new()
        }
    }

    fn permissions(&self) -> PermissionStatus {
        if self.missing.is_empty() {
            PermissionStatus::Granted
        } else {
            PermissionStatus::Missing(self.missing.clone())
        }
    }

    fn open_permission_settings(&self, permission: Permission) -> Result<(), InputError> {
        log::info!("stub open settings for {permission:?}");
        Ok(())
    }
}

#[derive(Default)]
pub struct StubHotkeyListener {
    registered: Option<Hotkey>,
}

impl HotkeyListener for StubHotkeyListener {
    fn register(&mut self, hotkey: Hotkey, _on_press: HotkeyCallback) -> Result<(), InputError> {
        log::info!("stub register hotkey {hotkey:?}");
        self.registered = Some(hotkey);
        Ok(())
    }

    fn unregister(&mut self) {
        self.registered = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_stub_rejects_fixed_point_and_hides_pointer() {
        let b = StubBackend::new(WAYLAND_CAPABILITIES);
        let p = Point { x: 1.0, y: 1.0 };
        assert!(
            b.click(ClickAction::default(), TargetMode::FixedPoint(p))
                .is_err()
        );
        assert!(b.pointer_position().is_none());
        assert!(b.screens().is_empty());
    }

    #[test]
    fn parses_permission_list() {
        assert_eq!(
            parse_permissions("accessibility, input-group,bogus"),
            vec![Permission::Accessibility, Permission::InputGroup]
        );
    }
}
