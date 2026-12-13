//! X11 backend: XTest for synthetic clicks, root-window key grabs for the
//! Toggle Hotkey. Pure Rust via x11rb, so no libX11 is linked.

use std::sync::Arc;
use std::thread::JoinHandle;

use autoclick_core::{
    Capabilities, ClickAction, ClickKind, Hotkey, HotkeyCallback, HotkeyListener, InputBackend,
    InputError, Key, Modifiers, MouseButton, Point, Rect, TargetMode,
};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    AtomEnum, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ClientMessageEvent, ConnectionExt as _,
    CreateWindowAux, EventMask, GrabMode, ModMask, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::protocol::{ErrorKind, Event};
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

const KEYSYM_F1: u32 = 0xFFBE;
const MAX_F_KEY: u8 = 24;

pub fn backend() -> Result<Box<dyn InputBackend>, InputError> {
    Ok(Box::new(X11Backend::connect()?))
}

pub fn hotkey_listener() -> Result<Box<dyn HotkeyListener>, InputError> {
    Ok(Box::new(X11HotkeyListener::default()))
}

fn connect() -> Result<(RustConnection, usize), InputError> {
    RustConnection::connect(None).map_err(|e| {
        InputError::Os(format!(
            "cannot connect to the X server (is DISPLAY set and an X11 session running?): {e}"
        ))
    })
}

fn os_err(e: impl std::fmt::Display) -> InputError {
    InputError::Os(e.to_string())
}

fn button_number(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Middle => 2,
        MouseButton::Right => 3,
    }
}

fn to_coord(v: f64) -> i16 {
    v.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16
}

struct X11Backend {
    conn: RustConnection,
    root: u32,
}

impl X11Backend {
    fn connect() -> Result<Self, InputError> {
        let (conn, screen_num) = connect()?;
        let root = conn.setup().roots[screen_num].root;
        conn.xtest_get_version(2, 2)
            .map_err(os_err)?
            .reply()
            .map_err(|e| InputError::Os(format!("XTEST extension unavailable: {e}")))?;
        Ok(Self { conn, root })
    }

    fn fake_button(&self, event_type: u8, button: u8) -> Result<(), InputError> {
        self.conn
            .xtest_fake_input(event_type, button, CURRENT_TIME, NONE, 0, 0, 0)
            .map_err(os_err)?;
        self.conn.flush().map_err(os_err)
    }

    fn press_release(&self, button: u8) -> Result<(), InputError> {
        self.fake_button(BUTTON_PRESS_EVENT, button)?;
        self.fake_button(BUTTON_RELEASE_EVENT, button)
    }

    fn warp_to(&self, p: Point) -> Result<(), InputError> {
        self.conn
            .warp_pointer(NONE, self.root, 0, 0, 0, 0, to_coord(p.x), to_coord(p.y))
            .map_err(os_err)?;
        self.conn.flush().map_err(os_err)
    }
}

impl InputBackend for X11Backend {
    fn capabilities(&self) -> Capabilities {
        Capabilities::FULL
    }

    fn click(&self, action: ClickAction, target: TargetMode) -> Result<(), InputError> {
        if let TargetMode::FixedPoint(p) = target {
            self.warp_to(p)?;
        }
        let button = button_number(action.button);
        let pairs = match action.kind {
            ClickKind::Single => 1,
            ClickKind::Double => 2,
        };
        for _ in 0..pairs {
            self.press_release(button)?;
        }
        Ok(())
    }

    fn pointer_position(&self) -> Option<Point> {
        let reply = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        Some(Point {
            x: reply.root_x as f64,
            y: reply.root_y as f64,
        })
    }

