use autoclick_core::{Hotkey, Key, Modifiers};

pub fn parse_hotkey(code: &str, modifiers: Modifiers) -> Result<Hotkey, String> {
    let key = parse_key(code).ok_or_else(|| format!("{code} cannot be used as a hotkey."))?;
    let bare_typing_key = matches!(key, Key::Letter(_) | Key::Digit(_));
    let any_modifier = modifiers.ctrl || modifiers.alt || modifiers.shift || modifiers.meta;
    if bare_typing_key && !any_modifier {
        return Err("Letters and digits need Ctrl, Alt, Shift or Meta as well.".into());
    }
    Ok(Hotkey { key, modifiers })
}

fn parse_key(code: &str) -> Option<Key> {
    if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=24).contains(&n).then_some(Key::F(n));
    }
    if let Some(letter) = code.strip_prefix("Key") {
        let mut chars = letter.chars();
        return match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_uppercase() => Some(Key::Letter(c)),
            _ => None,
        };
    }
    let digit = code.strip_prefix("Digit")?.parse::<u8>().ok()?;
    (digit <= 9).then_some(Key::Digit(digit))
}

pub fn format_hotkey(hotkey: &Hotkey) -> String {
    let m = hotkey.modifiers;
    let mut parts: Vec<String> = Vec::new();
    for (on, name) in [
        (m.ctrl, "Ctrl"),
        (m.alt, "Alt"),
        (m.shift, "Shift"),
        (m.meta, "Meta"),
    ] {
        if on {
            parts.push(name.into());
        }
    }
    parts.push(match hotkey.key {
        Key::F(n) => format!("F{n}"),
        Key::Letter(c) => c.to_string(),
        Key::Digit(d) => d.to_string(),
    });
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Modifiers {
        Modifiers::default()
    }

    #[test]
    fn parses_function_keys() {
        assert_eq!(parse_hotkey("F6", none()).unwrap().key, Key::F(6));
        assert_eq!(parse_hotkey("F24", none()).unwrap().key, Key::F(24));
        assert!(parse_hotkey("F0", none()).is_err());
        assert!(parse_hotkey("F25", none()).is_err());
    }

    #[test]
    fn parses_letters_and_digits_with_modifier() {
        let ctrl = Modifiers {
            ctrl: true,
            ..none()
        };
        assert_eq!(parse_hotkey("KeyQ", ctrl).unwrap().key, Key::Letter('Q'));
        assert_eq!(parse_hotkey("Digit7", ctrl).unwrap().key, Key::Digit(7));
        assert_eq!(parse_hotkey("KeyQ", ctrl).unwrap().modifiers, ctrl);
    }

    #[test]
    fn bare_letters_and_digits_are_rejected() {
        assert!(parse_hotkey("KeyA", none()).is_err());
        assert!(parse_hotkey("Digit1", none()).is_err());
    }

    #[test]
    fn rejects_other_codes() {
        for code in [
            "Space",
            "Escape",
            "ControlLeft",
            "Numpad1",
            "KeyAB",
            "Digit",
            "",
        ] {
            assert!(parse_hotkey(code, none()).is_err(), "{code}");
        }
    }

    #[test]
    fn formats_with_modifiers_in_fixed_order() {
        let h = Hotkey {
            key: Key::Letter('K'),
            modifiers: Modifiers {
                ctrl: true,
                shift: true,
                ..none()
            },
        };
        assert_eq!(format_hotkey(&h), "Ctrl+Shift+K");
        assert_eq!(format_hotkey(&Hotkey::default()), "F6");
    }
}
