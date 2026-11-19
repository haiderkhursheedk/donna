use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter};

static CAPTURING: AtomicBool = AtomicBool::new(false);

pub fn capture(app: AppHandle) {
    if CAPTURING.swap(true, Ordering::AcqRel) {
        return;
    }
    let fallback = app.clone();
    if std::thread::Builder::new()
        .name("capture-selection".into())
        .spawn(move || {
            let text = selected_text();
            let _ = app.emit_to("notch", "notch-selection", text);
            CAPTURING.store(false, Ordering::Release);
        })
        .is_err()
    {
        CAPTURING.store(false, Ordering::Release);
        let _ = fallback.emit_to("notch", "notch-action", "capture");
    }
}

#[cfg(windows)]
fn selected_text() -> Option<String> {
    use windows::{
        core::Interface,
        Win32::{
            System::Com::{
                CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
                COINIT_MULTITHREADED,
            },
            UI::Accessibility::{
                CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationTextPattern,
                UIA_TextPatternId,
            },
        },
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    // The dedicated thread owns this COM apartment and all UI Automation interfaces.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Ok(settings) = automation.cast::<IUIAutomation2>() {
            let _ = settings.SetConnectionTimeout(600);
            let _ = settings.SetTransactionTimeout(600);
        }
        let mut element = automation.GetFocusedElement().ok()?;
        let process = element.CurrentProcessId().ok()?;
        if process as u32 == std::process::id() {
            return None;
        }
        let walker = automation.RawViewWalker().ok()?;
        // Browsers sometimes put their text pattern on the focused element's document ancestor.
        for _ in 0..8 {
            if element.CurrentProcessId().ok()? != process
                || element.CurrentIsPassword().ok()?.as_bool()
            {
                return None;
            }
            if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            {
                let ranges = pattern.GetSelection().ok()?;
                if ranges.Length().ok()? > 0 {
                    let text = ranges.GetElement(0).ok()?.GetText(1000).ok()?.to_string();
                    let text = text.trim();
                    if !text.is_empty() {
                        return Some(text.into());
                    }
                }
            }
            element = walker.GetParentElement(&element).ok()?;
        }
        None
    }
}

#[cfg(not(windows))]
fn selected_text() -> Option<String> {
    None
}
