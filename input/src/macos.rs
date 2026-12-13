//! macOS backend: clicks through `CGEvent`, hotkey through a listen-only
//! `CGEventTap` running its own `CFRunLoop` on a dedicated thread, so it works
//! while Tauri owns the main thread's run loop.

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use autoclick_core::{
    Capabilities, ClickAction, ClickKind, Hotkey, HotkeyCallback, HotkeyListener, InputBackend,
    InputError, Key, Modifiers, MouseButton, Permission, PermissionStatus, Point, Rect, TargetMode,
};
use core_foundation::runloop::{CFRunLoop, kCFRunLoopCommonModes, kCFRunLoopDefaultMode};
use core_graphics::display::CGDisplay;
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, CGKeyCode, CGMouseButton, EventField,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    /// Input Monitoring status for listen-only event taps (macOS 10.15+).
    fn CGPreflightListenEventAccess() -> bool;
}

const POLL: Duration = Duration::from_millis(200);

pub fn backend() -> Result<Box<dyn InputBackend>, InputError> {
    Ok(Box::new(MacBackend))
}

pub fn hotkey_listener() -> Result<Box<dyn HotkeyListener>, InputError> {
    Ok(Box::new(MacHotkeyListener::default()))
}

struct MacBackend;

fn event_source() -> Result<CGEventSource, InputError> {
    CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|()| InputError::Os("CGEventSourceCreate failed".into()))
}

fn mouse_event(
    source: &CGEventSource,
    kind: CGEventType,
    at: CGPoint,
    button: CGMouseButton,
) -> Result<CGEvent, InputError> {
    CGEvent::new_mouse_event(source.clone(), kind, at, button)
        .map_err(|()| InputError::Os("CGEventCreateMouseEvent failed".into()))
}

fn button_events(button: MouseButton) -> (CGEventType, CGEventType, CGMouseButton) {
    match button {
        MouseButton::Left => (
            CGEventType::LeftMouseDown,
            CGEventType::LeftMouseUp,
            CGMouseButton::Left,
        ),
        MouseButton::Right => (
            CGEventType::RightMouseDown,
            CGEventType::RightMouseUp,
            CGMouseButton::Right,
        ),
        MouseButton::Middle => (
            CGEventType::OtherMouseDown,
            CGEventType::OtherMouseUp,
            CGMouseButton::Center,
        ),
    }
}

fn click_count(kind: ClickKind) -> i64 {
    match kind {
        ClickKind::Single => 1,
        ClickKind::Double => 2,
    }
}

impl InputBackend for MacBackend {
    fn capabilities(&self) -> Capabilities {
        Capabilities::FULL
    }

    fn click(&self, action: ClickAction, target: TargetMode) -> Result<(), InputError> {
        if !accessibility_granted() {
            return Err(InputError::PermissionDenied(Permission::Accessibility));
        }
        let source = event_source()?;
        let (down, up, button) = button_events(action.button);

        let at = match target {
            TargetMode::Cursor => current_location(&source)?,
            TargetMode::FixedPoint(p) => {
                let at = CGPoint::new(p.x, p.y);
                let moved = mouse_event(&source, CGEventType::MouseMoved, at, CGMouseButton::Left)?;
                moved.post(CGEventTapLocation::HID);
                at
            }
        };

        for state in 1..=click_count(action.kind) {
            for kind in [down, up] {
                let event = mouse_event(&source, kind, at, button)?;
                event.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, state);
                event.post(CGEventTapLocation::HID);
            }
        }
        Ok(())
    }

    fn pointer_position(&self) -> Option<Point> {
        let source = event_source().ok()?;
        let p = current_location(&source).ok()?;
        Some(Point { x: p.x, y: p.y })
    }

    fn screens(&self) -> Vec<Rect> {
        CGDisplay::active_displays()
            .unwrap_or_default()
            .into_iter()
            .map(|id| {
                let b = CGDisplay::new(id).bounds();
                Rect {
                    x: b.origin.x,
                    y: b.origin.y,
                    width: b.size.width,
                    height: b.size.height,
                }
            })
            .collect()
    }

    fn permissions(&self) -> PermissionStatus {
        let mut missing = Vec::new();
        if !accessibility_granted() {
            missing.push(Permission::Accessibility);
        }
        if !input_monitoring_granted() {
            missing.push(Permission::InputMonitoring);
        }
        if missing.is_empty() {
            PermissionStatus::Granted
        } else {
            PermissionStatus::Missing(missing)
        }
    }

    fn open_permission_settings(&self, permission: Permission) -> Result<(), InputError> {
        let pane = match permission {
            Permission::Accessibility => "Privacy_Accessibility",
            Permission::InputMonitoring => "Privacy_ListenEvent",
            Permission::InputGroup => {
                return Err(InputError::Unsupported(
                    "no settings page for this permission",
                ));
            }
        };
        Command::new("open")
            .arg(settings_url(pane))
            .spawn()
            .map(|_| ())
            .map_err(|e| InputError::Os(format!("failed to run `open`: {e}")))
    }
}

