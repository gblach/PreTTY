use alacritty_terminal::term::TermMode;
use gpui_kit::Keystroke;

fn control_byte(key: &str) -> Option<u8> {
    let &[byte] = key.as_bytes() else {
        return None;
    };
    match byte {
        b'a'..=b'z' => Some(byte - b'a' + 1),
        b'@' | b'2' => Some(0),
        b'[' | b'3' => Some(0x1b),
        b'\\' | b'4' => Some(0x1c),
        b']' | b'5' => Some(0x1d),
        b'^' | b'6' => Some(0x1e),
        b'_' | b'-' | b'/' | b'7' => Some(0x1f),
        b'8' | b'?' => Some(0x7f),
        _ => None,
    }
}

/// Translates a key press into the byte sequence an xterm-compatible terminal sends.
pub(super) fn key_to_bytes(keystroke: &Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    let mods = &keystroke.modifiers;
    if mods.platform {
        return None;
    }
    let code = 1 + mods.shift as u8 + 2 * mods.alt as u8 + 4 * mods.control as u8;
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let cursor_key = |c: char| match (code > 1, app_cursor) {
        (true, _) => format!("\x1b[1;{code}{c}"),
        (false, true) => format!("\x1bO{c}"),
        (false, false) => format!("\x1b[{c}"),
    };
    let tilde = |n: u8| match code > 1 {
        true => format!("\x1b[{n};{code}~"),
        false => format!("\x1b[{n}~"),
    };
    let function = |c: char| match code > 1 {
        true => format!("\x1b[1;{code}{c}"),
        false => format!("\x1bO{c}"),
    };
    let esc_prefix = if mods.alt { "\x1b" } else { "" };

    let sequence = match keystroke.key.as_str() {
        "up" => cursor_key('A'),
        "down" => cursor_key('B'),
        "right" => cursor_key('C'),
        "left" => cursor_key('D'),
        "home" => cursor_key('H'),
        "end" => cursor_key('F'),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f1" => function('P'),
        "f2" => function('Q'),
        "f3" => function('R'),
        "f4" => function('S'),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "enter" => format!("{esc_prefix}\r"),
        "tab" if mods.shift => "\x1b[Z".into(),
        "tab" => format!("{esc_prefix}\t"),
        "escape" => "\x1b".into(),
        "backspace" if mods.control => format!("{esc_prefix}\x08"),
        "backspace" => format!("{esc_prefix}\x7f"),
        "space" if mods.control => format!("{esc_prefix}\0"),
        key => {
            if mods.control
                && let Some(byte) = control_byte(key)
            {
                let mut bytes = esc_prefix.as_bytes().to_vec();
                bytes.push(byte);
                return Some(bytes);
            }
            let text = keystroke.key_char.as_deref()?;
            format!("{esc_prefix}{text}")
        }
    };
    Some(sequence.into_bytes())
}

#[cfg(test)]
mod tests {
    use gpui_kit::Modifiers;

    use super::{Keystroke, TermMode, key_to_bytes};

    fn keystroke(key: &str, key_char: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.into(),
            key_char: key_char.map(Into::into),
        }
    }

    fn bytes(keystroke: Keystroke, mode: TermMode) -> Vec<u8> {
        key_to_bytes(&keystroke, mode).expect("key produces input")
    }

    #[test]
    fn printable_and_control_keys() {
        let none = Modifiers::default();
        let ctrl = Modifiers::control();
        let alt = Modifiers::alt();
        assert_eq!(bytes(keystroke("a", Some("a"), none), TermMode::NONE), b"a");
        assert_eq!(bytes(keystroke("c", None, ctrl), TermMode::NONE), b"\x03");
        assert_eq!(
            bytes(keystroke("x", Some("x"), alt), TermMode::NONE),
            b"\x1bx"
        );
        assert_eq!(bytes(keystroke("enter", None, none), TermMode::NONE), b"\r");
        assert_eq!(
            bytes(keystroke("backspace", None, none), TermMode::NONE),
            b"\x7f"
        );
        assert_eq!(
            bytes(keystroke("tab", None, Modifiers::shift()), TermMode::NONE),
            b"\x1b[Z"
        );
    }

    #[test]
    fn cursor_keys_follow_mode_and_modifiers() {
        let none = Modifiers::default();
        assert_eq!(
            bytes(keystroke("up", None, none), TermMode::NONE),
            b"\x1b[A"
        );
        assert_eq!(
            bytes(keystroke("up", None, none), TermMode::APP_CURSOR),
            b"\x1bOA"
        );
        let ctrl = Modifiers::control();
        assert_eq!(
            bytes(keystroke("left", None, ctrl), TermMode::NONE),
            b"\x1b[1;5D"
        );
        assert_eq!(
            bytes(keystroke("pagedown", None, none), TermMode::NONE),
            b"\x1b[6~"
        );
        assert_eq!(
            bytes(keystroke("f1", None, none), TermMode::NONE),
            b"\x1bOP"
        );
    }

    #[test]
    fn function_keys_with_modifiers() {
        let none = Modifiers::default();
        let shift = Modifiers::shift();
        let ctrl = Modifiers::control();
        assert_eq!(
            bytes(keystroke("f1", None, shift), TermMode::NONE),
            b"\x1b[1;2P"
        );
        assert_eq!(
            bytes(keystroke("f4", None, ctrl), TermMode::NONE),
            b"\x1b[1;5S"
        );
        assert_eq!(
            bytes(keystroke("f5", None, none), TermMode::NONE),
            b"\x1b[15~"
        );
        assert_eq!(
            bytes(keystroke("f5", None, shift), TermMode::NONE),
            b"\x1b[15;2~"
        );
        assert_eq!(
            bytes(keystroke("f12", None, ctrl), TermMode::NONE),
            b"\x1b[24;5~"
        );
        assert_eq!(
            bytes(keystroke("f1", None, none), TermMode::APP_CURSOR),
            b"\x1bOP"
        );
    }

    #[test]
    fn ctrl_alt_combinations() {
        let ctrl_alt = Modifiers {
            control: true,
            alt: true,
            ..Default::default()
        };
        let ctrl_alt_bytes = |key| bytes(keystroke(key, None, ctrl_alt), TermMode::NONE);
        assert_eq!(ctrl_alt_bytes("c"), b"\x1b\x03");
        assert_eq!(ctrl_alt_bytes("["), b"\x1b\x1b");
        assert_eq!(ctrl_alt_bytes("space"), b"\x1b\0");
        assert_eq!(ctrl_alt_bytes("backspace"), b"\x1b\x08");
        assert_eq!(ctrl_alt_bytes("up"), b"\x1b[1;7A");
        assert_eq!(ctrl_alt_bytes("delete"), b"\x1b[3;7~");
        assert_eq!(ctrl_alt_bytes("f2"), b"\x1b[1;7Q");
    }
}
