mod api;
mod badge;
mod credentials;
mod notifications;
mod oauth_runtime;
mod paths;
mod send_queue;
mod state;
mod sync_runtime;

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

use state::AppState;
use sync_runtime::SyncSupervisor;

/// User-facing application settings persisted as `settings.json` in the app config dir.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    /// When true, clicking the window close button hides to the tray instead of quitting.
    pub close_to_tray: bool,
    /// List density: `comfortable` (88px row) or `compact` (64px row).
    #[serde(default = "default_density")]
    pub density: String,
    /// Reading pane width: `normal` (760px), `wide` (1080px) or `full`.
    #[serde(default = "default_reading_width")]
    pub reading_width: String,
}

fn default_density() -> String {
    "comfortable".to_string()
}

fn default_reading_width() -> String {
    "normal".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            density: default_density(),
            reading_width: default_reading_width(),
        }
    }
}

struct SettingsState(Mutex<AppSettings>);

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("settings.json"))
}

fn load_settings(app: &AppHandle) -> AppSettings {
    let Some(path) = settings_path(app) else {
        return AppSettings::default();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_settings(app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    let Some(path) = settings_path(app) else {
        return Err("cannot resolve app config dir".into());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|err| err.to_string())?;
    std::fs::write(path, json).map_err(|err| err.to_string())
}

#[tauri::command]
fn get_settings(state: State<'_, SettingsState>) -> AppSettings {
    state
        .0
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn set_close_to_tray(
    app: AppHandle,
    state: State<'_, SettingsState>,
    enabled: bool,
) -> Result<AppSettings, String> {
    let next = {
        let mut guard = state.0.lock().map_err(|err| err.to_string())?;
        guard.close_to_tray = enabled;
        guard.clone()
    };
    save_settings(&app, &next)?;
    Ok(next)
}

#[tauri::command]
fn set_appearance(
    app: AppHandle,
    state: State<'_, SettingsState>,
    density: String,
    reading_width: String,
) -> Result<AppSettings, String> {
    let density = if density == "compact" {
        "compact"
    } else {
        "comfortable"
    };
    let reading_width = match reading_width.as_str() {
        "wide" => "wide",
        "full" => "full",
        _ => "normal",
    };
    let next = {
        let mut guard = state.0.lock().map_err(|err| err.to_string())?;
        guard.density = density.to_string();
        guard.reading_width = reading_width.to_string();
        guard.clone()
    };
    save_settings(&app, &next)?;
    Ok(next)
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cli_args: Vec<String> = std::env::args().collect();
    tauri::Builder::default()
        // Must be registered first: a second launch focuses the existing window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            app.manage(SettingsState(Mutex::new(load_settings(&handle))));

            // Local data directory: `--data-dir` override (portable mode), else
            // the platform app data directory.
            let default_dir = handle
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("senara-mail-data"));
            let data_dir = paths::resolve_data_dir(&cli_args, &default_dir);
            std::fs::create_dir_all(&data_dir)?;
            let blob_dir = data_dir.join("blobs");
            std::fs::create_dir_all(&blob_dir)?;
            let store = mail_store::Store::open(&data_dir.join("mail.db"))
                .map_err(|err| std::io::Error::other(format!("无法打开本地数据库：{err}")))?;

            app.manage(AppState {
                store: Mutex::new(store),
                data_dir,
                blob_dir,
                supervisor: SyncSupervisor::default(),
                body_fetch: tokio::sync::Mutex::new(()),
                oauth_tokens: Mutex::new(std::collections::HashMap::new()),
            });

            // Resume syncing every stored account (tasks without a stored
            // credential stop themselves with an `error` state).
            let account_ids: Vec<i64> = {
                let state = app.state::<AppState>();
                let store = state
                    .store
                    .lock()
                    .map_err(|_| std::io::Error::other("本地存储锁异常"))?;
                store
                    .list_accounts()
                    .map(|accounts| accounts.into_iter().map(|account| account.id).collect())
                    .unwrap_or_default()
            };
            for account_id in account_ids {
                app.state::<AppState>()
                    .supervisor
                    .start(&handle, account_id);
            }

            let show_item = MenuItem::with_id(
                app,
                "show",
                "显示主窗口 / Show Senara Mail",
                true,
                None::<&str>,
            )?;
            let settings_item =
                MenuItem::with_id(app, "settings", "设置 / Settings", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit_item =
                MenuItem::with_id(app, "quit", "退出 / Quit", true, Some("CmdOrCtrl+Q"))?;
            let menu =
                Menu::with_items(app, &[&show_item, &settings_item, &separator, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .tooltip("Senara Mail");
            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            tray_builder
                .on_menu_event(|app_handle, event| match event.id().as_ref() {
                    "show" => show_main_window(app_handle),
                    "settings" => {
                        show_main_window(app_handle);
                        let _ = app_handle.emit("senara://navigate", "settings");
                    }
                    "quit" => app_handle.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            // Start the scheduled / undo-send delivery worker.
            send_queue::start(&handle);

            // Paint the initial unread state on the tray, title and taskbar.
            badge::refresh(&handle);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let close_to_tray = window
                    .state::<SettingsState>()
                    .0
                    .lock()
                    .map(|guard| guard.close_to_tray)
                    .unwrap_or(true);
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            set_close_to_tray,
            set_appearance,
            quit_app,
            api::list_accounts,
            api::add_account,
            api::remove_account,
            api::list_folders,
            api::list_messages,
            api::list_thread_messages,
            api::get_message,
            api::get_message_body,
            api::search_messages,
            api::set_message_flags,
            api::sync_account,
            api::provider_presets,
            api::guess_provider,
            oauth_runtime::get_oauth_config,
            oauth_runtime::set_oauth_config,
            oauth_runtime::oauth_providers,
            oauth_runtime::start_oauth_login,
            oauth_runtime::reauth_oauth,
            api::list_attachments,
            api::get_attachment_data,
            api::send_message,
            api::save_draft,
            api::unread_counts,
            api::set_ui_language,
            api::get_features,
            api::set_feature,
            api::list_rules,
            api::add_rule,
            api::set_rule_enabled,
            api::delete_rule,
            api::get_pattern_list,
            api::set_pattern_list,
            api::cancel_pending_send,
            api::get_compose_settings,
            api::set_compose_settings,
            api::list_contacts,
            api::list_saved_searches,
            api::add_saved_search,
            api::delete_saved_search,
            api::get_shortcuts,
            api::set_shortcuts,
            api::export_message
        ])
        .run(tauri::generate_context!())
        .expect("error while running Senara Mail");
}
