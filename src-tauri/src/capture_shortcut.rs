use std::cell::RefCell;
use tauri::AppHandle;
use windows::Win32::{
    Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            VK_CONTROL, VK_LCONTROL, VK_LSHIFT, VK_RCONTROL, VK_RSHIFT, VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK,
            KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, WH_KEYBOARD_LL,
        },
    },
};

const CTRL: [usize; 3] = [
    VK_CONTROL.0 as usize,
    VK_LCONTROL.0 as usize,
    VK_RCONTROL.0 as usize,
];
const SHIFT: [usize; 3] = [
    VK_SHIFT.0 as usize,
    VK_LSHIFT.0 as usize,
    VK_RSHIFT.0 as usize,
];

struct Chord {
    down: [bool; 256],
    overlapped: bool,
    blocked: bool,
}

impl Chord {
    const fn new() -> Self {
        Self {
            down: [false; 256],
            overlapped: false,
            blocked: false,
        }
    }

    fn key(&mut self, key: usize, down: bool) -> bool {
        let Some(pressed) = self.down.get_mut(key) else {
            return false;
        };
        *pressed = down;

        let ctrl = CTRL.iter().any(|&key| self.down[key]);
        let shift = SHIFT.iter().any(|&key| self.down[key]);
        if !ctrl && !shift {
            let activate = self.overlapped && !self.blocked;
            self.overlapped = false;
            self.blocked = false;
            return activate;
        }

        if down && !is_modifier(key) {
            self.blocked = true;
        }
        if ctrl && shift && !self.overlapped {
            self.overlapped = true;
            self.blocked |= self
                .down
                .iter()
                .enumerate()
                .any(|(key, &down)| down && !is_modifier(key));
        }
        false
    }
}

fn is_modifier(key: usize) -> bool {
    CTRL.contains(&key) || SHIFT.contains(&key)
}

thread_local! {
    static SHORTCUT: RefCell<Option<Shortcut>> = const { RefCell::new(None) };
}

struct Shortcut {
    hook: HHOOK,
    app: AppHandle,
    chord: Chord,
}

impl Drop for Shortcut {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.hook) };
    }
}

pub fn install(app: &AppHandle) -> windows::core::Result<()> {
    let module = unsafe { GetModuleHandleW(None)? };
    let hook =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), Some(HINSTANCE(module.0)), 0)? };
    SHORTCUT.with(|state| {
        state.replace(Some(Shortcut {
            hook,
            app: app.clone(),
            chord: Chord::new(),
        }))
    });
    Ok(())
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data.0 != 0 {
        let event = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        if !event.flags.contains(LLKHF_INJECTED) {
            let app = SHORTCUT.with(|state| {
                let mut state = state.borrow_mut();
                let shortcut = state.as_mut()?;
                let pressed = !event.flags.contains(LLKHF_UP);
                shortcut
                    .chord
                    .key(event.vkCode as usize, pressed)
                    .then(|| shortcut.app.clone())
            });
            if let Some(app) = app {
                let capture_app = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if !crate::overlay::focus_mode() {
                        crate::selection::capture(capture_app);
                    }
                });
            }
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_once_after_both_modifiers_are_released_in_either_order() {
        for (first, second) in [(CTRL[1], SHIFT[2]), (SHIFT[1], CTRL[2])] {
            let mut chord = Chord::new();
            assert!(!chord.key(first, true));
            assert!(!chord.key(second, true));
            assert!(!chord.key(second, true));
            assert!(!chord.key(first, false));
            assert!(chord.key(second, false));
            assert!(!chord.key(second, false));
        }
    }

    #[test]
    fn ignores_larger_shortcuts_and_preheld_keys() {
        const S: usize = b'S' as usize;
        let (ctrl, shift) = (CTRL[1], SHIFT[1]);
        for keys in [
            [
                (ctrl, true),
                (shift, true),
                (S, true),
                (S, false),
                (shift, false),
                (ctrl, false),
            ],
            [
                (S, true),
                (ctrl, true),
                (shift, true),
                (S, false),
                (ctrl, false),
                (shift, false),
            ],
            [
                (ctrl, true),
                (S, true),
                (S, false),
                (shift, true),
                (ctrl, false),
                (shift, false),
            ],
        ] {
            let mut chord = Chord::new();
            for (key, pressed) in keys {
                assert!(!chord.key(key, pressed));
            }
        }
    }
}
