#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod outside_click;
mod overlay;
mod selection;
mod store;

use serde::Serialize;
use std::sync::Mutex;
use store::{Category, Commitment, Store};
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Emitter, Manager, State, WebviewWindow,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

const CAPTURE_SHORTCUT: &str = "Ctrl+F9";

struct AppState {
    store: Mutex<Result<Store, String>>,
    shortcut_available: bool,
}

impl AppState {
    fn with_store<T>(&self, action: impl FnOnce(&mut Store) -> Result<T, String>) -> Result<T, String> {
        let mut store = self.store.lock().map_err(|_| "The local inbox is busy.")?;
        match &mut *store {
            Ok(store) => action(store),
            Err(error) => Err(error.clone()),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Inbox {
    items: Vec<Commitment>,
    shortcut_available: bool,
    focus_mode: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Resolution {
    items: Vec<Commitment>,
    undo_until: Option<u64>,
}

#[tauri::command]
fn load_inbox(state: State<'_, AppState>) -> Result<Inbox, String> {
    state.with_store(|store| {
        Ok(Inbox {
            items: store.items().to_vec(),
            shortcut_available: state.shortcut_available,
            focus_mode: overlay::focus_mode(),
        })
    })
}

#[tauri::command]
fn save_commitment(
    state: State<'_, AppState>,
    text: String,
    due_at: u64,
    category: Option<Category>,
) -> Result<Vec<Commitment>, String> {
    state.with_store(|store| {
        store.add(text, due_at, category.unwrap_or_default())?;
        Ok(store.items().to_vec())
    })
}

#[tauri::command]
fn edit_commitment(
    state: State<'_, AppState>,
    id: String,
    text: String,
    due_at: u64,
    category: Option<Category>,
) -> Result<Vec<Commitment>, String> {
    state.with_store(|store| {
        store.edit(&id, text, due_at, category)?;
        Ok(store.items().to_vec())
    })
}

#[tauri::command]
fn resolve_commitment(
    state: State<'_, AppState>,
    id: String,
    snooze: bool,
) -> Result<Resolution, String> {
    state.with_store(|store| {
        let undo_until = store.resolve(&id, snooze)?;
        Ok(Resolution { items: store.items().to_vec(), undo_until })
    })
}

#[tauri::command]
fn undo_completion(state: State<'_, AppState>, id: String) -> Result<Vec<Commitment>, String> {
    state.with_store(|store| {
        store.undo(&id)?;
        Ok(store.items().to_vec())
    })
}

#[tauri::command]
fn set_notch(window: WebviewWindow, mode: overlay::Mode, activate: bool) -> Result<(), String> {
    if overlay::focus_mode() {
        return Ok(());
    }
    overlay::place(&window, mode, activate)
}

#[tauri::command]
fn start_voice_typing(window: WebviewWindow) -> Result<(), String> {
    overlay::start_voice_typing(&window)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            let _ = app.emit_to("notch", "notch-action", "inbox");
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| {
                    if event.state() == ShortcutState::Pressed && !overlay::focus_mode() {
                        selection::capture(app.clone());
                    }
                })
                .build(),
        )
        .setup(|app| {
            let storage = app.path().app_local_data_dir().map_err(|error| error.to_string())
                .and_then(|path| Store::open(path.join("commitments.json"))
                    .map_err(|error| format!("Could not open the local inbox: {error}")));
            app.manage(AppState {
                store: Mutex::new(storage),
                shortcut_available: app.global_shortcut().register(CAPTURE_SHORTCUT).is_ok(),
            });

            let inbox = MenuItem::with_id(app, "inbox", "Open inbox", true, None::<&str>)?;
            let capture = MenuItem::with_id(app, "capture", "New commitment", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Nudge Notch", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&inbox, &capture, &quit])?;
            let icon = app.default_window_icon().expect("Bundled app icon").clone();
            TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Nudge Notch")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "inbox" => { let _ = app.emit_to("notch", "notch-action", "inbox"); }
                    "capture" => { let _ = app.emit_to("notch", "notch-action", "capture"); }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            if let Some(window) = app.get_webview_window("notch") {
                overlay::watch_fullscreen(window);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_inbox, save_commitment, edit_commitment, resolve_commitment, undo_completion,
            set_notch, start_voice_typing
        ])
        .run(tauri::generate_context!())
        .expect("could not start Nudge Notch");
}
