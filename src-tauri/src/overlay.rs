use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::WebviewWindow;

static FULLSCREEN: AtomicBool = AtomicBool::new(false);

pub fn focus_mode() -> bool {
    FULLSCREEN.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub fn watch_fullscreen(window: WebviewWindow) {
    use tauri::Emitter;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};

    let mut previous = foreground_is_fullscreen();
    FULLSCREEN.store(previous, Ordering::Relaxed);
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let fullscreen = foreground_is_fullscreen();
        if fullscreen == previous {
            continue;
        }
        let notch = window.clone();
        if window.run_on_main_thread(move || {
            if let Ok(hwnd) = notch.hwnd() {
                FULLSCREEN.store(fullscreen, Ordering::Relaxed);
                let action = if fullscreen { SW_HIDE } else { SW_SHOWNOACTIVATE };
                let _ = unsafe { ShowWindow(hwnd, action) };
                let _ = notch.emit_to("notch", "notch-focus-mode", fullscreen);
            }
        }).is_err() {
            break;
        }
        previous = fullscreen;
    });
}

#[cfg(not(windows))]
pub fn watch_fullscreen(_window: WebviewWindow) {}

#[cfg(windows)]
fn foreground_is_fullscreen() -> bool {
    use windows::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL},
        UI::WindowsAndMessaging::{
            GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowLongW,
            GetWindowRect, GetWindowThreadProcessId, IsZoomed, GWL_STYLE, WS_CAPTION,
        },
    };

    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() || foreground == GetShellWindow() || foreground == GetDesktopWindow() {
            return false;
        }
        let mut process = 0;
        GetWindowThreadProcessId(foreground, Some(&mut process));
        if process == std::process::id() {
            return false;
        }
        let style = GetWindowLongW(foreground, GWL_STYLE) as u32;
        if IsZoomed(foreground).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0 {
            return false;
        }
        let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut bounds = RECT::default();
        if monitor.0.is_null()
            || !GetMonitorInfoW(monitor, &mut info).as_bool()
            || GetWindowRect(foreground, &mut bounds).is_err()
        {
            return false;
        }
        let screen = info.rcMonitor;
        bounds.left <= screen.left && bounds.top <= screen.top
            && bounds.right >= screen.right && bounds.bottom >= screen.bottom
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Idle,
    Inbox,
    Capture,
    Reminder,
}

pub fn place(window: &WebviewWindow, mode: Mode, activate: bool) -> Result<(), String> {
    let monitor = window.primary_monitor().map_err(|error| error.to_string())?
        .ok_or("No primary display was found.")?;
    let (width, height) = match mode {
        Mode::Idle => (42, 10),
        Mode::Inbox => (416, 378),
        Mode::Capture => (416, 448),
        Mode::Reminder => (416, 222),
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let width = ((f64::from(width) * scale).round() as u32).min(area.size.width) as i32;
    let height = ((f64::from(height) * scale).round() as u32)
        .min(area.size.height.saturating_sub(8)) as i32;
    let x = area.position.x + (area.size.width as i32 - width) / 2;
    let y = area.position.y + (6.0 * scale).round() as i32;
    apply_bounds(window, x, y, width, height)?;
    #[cfg(windows)]
    crate::outside_click::watch(window, !matches!(mode, Mode::Idle))?;
    if activate {
        window.set_focus().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn apply_bounds(window: &WebviewWindow, x: i32, y: i32, width: i32, height: i32) -> Result<(), String> {
    use std::ffi::c_void;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_SHOWWINDOW: u32 = 0x0040;

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }

    let hwnd = window.hwnd().map_err(|error| error.to_string())?.0 as *mut c_void;
    // The HWND comes from this process's Tauri window. Keep passive reminders from taking focus.
    let moved = unsafe {
        SetWindowPos(hwnd, std::ptr::null_mut(), x, y, width, height,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW)
    };
    if moved == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn apply_bounds(window: &WebviewWindow, x: i32, y: i32, width: i32, height: i32) -> Result<(), String> {
    window.set_position(tauri::PhysicalPosition::new(x, y)).map_err(|error| error.to_string())?;
    window.set_size(tauri::PhysicalSize::new(width as u32, height as u32)).map_err(|error| error.to_string())?;
    window.show().map_err(|error| error.to_string())
}

#[cfg(windows)]
pub fn start_voice_typing(window: &WebviewWindow) -> Result<(), String> {
    use windows::Win32::UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
            VIRTUAL_KEY, VK_CONTROL, VK_H, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::GetForegroundWindow,
    };

    let hwnd = window.hwnd().map_err(|error| error.to_string())?;
    if unsafe { GetForegroundWindow() } != hwnd {
        return Err("Focus the commitment field and press Win + H.".into());
    }
    for modifier in [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN] {
        if unsafe { GetAsyncKeyState(i32::from(modifier.0)) } < 0 {
            return Err("Release the modifier keys, then try Voice input again.".into());
        }
    }

    let key = |vk: VIRTUAL_KEY, released| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if released { KEYEVENTF_KEYUP } else { Default::default() },
                ..Default::default()
            },
        },
    };
    let chord = [key(VK_LWIN, false), key(VK_H, false), key(VK_H, true), key(VK_LWIN, true)];
    let size = std::mem::size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(&chord, size) } as usize;
    if sent == chord.len() {
        return Ok(());
    }
    // Release any injected keys if Windows accepted only part of the chord.
    if sent > 0 {
        let releases = if sent == 2 { &chord[2..] } else { &chord[3..] };
        unsafe { SendInput(releases, size) };
    }
    Err("Couldn't open Windows Voice Typing. Press Win + H in the commitment field.".into())
}

#[cfg(not(windows))]
pub fn start_voice_typing(_window: &WebviewWindow) -> Result<(), String> {
    Err("Voice input is available on Windows.".into())
}
