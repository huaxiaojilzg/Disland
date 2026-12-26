use super::*;
use crate::capture::Shortcut;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const FIRST: i32 = 0x4d10;

fn modifiers(key: Shortcut) -> u32 {
    (if key.ctrl { MOD_CONTROL } else { 0 })
        | (if key.alt { MOD_ALT } else { 0 })
        | (if key.shift { MOD_SHIFT } else { 0 })
}

pub(super) struct Binding {
    owner: HWND,
    id: i32,
    current: Option<Shortcut>,
}

impl Binding {
    pub fn new(owner: HWND) -> Self {
        Self {
            owner,
            id: FIRST,
            current: None,
        }
    }

    pub fn matches(&self, id: usize, keys: isize) -> bool {
        id == self.id as usize
            && self.current.is_some_and(|chord| {
                ((keys >> 16) & 0xffff) == chord.key as isize
                    && (keys as u32 & 0xffff & !MOD_NOREPEAT) == modifiers(chord)
            })
    }

    pub fn enabled(&self) -> bool {
        self.current.is_some()
    }

    pub fn set(&mut self, next: Option<Shortcut>) -> Result<(), Failure> {
        self.change(next, |owner, id, chord| unsafe {
            if let Some(chord) = chord {
                RegisterHotKey(owner, id, modifiers(chord) | MOD_NOREPEAT, chord.key as u32) != 0
            } else {
                UnregisterHotKey(owner, id) != 0
            }
        })
    }

    fn change(
        &mut self,
        next: Option<Shortcut>,
        mut bind: impl FnMut(HWND, i32, Option<Shortcut>) -> bool,
    ) -> Result<(), Failure> {
        if next == self.current {
            return Ok(());
        }
        let new_id = if self.id == FIRST { FIRST + 1 } else { FIRST };
        if let Some(key) = next
            && (!key.valid() || !bind(self.owner, new_id, next))
        {
            return Err(Failure::Shortcut);
        }
        // Reserve the replacement before releasing a working shortcut.
        if self.current.is_some() && !bind(self.owner, self.id, None) {
            if next.is_some() {
                bind(self.owner, new_id, None);
            }
            return Err(Failure::Shortcut);
        }
        self.id = new_id;
        self.current = next;
        Ok(())
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        let _ = self.set(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_and_conflicting_chords_leave_the_old_binding_live() {
        let mut b = Binding::new(std::ptr::null_mut());
        let a = Shortcut {
            ctrl: true,
            alt: true,
            shift: false,
            key: b'Q',
        };
        let other = Shortcut { key: b'T', ..a };
        b.change(Some(a), |_, _, _| true).unwrap();
        let old_id = b.id;
        assert!(b.change(Some(other), |_, _, key| key.is_none()).is_err());
        assert!(b.matches(
            old_id as usize,
            ((a.key as isize) << 16) | modifiers(a) as isize
        ));
        for key in [44, 91, 123, 0] {
            assert!(
                b.change(Some(Shortcut { key, ..a }), |_, _, _| panic!(
                    "invalid binding"
                ))
                .is_err()
            );
        }
        for key in [b'C', b'S', b'T', b'V', b'X', b'Y', b'Z', b'A'] {
            assert!(
                !Shortcut {
                    key,
                    alt: false,
                    ..a
                }
                .valid()
            );
        }
        assert!(
            !Shortcut {
                key: 0x73,
                ctrl: false,
                ..a
            }
            .valid()
        ); // Alt+F4
        assert!(
            Shortcut {
                key: b'S',
                alt: false,
                shift: true,
                ..a
            }
            .valid()
        );
        let mut calls = Vec::new();
        b.change(Some(other), |_, id, k| {
            calls.push((id, k));
            true
        })
        .unwrap();
        assert_eq!(calls, vec![(b.id, Some(other)), (old_id, None)]);
        b.change(None, |_, _, _| true).unwrap();
        assert!(!b.enabled());
    }
}
