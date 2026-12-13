//! Windows backend: `SendInput` for clicks, `RegisterHotKey` for the Toggle Hotkey.
//!
//! Coordinate space: the process opts into per-monitor-v2 DPI awareness when
//! the backend is created, so every `Point`/`Rect` here is in physical pixels
//! of the virtual screen (origin at the primary monitor's top-left, negative
//! values left of / above it). The Fixed Point picker (issue 08) must produce
//! points in this same space.

use std::sync::Once;
use std::sync::mpsc;
use std::thread::JoinHandle;

use autoclick_core::{
    Capabilities, ClickAction, ClickKind, Hotkey, HotkeyCallback, HotkeyListener, InputBackend,
    InputError, Key, Modifiers, MouseButton, Point, Rect, TargetMode,
};
use windows::Win32::Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, LPARAM, POINT, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_MOUSE, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
    MOD_WIN, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, RegisterHotKey,
    SendInput, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetCursorPos,
    WM_HOTKEY, WM_QUIT,
};

const HOTKEY_ID: i32 = 1;

pub fn backend() -> Result<Box<dyn InputBackend>, InputError> {
    Ok(Box::new(WindowsBackend::new()))
}

pub fn hotkey_listener() -> Result<Box<dyn HotkeyListener>, InputError> {
    Ok(Box::new(WindowsHotkeyListener::default()))
}

struct WindowsBackend;

impl WindowsBackend {
    fn new() -> Self {
        static DPI: Once = Once::new();
        DPI.call_once(|| {
            // SAFETY: plain FFI call with a constant context value. Fails if
            // awareness was already set (e.g. by the app manifest), which is fine.
            let _ = unsafe {
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            };
        });
        Self
    }
}

fn button_flags(button: MouseButton) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

fn mouse_input(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn click_inputs(action: ClickAction) -> Vec<INPUT> {
    let (down, up) = button_flags(action.button);
    let pairs = match action.kind {
        ClickKind::Single => 1,
        ClickKind::Double => 2,
    };
    (0..pairs)
        .flat_map(|_| [mouse_input(down), mouse_input(up)])
        .collect()
}

impl InputBackend for WindowsBackend {
    fn capabilities(&self) -> Capabilities {
        Capabilities::FULL
    }

    fn click(&self, action: ClickAction, target: TargetMode) -> Result<(), InputError> {
        if let TargetMode::FixedPoint(p) = target {
            // SAFETY: plain FFI call with integer arguments.
            unsafe { SetCursorPos(p.x.round() as i32, p.y.round() as i32) }
                .map_err(|e| InputError::Os(format!("SetCursorPos: {e}")))?;
        }
        let inputs = click_inputs(action);
        // SAFETY: `inputs` is a valid slice of INPUT and the size matches its element type.
        let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(InputError::Os(format!(
                "SendInput injected {sent} of {} events (blocked by UIPI or another desktop?)",
                inputs.len()
            )))
        }
    }

    fn pointer_position(&self) -> Option<Point> {
        let mut p = POINT::default();
        // SAFETY: `p` is a valid out-pointer for the duration of the call.
        unsafe { GetCursorPos(&mut p) }.ok()?;
        Some(Point {
            x: f64::from(p.x),
            y: f64::from(p.y),
        })
    }

    fn screens(&self) -> Vec<Rect> {
        unsafe extern "system" fn collect(
            monitor: HMONITOR,
            _: HDC,
            _: *mut RECT,
            data: LPARAM,
        ) -> windows::core::BOOL {
            // SAFETY: `data` is the `&mut Vec<Rect>` passed below, alive for the whole enumeration.
            let out = unsafe { &mut *(data.0 as *mut Vec<Rect>) };
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: `info` is a valid MONITORINFO with cbSize set.
            if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
                let r = info.rcMonitor;
                out.push(Rect {
                    x: f64::from(r.left),
                    y: f64::from(r.top),
                    width: f64::from(r.right - r.left),
                    height: f64::from(r.bottom - r.top),
                });
            }
            TRUE
        }

        let mut screens: Vec<Rect> = Vec::new();
        // SAFETY: the callback only dereferences `data` as the Vec pointer passed here.
        let ok = unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(collect),
                LPARAM(&mut screens as *mut Vec<Rect> as isize),
            )
        };
        if ok.as_bool() { screens } else { Vec::new() }
    }
}

fn virtual_key(key: Key) -> Option<u32> {
    match key {
        Key::F(n @ 1..=24) => Some(0x70 + u32::from(n) - 1),
        Key::Letter(c) if c.is_ascii_alphabetic() => Some(u32::from(c.to_ascii_uppercase())),
        Key::Digit(d @ 0..=9) => Some(0x30 + u32::from(d)),
        _ => None,
    }
}

