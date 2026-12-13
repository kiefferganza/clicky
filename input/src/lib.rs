//! Per-platform implementations of the `autoclick-core` input ports, chosen
//! at runtime by [`detect_platform`].
//!
//! Each backend lives in its own module and exposes `backend()` and
//! `hotkey_listener()`. Until a real backend lands, its module falls back to
//! the logging [`stub`].

use autoclick_core::{HotkeyListener, InputBackend, InputError};

pub mod stub;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Windows,
    X11,
    Wayland,
    /// Forced with `AUTOCLICK_BACKEND=stub`, or an unsupported OS.
    Stub,
}

/// Pick the backend for this machine. `AUTOCLICK_BACKEND` (`stub`, `macos`,
/// `windows`, `x11`, `wayland`) overrides detection, for testing.
pub fn detect_platform() -> Platform {
    match std::env::var("AUTOCLICK_BACKEND").as_deref() {
        Ok("stub") => return Platform::Stub,
        Ok("macos") => return Platform::MacOs,
        Ok("windows") => return Platform::Windows,
        Ok("x11") => return Platform::X11,
        Ok("wayland") => return Platform::Wayland,
        _ => {}
    }
    if cfg!(target_os = "macos") {
        Platform::MacOs
    } else if cfg!(target_os = "windows") {
        Platform::Windows
    } else if cfg!(target_os = "linux") {
        linux_session(
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
            std::env::var_os("WAYLAND_DISPLAY").is_some(),
        )
    } else {
        Platform::Stub
    }
}

fn linux_session(session_type: Option<&str>, wayland_display: bool) -> Platform {
    match session_type {
        Some("wayland") => Platform::Wayland,
        Some("x11") => Platform::X11,
        _ if wayland_display => Platform::Wayland,
        _ => Platform::X11,
    }
}

pub fn backend(platform: Platform) -> Result<Box<dyn InputBackend>, InputError> {
    match platform {
        Platform::Stub => Ok(Box::new(stub::StubBackend::from_env())),
        #[cfg(target_os = "macos")]
        Platform::MacOs => macos::backend(),
        #[cfg(target_os = "windows")]
        Platform::Windows => windows::backend(),
        #[cfg(target_os = "linux")]
        Platform::X11 => x11::backend(),
        #[cfg(target_os = "linux")]
        Platform::Wayland => wayland::backend(),
        #[allow(unreachable_patterns)]
        _ => Err(InputError::Unsupported("backend not built for this OS")),
    }
}

pub fn hotkey_listener(platform: Platform) -> Result<Box<dyn HotkeyListener>, InputError> {
    match platform {
        Platform::Stub => Ok(Box::new(stub::StubHotkeyListener::default())),
        #[cfg(target_os = "macos")]
        Platform::MacOs => macos::hotkey_listener(),
        #[cfg(target_os = "windows")]
        Platform::Windows => windows::hotkey_listener(),
        #[cfg(target_os = "linux")]
        Platform::X11 => x11::hotkey_listener(),
        #[cfg(target_os = "linux")]
        Platform::Wayland => wayland::hotkey_listener(),
        #[allow(unreachable_patterns)]
        _ => Err(InputError::Unsupported("backend not built for this OS")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_session_detection() {
        assert_eq!(linux_session(Some("wayland"), false), Platform::Wayland);
        assert_eq!(linux_session(Some("x11"), true), Platform::X11);
        assert_eq!(linux_session(None, true), Platform::Wayland);
        assert_eq!(linux_session(Some("tty"), false), Platform::X11);
    }
}