    fn screens(&self) -> Vec<Rect> {
        let monitors = self
            .conn
            .randr_get_monitors(self.root, true)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| {
                r.monitors
                    .iter()
                    .map(|m| Rect {
                        x: m.x as f64,
                        y: m.y as f64,
                        width: m.width as f64,
                        height: m.height as f64,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if !monitors.is_empty() {
            return monitors;
        }
        self.conn
            .get_geometry(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|g| {
                vec![Rect {
                    x: 0.0,
                    y: 0.0,
                    width: g.width as f64,
                    height: g.height as f64,
                }]
            })
            .unwrap_or_default()
    }
}

fn keysym_for(key: Key) -> Option<u32> {
    match key {
        Key::F(n) if (1..=MAX_F_KEY).contains(&n) => Some(KEYSYM_F1 + (n as u32 - 1)),
        Key::Letter(c) if c.is_ascii_alphabetic() => Some(c.to_ascii_lowercase() as u32),
        Key::Digit(d) if d <= 9 => Some(b'0' as u32 + d as u32),
        _ => None,
    }
}

fn modifier_mask(m: Modifiers) -> u16 {
    let mut mask = 0u16;
    if m.shift {
        mask |= u16::from(ModMask::SHIFT);
    }
    if m.ctrl {
        mask |= u16::from(ModMask::CONTROL);
    }
    if m.alt {
        mask |= u16::from(ModMask::M1);
    }
    if m.meta {
        mask |= u16::from(ModMask::M4);
    }
    mask
}

/// X grabs match modifier state exactly, so grab every CapsLock (Lock) and
/// NumLock (Mod2) combination to make the hotkey independent of lock state.
fn lock_variants(base: u16) -> [u16; 4] {
    let lock = u16::from(ModMask::LOCK);
    let num = u16::from(ModMask::M2);
    [base, base | lock, base | num, base | lock | num]
}

/// Find the keycode producing `keysym`, preferring the unshifted column.
/// `keysyms` is the flat GetKeyboardMapping reply for keycodes from `min_keycode`.
fn find_keycode(keysyms: &[u32], per_keycode: usize, min_keycode: u8, keysym: u32) -> Option<u8> {
    if per_keycode == 0 {
        return None;
    }
    for column in 0..per_keycode {
        let hit = keysyms
            .chunks(per_keycode)
            .position(|row| row.get(column) == Some(&keysym));
        if let Some(i) = hit {
            return u8::try_from(min_keycode as usize + i).ok();
        }
    }
    None
}

fn resolve_keycode(conn: &RustConnection, key: Key) -> Result<u8, InputError> {
    let keysym = keysym_for(key).ok_or(InputError::Unsupported("key cannot be bound on X11"))?;
    let setup = conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let mapping = conn
        .get_keyboard_mapping(min, max - min + 1)
        .map_err(os_err)?
        .reply()
        .map_err(os_err)?;
    find_keycode(
        &mapping.keysyms,
        mapping.keysyms_per_keycode as usize,
        min,
        keysym,
    )
    .ok_or_else(|| InputError::Os("key is not on the current keyboard layout".into()))
}

struct ActiveGrab {
    conn: Arc<RustConnection>,
    wake_window: u32,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct X11HotkeyListener {
    active: Option<ActiveGrab>,
}

impl X11HotkeyListener {
    fn grab_all(
        conn: &RustConnection,
        root: u32,
        keycode: u8,
        base: u16,
    ) -> Result<(), InputError> {
        for mods in lock_variants(base) {
            let result = conn
                .grab_key(
                    false,
                    root,
                    mods.into(),
                    keycode,
                    GrabMode::ASYNC,
                    GrabMode::ASYNC,
                )
                .map_err(os_err)?
                .check();
            if let Err(e) = result {
                return Err(match e {
                    x11rb::errors::ReplyError::X11Error(x) if x.error_kind == ErrorKind::Access => {
                        InputError::HotkeyTaken
                    }
                    other => os_err(other),
                });
            }
        }
        Ok(())
    }

    fn ungrab_all(conn: &RustConnection, root: u32, keycode: u8, base: u16) {
        for mods in lock_variants(base) {
            let _ = conn.ungrab_key(keycode, root, mods.into());
        }
        let _ = conn.flush();
    }
}

impl HotkeyListener for X11HotkeyListener {
    fn register(&mut self, hotkey: Hotkey, on_press: HotkeyCallback) -> Result<(), InputError> {
        self.unregister();

        let (conn, screen_num) = connect()?;
        let root = conn.setup().roots[screen_num].root;
        let keycode = resolve_keycode(&conn, hotkey.key)?;
        let base = modifier_mask(hotkey.modifiers);

        if let Err(e) = Self::grab_all(&conn, root, keycode, base) {
            Self::ungrab_all(&conn, root, keycode, base);
            return Err(e);
        }

        let wake_window = conn.generate_id().map_err(os_err)?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            wake_window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new(),
        )
        .map_err(os_err)?
        .check()
        .map_err(os_err)?;

        let conn = Arc::new(conn);
        let thread_conn = Arc::clone(&conn);
        let thread = std::thread::Builder::new()
            .name("autoclick-x11-hotkey".into())
            .spawn(move || run_event_loop(&thread_conn, on_press))
            .map_err(os_err)?;

        self.active = Some(ActiveGrab {
            conn,
            wake_window,
            thread,
        });
        Ok(())
    }

    fn unregister(&mut self) {
        let Some(active) = self.active.take() else {
            return;
        };
        let wake = ClientMessageEvent::new(32, active.wake_window, AtomEnum::STRING, [0u32; 5]);
        let _ = active
            .conn
            .send_event(false, active.wake_window, EventMask::NO_EVENT, wake);
        let _ = active.conn.flush();
        let _ = active.thread.join();
        // Closing the connection (last Arc dropped here) releases every grab.
    }
}

impl Drop for X11HotkeyListener {
    fn drop(&mut self) {
        self.unregister();
    }
}

/// Runs until a ClientMessage arrives or the connection fails. X11 key
/// auto-repeat arrives as release+press pairs with identical timestamps, so
/// those are swallowed and only a fresh press fires the callback.
fn run_event_loop(conn: &RustConnection, on_press: HotkeyCallback) {
    let mut held = false;
    let mut pending: Option<Event> = None;
    loop {
        let event = match pending.take() {
            Some(e) => e,
            None => match conn.wait_for_event() {
                Ok(e) => e,
                Err(_) => break,
            },
        };
        match event {
            Event::KeyPress(_) => {
                if !held {
                    held = true;
                    on_press();
                }
            }
            Event::KeyRelease(release) => match conn.poll_for_event() {
                Ok(Some(Event::KeyPress(press))) if press.time == release.time => {}
                Ok(Some(other)) => {
                    held = false;
                    pending = Some(other);
                }
                _ => held = false,
            },
            Event::ClientMessage(_) => break,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysyms() {
        assert_eq!(keysym_for(Key::F(1)), Some(0xFFBE));
        assert_eq!(keysym_for(Key::F(6)), Some(0xFFC3));
        assert_eq!(keysym_for(Key::F(24)), Some(0xFFD5));
        assert_eq!(keysym_for(Key::F(0)), None);
        assert_eq!(keysym_for(Key::F(25)), None);
        assert_eq!(keysym_for(Key::Letter('A')), Some(0x61));
        assert_eq!(keysym_for(Key::Digit(0)), Some(0x30));
        assert_eq!(keysym_for(Key::Digit(9)), Some(0x39));
    }

    #[test]
    fn modifier_masks() {
        assert_eq!(modifier_mask(Modifiers::default()), 0);
        let all = Modifiers {
            ctrl: true,
            alt: true,
            shift: true,
            meta: true,
        };
        assert_eq!(modifier_mask(all), 1 | 4 | 8 | 64);
    }

    #[test]
    fn lock_variants_cover_numlock_and_capslock() {
        assert_eq!(lock_variants(0), [0, 2, 16, 18]);
        assert_eq!(lock_variants(4), [4, 6, 20, 22]);
    }

    #[test]
    fn keycode_lookup_prefers_unshifted_column() {
        let keysyms = [
            1, 2, //
            3, 7, //
            7, 9, //
        ];
        assert_eq!(find_keycode(&keysyms, 2, 8, 7), Some(10));
        assert_eq!(find_keycode(&keysyms, 2, 8, 2), Some(8));
        assert_eq!(find_keycode(&keysyms, 2, 8, 99), None);
        assert_eq!(find_keycode(&keysyms, 0, 8, 1), None);
    }

    #[test]
    fn coordinates_are_rounded_and_clamped() {
        assert_eq!(to_coord(10.6), 11);
        assert_eq!(to_coord(-1e9), i16::MIN);
        assert_eq!(to_coord(1e9), i16::MAX);
    }

    #[test]
    fn buttons() {
        assert_eq!(button_number(MouseButton::Left), 1);
        assert_eq!(button_number(MouseButton::Middle), 2);
        assert_eq!(button_number(MouseButton::Right), 3);
    }
}