fn modifier_flags(m: Modifiers) -> HOT_KEY_MODIFIERS {
    let mut flags = MOD_NOREPEAT;
    if m.ctrl {
        flags |= MOD_CONTROL;
    }
    if m.alt {
        flags |= MOD_ALT;
    }
    if m.shift {
        flags |= MOD_SHIFT;
    }
    if m.meta {
        flags |= MOD_WIN;
    }
    flags
}

struct ActiveHotkey {
    thread_id: u32,
    handle: JoinHandle<()>,
}

#[derive(Default)]
struct WindowsHotkeyListener {
    active: Option<ActiveHotkey>,
}

impl HotkeyListener for WindowsHotkeyListener {
    fn register(&mut self, hotkey: Hotkey, on_press: HotkeyCallback) -> Result<(), InputError> {
        self.unregister();
        let vk = virtual_key(hotkey.key).ok_or(InputError::Unsupported("hotkey key"))?;
        let mods = modifier_flags(hotkey.modifiers);

        let (tx, rx) = mpsc::channel::<Result<u32, InputError>>();
        let handle = std::thread::Builder::new()
            .name("autoclick-hotkey".into())
            .spawn(move || hotkey_thread(vk, mods, on_press, tx))
            .map_err(|e| InputError::Os(format!("spawn hotkey thread: {e}")))?;

        match rx.recv() {
            Ok(Ok(thread_id)) => {
                self.active = Some(ActiveHotkey { thread_id, handle });
                Ok(())
            }
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                let _ = handle.join();
                Err(InputError::Os("hotkey thread exited unexpectedly".into()))
            }
        }
    }

    fn unregister(&mut self) {
        if let Some(active) = self.active.take() {
            // SAFETY: plain FFI call; the target thread owns a message queue (see `hotkey_thread`).
            let _ = unsafe {
                PostThreadMessageW(active.thread_id, WM_QUIT, Default::default(), LPARAM(0))
            };
            let _ = active.handle.join();
        }
    }
}

impl Drop for WindowsHotkeyListener {
    fn drop(&mut self) {
        self.unregister();
    }
}

fn hotkey_thread(
    vk: u32,
    mods: HOT_KEY_MODIFIERS,
    on_press: HotkeyCallback,
    tx: mpsc::Sender<Result<u32, InputError>>,
) {
    // SAFETY: `msg` is a valid MSG; a PeekMessageW call forces creation of this thread's queue
    // so `PostThreadMessageW` from `unregister` cannot fail for lack of one.
    let mut msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }

    // SAFETY: plain FFI call; hwnd of None binds the hotkey to this thread's queue.
    if let Err(e) = unsafe { RegisterHotKey(None, HOTKEY_ID, mods, vk) } {
        let err = if e.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
            InputError::HotkeyTaken
        } else {
            InputError::Os(format!("RegisterHotKey: {e}"))
        };
        let _ = tx.send(Err(err));
        return;
    }
    // SAFETY: plain FFI call with no arguments.
    let _ = tx.send(Ok(unsafe { GetCurrentThreadId() }));

    // SAFETY: `msg` is a valid out-pointer; GetMessageW returns 0 on WM_QUIT and -1 on error.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_ID {
            on_press();
        }
    }
    // SAFETY: plain FFI call matching the registration above.
    let _ = unsafe { UnregisterHotKey(None, HOTKEY_ID) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_keys_to_virtual_keys() {
        assert_eq!(virtual_key(Key::F(1)), Some(0x70));
        assert_eq!(virtual_key(Key::F(6)), Some(0x75));
        assert_eq!(virtual_key(Key::F(24)), Some(0x87));
        assert_eq!(virtual_key(Key::F(25)), None);
        assert_eq!(virtual_key(Key::F(0)), None);
        assert_eq!(virtual_key(Key::Letter('A')), Some(0x41));
        assert_eq!(virtual_key(Key::Letter('q')), Some(0x51));
        assert_eq!(virtual_key(Key::Digit(0)), Some(0x30));
        assert_eq!(virtual_key(Key::Digit(10)), None);
    }

    #[test]
    fn modifier_flags_always_norepeat() {
        assert_eq!(modifier_flags(Modifiers::default()), MOD_NOREPEAT);
        let all = Modifiers {
            ctrl: true,
            alt: true,
            shift: true,
            meta: true,
        };
        assert_eq!(
            modifier_flags(all),
            MOD_NOREPEAT | MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN
        );
    }

    #[test]
    fn double_click_is_two_pairs() {
        let single = click_inputs(ClickAction::default());
        let double = click_inputs(ClickAction {
            button: MouseButton::Right,
            kind: ClickKind::Double,
        });
        assert_eq!(single.len(), 2);
        assert_eq!(double.len(), 4);
    }
}
