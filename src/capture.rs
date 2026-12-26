//! Persistent capture preferences. Pixels and edits never go through Settings.
use serde::{Deserialize, Serialize};

#[cfg(any(windows, test))]
pub mod document;
#[cfg(any(windows, test))]
pub mod geometry;
#[cfg(any(windows, test))]
pub mod pixels;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: u8,
}

impl Shortcut {
    pub fn valid(self) -> bool {
        // Only modified letters, digits and F1..F11. No Win key, Print Screen,
        // debugger hotkey or unmodified text input, even from a damaged file.
        // A registered combination is consumed even in our own editor. Keep
        // the editor, text field and standard window close shortcuts usable.
        let editing = self.ctrl
            && !self.alt
            && (self.key == b'Z' || !self.shift && b"ACSTVXY".contains(&self.key));
        let close = self.alt && !self.ctrl && self.key == 0x73;
        !editing
            && !close
            && (self.ctrl || self.alt)
            && (self.key.is_ascii_uppercase()
                || self.key.is_ascii_digit()
                || (112..=122).contains(&self.key))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub shortcut: Option<Shortcut>,
    pub delay: u8,
    pub exclude_history: bool,
    pub show_button: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            shortcut: None,
            delay: 0,
            exclude_history: true,
            show_button: true,
        }
    }
}

impl Preferences {
    pub fn valid(self) -> bool {
        matches!(self.delay, 0 | 3 | 5) && self.shortcut.is_none_or(Shortcut::valid)
    }
}