fn settings_url(pane: &str) -> String {
    format!("x-apple.systempreferences:com.apple.preference.security?{pane}")
}

fn current_location(source: &CGEventSource) -> Result<CGPoint, InputError> {
    CGEvent::new(source.clone())
        .map(|e| e.location())
        .map_err(|()| InputError::Os("CGEventCreate failed".into()))
}

fn accessibility_granted() -> bool {
    // SAFETY: takes no arguments and only reads the process's trust state.
    unsafe { AXIsProcessTrusted() }
}

fn input_monitoring_granted() -> bool {
    // SAFETY: takes no arguments and only reads the process's TCC state.
    unsafe { CGPreflightListenEventAccess() }
}

/// ANSI-layout virtual key code (`kVK_*`) for a hotkey key, if it has one.
fn key_code(key: Key) -> Option<CGKeyCode> {
    const F_KEYS: [CGKeyCode; 20] = [
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71,
        0x6A, 0x40, 0x4F, 0x50, 0x5A,
    ];
    const DIGITS: [CGKeyCode; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    match key {
        Key::F(n @ 1..=20) => Some(F_KEYS[usize::from(n) - 1]),
        Key::F(_) => None,
        Key::Digit(d @ 0..=9) => Some(DIGITS[usize::from(d)]),
        Key::Digit(_) => None,
        Key::Letter(c) => match c.to_ascii_uppercase() {
            'A' => Some(0x00),
            'S' => Some(0x01),
            'D' => Some(0x02),
            'F' => Some(0x03),
            'H' => Some(0x04),
            'G' => Some(0x05),
            'Z' => Some(0x06),
            'X' => Some(0x07),
            'C' => Some(0x08),
            'V' => Some(0x09),
            'B' => Some(0x0B),
            'Q' => Some(0x0C),
            'W' => Some(0x0D),
            'E' => Some(0x0E),
            'R' => Some(0x0F),
            'Y' => Some(0x10),
            'T' => Some(0x11),
            'O' => Some(0x1F),
            'U' => Some(0x20),
            'I' => Some(0x22),
            'P' => Some(0x23),
            'L' => Some(0x25),
            'J' => Some(0x26),
            'K' => Some(0x28),
            'N' => Some(0x2D),
            'M' => Some(0x2E),
            _ => None,
        },
    }
}

const MODIFIER_MASK: CGEventFlags = CGEventFlags::from_bits_truncate(
    CGEventFlags::CGEventFlagShift.bits()
        | CGEventFlags::CGEventFlagControl.bits()
        | CGEventFlags::CGEventFlagAlternate.bits()
        | CGEventFlags::CGEventFlagCommand.bits(),
);

fn modifier_flags(m: Modifiers) -> CGEventFlags {
    let mut flags = CGEventFlags::empty();
    flags.set(CGEventFlags::CGEventFlagControl, m.ctrl);
    flags.set(CGEventFlags::CGEventFlagAlternate, m.alt);
    flags.set(CGEventFlags::CGEventFlagShift, m.shift);
    flags.set(CGEventFlags::CGEventFlagCommand, m.meta);
    flags
}

/// A key-down matches when the key code is equal and exactly the configured
/// modifiers are held (caps lock, fn and numpad bits are ignored).
fn is_hotkey_press(
    wanted_code: CGKeyCode,
    wanted_flags: CGEventFlags,
    code: i64,
    flags: CGEventFlags,
    autorepeat: bool,
) -> bool {
    !autorepeat && code == i64::from(wanted_code) && flags & MODIFIER_MASK == wanted_flags
}

#[derive(Default)]
struct MacHotkeyListener {
    worker: Option<Worker>,
}

struct Worker {
    stop: Arc<AtomicBool>,
    run_loop: CFRunLoop,
    thread: JoinHandle<()>,
}

impl HotkeyListener for MacHotkeyListener {
    fn register(&mut self, hotkey: Hotkey, on_press: HotkeyCallback) -> Result<(), InputError> {
        self.unregister();
        let code = key_code(hotkey.key).ok_or(InputError::Unsupported(
            "this key has no macOS virtual key code",
        ))?;
        let flags = modifier_flags(hotkey.modifiers);
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();

        let thread = {
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("autoclick-hotkey".into())
                .spawn(move || run_tap(code, flags, on_press, stop, ready_tx))
                .map_err(|e| InputError::Os(format!("failed to spawn hotkey thread: {e}")))?
        };

        match ready_rx.recv() {
            Ok(Ok(run_loop)) => {
                self.worker = Some(Worker {
                    stop,
                    run_loop,
                    thread,
                });
                Ok(())
            }
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err(InputError::Os("hotkey thread exited unexpectedly".into())),
        }
    }

    fn unregister(&mut self) {
        if let Some(w) = self.worker.take() {
            w.stop.store(true, Ordering::SeqCst);
            w.run_loop.stop();
            let _ = w.thread.join();
        }
    }
}

impl Drop for MacHotkeyListener {
    fn drop(&mut self) {
        self.unregister();
    }
}

fn run_tap(
    code: CGKeyCode,
    flags: CGEventFlags,
    on_press: HotkeyCallback,
    stop: Arc<AtomicBool>,
    ready: mpsc::Sender<Result<CFRunLoop, InputError>>,
) {
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::ListenOnly,
        vec![CGEventType::KeyDown],
        move |_proxy, kind, event| {
            if matches!(kind, CGEventType::KeyDown) {
                let key = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
                let repeat = event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT);
                if is_hotkey_press(code, flags, key, event.get_flags(), repeat != 0) {
                    on_press();
                }
            }
            None
        },
    );
    let Ok(tap) = tap else {
        let _ = ready.send(Err(InputError::PermissionDenied(
            Permission::InputMonitoring,
        )));
        return;
    };
    let Ok(source) = tap.mach_port.create_runloop_source(0) else {
        let _ = ready.send(Err(InputError::Os(
            "failed to create run loop source".into(),
        )));
        return;
    };
    let run_loop = CFRunLoop::get_current();
    // SAFETY: kCFRunLoopCommonModes is an immutable CoreFoundation constant.
    run_loop.add_source(&source, unsafe { kCFRunLoopCommonModes });
    tap.enable();
    let _ = ready.send(Ok(run_loop));

    while !stop.load(Ordering::SeqCst) {
        // SAFETY: kCFRunLoopDefaultMode is an immutable CoreFoundation constant.
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, POLL, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_function_keys() {
        assert_eq!(key_code(Key::F(1)), Some(0x7A));
        assert_eq!(key_code(Key::F(6)), Some(0x61));
        assert_eq!(key_code(Key::F(12)), Some(0x6F));
        assert_eq!(key_code(Key::F(20)), Some(0x5A));
        assert_eq!(key_code(Key::F(21)), None);
        assert_eq!(key_code(Key::F(0)), None);
    }

    #[test]
    fn maps_letters_and_digits() {
        assert_eq!(key_code(Key::Letter('A')), Some(0x00));
        assert_eq!(key_code(Key::Letter('z')), Some(0x06));
        assert_eq!(key_code(Key::Letter('M')), Some(0x2E));
        assert_eq!(key_code(Key::Letter('1')), None);
        assert_eq!(key_code(Key::Digit(0)), Some(0x1D));
        assert_eq!(key_code(Key::Digit(5)), Some(0x17));
        assert_eq!(key_code(Key::Digit(9)), Some(0x19));
        assert_eq!(key_code(Key::Digit(10)), None);
    }

    #[test]
    fn all_letter_codes_are_distinct() {
        let mut codes: Vec<_> = ('A'..='Z')
            .filter_map(|c| key_code(Key::Letter(c)))
            .collect();
        assert_eq!(codes.len(), 26);
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 26);
    }

    #[test]
    fn hotkey_matching_requires_exact_modifiers() {
        let none = modifier_flags(Modifiers::default());
        let cmd = modifier_flags(Modifiers {
            meta: true,
            ..Modifiers::default()
        });
        assert!(is_hotkey_press(
            0x61,
            none,
            0x61,
            CGEventFlags::empty(),
            false
        ));
        assert!(is_hotkey_press(
            0x61,
            none,
            0x61,
            CGEventFlags::CGEventFlagSecondaryFn,
            false
        ));
        assert!(!is_hotkey_press(0x61, none, 0x61, cmd, false));
        assert!(is_hotkey_press(0x61, cmd, 0x61, cmd, false));
        assert!(!is_hotkey_press(
            0x61,
            cmd,
            0x61,
            CGEventFlags::empty(),
            false
        ));
        assert!(!is_hotkey_press(
            0x61,
            none,
            0x62,
            CGEventFlags::empty(),
            false
        ));
        assert!(!is_hotkey_press(
            0x61,
            none,
            0x61,
            CGEventFlags::empty(),
            true
        ));
    }

    #[test]
    fn settings_urls_target_privacy_panes() {
        assert_eq!(
            settings_url("Privacy_Accessibility"),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        );
    }

    #[test]
    fn click_counts() {
        assert_eq!(click_count(ClickKind::Single), 1);
        assert_eq!(click_count(ClickKind::Double), 2);
    }
}
