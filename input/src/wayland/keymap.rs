//! Pure mapping from domain keys to Linux input event codes, and modifier
//! tracking. Uses raw `u16` codes from `linux/input-event-codes.h` so it has
//! no dependency on evdev types.

use autoclick_core::{Hotkey, Key, Modifiers};

pub const KEY_ENTER: u16 = 28;
pub const KEY_A: u16 = 30;
pub const BTN_LEFT: u16 = 0x110;
pub const BTN_RIGHT: u16 = 0x111;
pub const BTN_MIDDLE: u16 = 0x112;

const LEFT_CTRL: u16 = 29;
const RIGHT_CTRL: u16 = 97;
const LEFT_SHIFT: u16 = 42;
const RIGHT_SHIFT: u16 = 54;
const LEFT_ALT: u16 = 56;
const RIGHT_ALT: u16 = 100;
const LEFT_META: u16 = 125;
const RIGHT_META: u16 = 126;

const MODIFIER_CODES: [u16; 8] = [
    LEFT_CTRL,
    RIGHT_CTRL,
    LEFT_SHIFT,
    RIGHT_SHIFT,
    LEFT_ALT,
    RIGHT_ALT,
    LEFT_META,
    RIGHT_META,
];

const DIGITS: [u16; 10] = [11, 2, 3, 4, 5, 6, 7, 8, 9, 10];

const LETTERS: [u16; 26] = [
    30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45,
    21, 44,
];

pub fn key_code(key: Key) -> Option<u16> {
    match key {
        Key::F(n @ 1..=10) => Some(58 + u16::from(n)),
        Key::F(11) => Some(87),
        Key::F(12) => Some(88),
        Key::F(n @ 13..=24) => Some(170 + u16::from(n)),
        Key::F(_) => None,
        Key::Letter(c) if c.is_ascii_alphabetic() => {
            Some(LETTERS[(c.to_ascii_uppercase() as u8 - b'A') as usize])
        }
        Key::Letter(_) => None,
        Key::Digit(d) => DIGITS.get(usize::from(d)).copied(),
    }
}

/// Tracks which modifier keys are held across all keyboards and decides when
/// a key event completes the hotkey.
pub struct HotkeyMatcher {
    code: u16,
    modifiers: Modifiers,
    held: [bool; 8],
}

impl HotkeyMatcher {
    pub fn new(hotkey: Hotkey) -> Option<Self> {
        Some(Self {
            code: key_code(hotkey.key)?,
            modifiers: hotkey.modifiers,
            held: [false; 8],
        })
    }

    /// Feed one key event (`value`: 0 release, 1 press, 2 repeat). Returns
    /// true when the hotkey was just pressed.
    pub fn feed(&mut self, code: u16, value: i32) -> bool {
        if let Some(i) = MODIFIER_CODES.iter().position(|&c| c == code) {
            self.held[i] = value != 0;
            return false;
        }
        value == 1 && code == self.code && self.current() == self.modifiers
    }

    /// Forget held modifiers, e.g. when a keyboard disappears mid-press.
    pub fn reset(&mut self) {
        self.held = [false; 8];
    }

    fn current(&self) -> Modifiers {
        let h = &self.held;
        Modifiers {
            ctrl: h[0] || h[1],
            shift: h[2] || h[3],
            alt: h[4] || h[5],
            meta: h[6] || h[7],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hotkey(key: Key, modifiers: Modifiers) -> Hotkey {
        Hotkey { key, modifiers }
    }

    #[test]
    fn maps_function_keys() {
        assert_eq!(key_code(Key::F(1)), Some(59));
        assert_eq!(key_code(Key::F(6)), Some(64));
        assert_eq!(key_code(Key::F(10)), Some(68));
        assert_eq!(key_code(Key::F(11)), Some(87));
        assert_eq!(key_code(Key::F(12)), Some(88));
        assert_eq!(key_code(Key::F(13)), Some(183));
        assert_eq!(key_code(Key::F(24)), Some(194));
        assert_eq!(key_code(Key::F(0)), None);
        assert_eq!(key_code(Key::F(25)), None);
    }

    #[test]
    fn maps_letters_and_digits() {
        assert_eq!(key_code(Key::Letter('A')), Some(KEY_A));
        assert_eq!(key_code(Key::Letter('q')), Some(16));
        assert_eq!(key_code(Key::Letter('Z')), Some(44));
        assert_eq!(key_code(Key::Letter('M')), Some(50));
        assert_eq!(key_code(Key::Letter('1')), None);
        assert_eq!(key_code(Key::Digit(1)), Some(2));
        assert_eq!(key_code(Key::Digit(0)), Some(11));
        assert_eq!(key_code(Key::Digit(10)), None);
    }

    #[test]
    fn letters_are_distinct() {
        let mut seen = std::collections::HashSet::new();
        for c in 'A'..='Z' {
            assert!(seen.insert(key_code(Key::Letter(c)).unwrap()));
        }
    }

    #[test]
    fn plain_hotkey_fires_on_press_only() {
        let mut m = HotkeyMatcher::new(hotkey(Key::F(6), Modifiers::default())).unwrap();
        assert!(m.feed(64, 1));
        assert!(!m.feed(64, 2));
        assert!(!m.feed(64, 0));
        assert!(m.feed(64, 1));
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::default()
        };
        let mut m = HotkeyMatcher::new(hotkey(Key::F(6), ctrl)).unwrap();
        assert!(!m.feed(64, 1));
        m.feed(RIGHT_CTRL, 1);
        assert!(m.feed(64, 1));
        m.feed(LEFT_SHIFT, 1);
        assert!(!m.feed(64, 1));
        m.feed(LEFT_SHIFT, 0);
        m.feed(RIGHT_CTRL, 0);
        assert!(!m.feed(64, 1));
    }

    #[test]
    fn left_and_right_modifier_both_count_until_both_released() {
        let alt = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        let mut m = HotkeyMatcher::new(hotkey(Key::Letter('A'), alt)).unwrap();
        m.feed(LEFT_ALT, 1);
        m.feed(RIGHT_ALT, 1);
        m.feed(LEFT_ALT, 0);
        assert!(m.feed(KEY_A, 1));
        m.feed(RIGHT_ALT, 0);
        assert!(!m.feed(KEY_A, 1));
    }

    #[test]
    fn reset_clears_held_modifiers() {
        let meta = Modifiers {
            meta: true,
            ..Modifiers::default()
        };
        let mut m = HotkeyMatcher::new(hotkey(Key::F(1), meta)).unwrap();
        m.feed(LEFT_META, 1);
        assert!(m.feed(59, 1));
        m.reset();
        assert!(!m.feed(59, 1));
    }

    #[test]
    fn unmappable_hotkey_is_rejected() {
        assert!(HotkeyMatcher::new(hotkey(Key::F(30), Modifiers::default())).is_none());
    }
}
