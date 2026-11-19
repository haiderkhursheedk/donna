use std::cell::RefCell;
use tauri::{Emitter, WebviewWindow};
use windows::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CallNextHookEx, GetAncestor, IsWindowVisible, SetWindowsHookExW, UnhookWindowsHookEx,
        WindowFromPoint, GA_ROOT, GA_ROOTOWNER, HC_ACTION, HHOOK, MSLLHOOKSTRUCT, WH_MOUSE_LL,
        WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
    },
};

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

struct Watch {
    hook: HHOOK,
    hwnd: HWND,
    window: WebviewWindow,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWindowsHookEx(self.hook) };
    }
}

// Only the GUI thread installs the hook, and only while the notch is expanded.
pub fn watch(window: &WebviewWindow, expanded: bool) -> Result<(), String> {
    if !expanded {
        WATCH.with(|state| drop(state.take()));
        return Ok(());
    }
    if WATCH.with(|state| state.borrow().is_some()) {
        return Ok(());
    }

    let hwnd = window.hwnd().map_err(|error| error.to_string())?;
    let module = unsafe { GetModuleHandleW(None) }.map_err(|error| error.to_string())?;
    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), Some(HINSTANCE(module.0)), 0) }
        .map_err(|error| format!("Couldn't enable click-outside dismissal: {error}"))?;
    WATCH.with(|state| state.replace(Some(Watch { hook, hwnd, window: window.clone() })));
    Ok(())
}

unsafe extern "system" fn mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && matches!(message.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN)
        && data.0 != 0
    {
        let point = unsafe { (*(data.0 as *const MSLLHOOKSTRUCT)).pt };
        let window = WATCH.with(|state| {
            let state = state.borrow();
            let watch = state.as_ref()?;
            if !unsafe { IsWindowVisible(watch.hwnd) }.as_bool() {
                return None;
            }
            let target = unsafe { WindowFromPoint(point) };
            // Treat WebView children and owned popups, such as the date picker, as inside.
            let inside = target == watch.hwnd || (!target.0.is_null() && unsafe {
                GetAncestor(target, GA_ROOT) == watch.hwnd
                    || GetAncestor(target, GA_ROOTOWNER) == watch.hwnd
            });
            (!inside).then(|| watch.window.clone())
        });
        if let Some(window) = window {
            let event_window = window.clone();
            let _ = window.run_on_main_thread(move || {
                let _ = event_window.emit_to("notch", "notch-outside-click", ());
            });
        }
    }
    // Keep the click available to the app or desktop underneath the notch.
    unsafe { CallNextHookEx(None, code, message, data) }
}
