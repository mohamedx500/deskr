//! Pure keyboard shortcut parser and global hotkey action identifiers.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Actions bound to global or in-box hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HotkeyAction {
    /// Show or hide all desktop boxes.
    ToggleBoxes,
    /// Launch or focus `--center` Control Center.
    OpenControlCenter,
    /// Focus the in-box instant filter input.
    QuickFilterFocus,
    /// Create a new box at a default position.
    QuickCreateBox,
    /// Open or toggle Deskr's pure-Rust Direct2D Start Launcher (zero `WH_KEYBOARD_LL` hook).
    OpenStartMenu,
}

/// Modifier key bitflags parsed from a chord string (e.g. `"Ctrl+Alt+D"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct HotkeyModifiers {
    /// Control key required.
    pub ctrl: bool,
    /// Alt/Menu key required.
    pub alt: bool,
    /// Shift key required.
    pub shift: bool,
    /// Windows/Super key required.
    pub win: bool,
}

/// Validated platform-independent keyboard shortcut chord.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HotkeyChord {
    /// Required modifier flags.
    pub modifiers: HotkeyModifiers,
    /// Win32-compatible virtual-key code (`'A'..='Z'`, `'0'..='9'`, `0x20`, `0x70..=0x7B`, etc.).
    pub vk: u32,
    /// Canonical normalized string (e.g. `"Ctrl+Alt+D"`).
    pub canonical: String,
}

impl HotkeyChord {
    /// Parses and validates a chord string such as `"Ctrl+Alt+D"` or `"Ctrl+F"`.
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let mut modifiers = HotkeyModifiers::default();
        let mut key_part: Option<&str> = None;
        for token in raw.split('+').map(str::trim).filter(|t| !t.is_empty()) {
            if apply_modifier(token, &mut modifiers) {
                continue;
            }
            if key_part.is_some() {
                return Err(hotkey_err("multiple primary keys in hotkey chord"));
            }
            key_part = Some(token);
        }
        let key_token =
            key_part.ok_or_else(|| hotkey_err("missing primary key in hotkey chord"))?;
        let (vk, canon_key) = parse_primary_key(key_token)?;
        let canonical = format_canonical(modifiers, &canon_key);
        Ok(Self {
            modifiers,
            vk,
            canonical,
        })
    }
}

/// Validates a hotkey chord string without allocating on success beyond parsing.
pub fn validate_hotkey_chord(raw: &str) -> Result<(), CoreError> {
    let _ = HotkeyChord::parse(raw)?;
    Ok(())
}

fn apply_modifier(token: &str, mods: &mut HotkeyModifiers) -> bool {
    if token.eq_ignore_ascii_case("ctrl") || token.eq_ignore_ascii_case("control") {
        mods.ctrl = true;
        true
    } else if token.eq_ignore_ascii_case("alt") {
        mods.alt = true;
        true
    } else if token.eq_ignore_ascii_case("shift") {
        mods.shift = true;
        true
    } else if token.eq_ignore_ascii_case("win") || token.eq_ignore_ascii_case("super") {
        mods.win = true;
        true
    } else {
        false
    }
}

fn parse_primary_key(token: &str) -> Result<(u32, String), CoreError> {
    if token.len() == 1
        && let Some(ch) = token.chars().next()
        && ch.is_ascii_alphanumeric()
    {
        let upper = ch.to_ascii_uppercase();
        return Ok((u32::from(upper as u8), upper.to_string()));
    }
    let upper = token.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F')
        && let Ok(num) = rest.parse::<u32>()
        && (1..=12).contains(&num)
    {
        return Ok((0x70 + (num - 1), format!("F{num}")));
    }
    match upper.as_str() {
        "SPACE" => Ok((0x20, "Space".to_owned())),
        "ENTER" | "RETURN" => Ok((0x0D, "Enter".to_owned())),
        "ESC" | "ESCAPE" => Ok((0x1B, "Escape".to_owned())),
        "TAB" => Ok((0x09, "Tab".to_owned())),
        "BACKSPACE" => Ok((0x08, "Backspace".to_owned())),
        "DELETE" | "DEL" => Ok((0x2E, "Delete".to_owned())),
        _ => Err(hotkey_err("unsupported hotkey key token")),
    }
}

fn format_canonical(mods: HotkeyModifiers, key: &str) -> String {
    let mut parts: Vec<&str> = Vec::with_capacity(5);
    if mods.ctrl {
        parts.push("Ctrl");
    }
    if mods.alt {
        parts.push("Alt");
    }
    if mods.shift {
        parts.push("Shift");
    }
    if mods.win {
        parts.push("Win");
    }
    parts.push(key);
    parts.join("+")
}

fn hotkey_err(reason: &str) -> CoreError {
    CoreError::Validation {
        field: "hotkeys",
        reason: reason.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn parses_default_hotkeys_cleanly() {
        let a = HotkeyChord::parse("ctrl + alt + d").expect("valid");
        assert_eq!(a.canonical, "Ctrl+Alt+D");
        assert_eq!(a.vk, u32::from(b'D'));
        assert!(a.modifiers.ctrl && a.modifiers.alt && !a.modifiers.shift);

        let b = HotkeyChord::parse("Ctrl+Alt+Space").expect("valid");
        assert_eq!(b.vk, 0x20);
        assert_eq!(b.canonical, "Ctrl+Alt+Space");

        let c = HotkeyChord::parse("F2").expect("valid");
        assert_eq!(c.vk, 0x71);
        assert!(HotkeyChord::parse("Ctrl+").is_err());
        assert!(HotkeyChord::parse("Ctrl+A+B").is_err());
    }

    proptest! {
        #[test]
        fn canonical_chord_roundtrips(
            ctrl in any::<bool>(),
            alt in any::<bool>(),
            shift in any::<bool>(),
            win in any::<bool>(),
            ch in prop::sample::select(vec!['A', 'D', 'F', 'N', 'Z', '0', '5', '9']),
        ) {
            let mut s = String::new();
            if ctrl { s.push_str("Ctrl+"); }
            if alt { s.push_str("Alt+"); }
            if shift { s.push_str("Shift+"); }
            if win { s.push_str("Win+"); }
            s.push(ch);
            let parsed = HotkeyChord::parse(&s).expect("valid chord");
            let reparsed = HotkeyChord::parse(&parsed.canonical).expect("canonical reparse");
            prop_assert_eq!(parsed, reparsed);
        }
    }
}
