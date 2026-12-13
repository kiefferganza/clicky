#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bounds;
mod hotkey;
mod persist;
mod picker;
mod settings;
mod status;

use std::sync::{Arc, Mutex};

use autoclick_core::{
    Capabilities, Engine, Hotkey, HotkeyListener, InputBackend, InputError, Modifiers, Permission,
    PermissionStatus, StartSource, SystemClock,
};
use autoclick_input::Platform;
use serde::Serialize;
use tauri::{Manager, State, WindowEvent};

use settings::AppSettings;
use status::Status;

struct Core {
    platform: Platform,
    backend: Arc<dyn InputBackend>,
    engine: Arc<Engine>,
    listener: Mutex<Option<Box<dyn HotkeyListener>>>,
    settings: Mutex<AppSettings>,
    hotkey_error: Mutex<Option<String>>,
    saver: persist::Saver,
}

struct AppState(Result<Core, String>);

impl AppState {
    fn core(&self) -> Result<&Core, String> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

impl Core {
    fn start_up(platform: Platform) -> Result<Self, InputError> {
        let backend: Arc<dyn InputBackend> = Arc::from(autoclick_input::backend(platform)?);
        let engine = Arc::new(Engine::new(backend.clone(), Arc::new(SystemClock::new())));
        let path = persist::settings_path();
        let loaded = path.as_deref().map(persist::load).unwrap_or_default();
        let settings = persist::sanitize(loaded, backend.capabilities());
        if let Ok(config) = settings.to_engine_config(backend.capabilities()) {
            engine.configure(config);
        }
        let core = Self {
            platform,
            backend,
            engine,
            listener: Mutex::new(None),
            settings: Mutex::new(settings.clone()),
            hotkey_error: Mutex::new(None),
            saver: persist::Saver::new(path),
        };
        core.try_register_hotkey(settings.hotkey);
        Ok(core)
    }

    fn register_hotkey(&self, hotkey: Hotkey) -> Result<(), InputError> {
        let mut slot = self.listener.lock().unwrap();
        if slot.is_none() {
            *slot = Some(autoclick_input::hotkey_listener(self.platform)?);
        }
        let engine = self.engine.clone();
        let listener = slot.as_mut().expect("listener was just created");
        listener.register(hotkey, Box::new(move || engine.toggle()))
    }

    fn try_register_hotkey(&self, hotkey: Hotkey) {
        let result = self.register_hotkey(hotkey);
        if let Err(e) = &result {
            log::warn!("could not register Toggle Hotkey: {e}");
        }
        *self.hotkey_error.lock().unwrap() = result.err().map(|e| e.to_string());
    }

    fn capabilities(&self) -> Capabilities {
        self.backend.capabilities()
    }

    fn push_window_bounds(&self, window: &tauri::Window) {
        let rect = if self.capabilities().pointer_position {
            match (window.outer_position(), window.outer_size()) {
                (Ok(pos), Ok(size)) => bounds::window_bounds(
                    self.platform,
                    (pos.x, pos.y),
                    (size.width, size.height),
                    window.scale_factor().unwrap_or(1.0),
                ),
                _ => None,
            }
        } else {
            None
        };
        self.engine.set_app_window_bounds(rect);
    }
}

#[derive(Serialize)]
struct InitInfo {
    platform: String,
    capabilities: Capabilities,
    permissions: PermissionStatus,
    settings: AppSettings,
    hotkey_label: String,
    hotkey_error: Option<String>,
}

#[tauri::command]
fn get_init(state: State<'_, AppState>) -> Result<InitInfo, String> {
    let core = state.core()?;
    let settings = core.settings.lock().unwrap().clone();
    Ok(InitInfo {
        platform: format!("{:?}", core.platform),
        capabilities: core.capabilities(),
        permissions: core.backend.permissions(),
        hotkey_label: hotkey::format_hotkey(&settings.hotkey),
        hotkey_error: core.hotkey_error.lock().unwrap().clone(),
        settings,
    })
}

#[tauri::command]
fn set_config(mut settings: AppSettings, state: State<'_, AppState>) -> Result<(), String> {
    let core = state.core()?;
    let config = settings.to_engine_config(core.capabilities())?;
    let mut stored = core.settings.lock().unwrap();
    settings.hotkey = stored.hotkey;
    core.engine.configure(config);
    *stored = settings;
    core.saver.save(stored.clone());
    Ok(())
}

#[tauri::command]
fn start(state: State<'_, AppState>) -> Result<bool, String> {
    let core = state.core()?;
    let config = core
        .settings
        .lock()
        .unwrap()
        .to_engine_config(core.capabilities())?;
    core.engine.configure(config);
    Ok(core.engine.start(StartSource::Button))
}

#[tauri::command]
fn stop(state: State<'_, AppState>) -> Result<(), String> {
    state.core()?.engine.stop();
    Ok(())
}

#[tauri::command]
fn get_state(state: State<'_, AppState>) -> Result<Status, String> {
    Ok(status::describe(&state.core()?.engine.state()))
}

#[tauri::command]
fn set_hotkey(
    code: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
    meta: bool,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let core = state.core()?;
    let new = hotkey::parse_hotkey(
        &code,
        Modifiers {
            ctrl,
            alt,
            shift,
            meta,
        },
    )?;
    let mut settings = core.settings.lock().unwrap();
    let old = settings.hotkey;
    if let Err(e) = core.register_hotkey(new) {
        match core.register_hotkey(old) {
            Ok(()) => *core.hotkey_error.lock().unwrap() = None,
            Err(restore) => *core.hotkey_error.lock().unwrap() = Some(restore.to_string()),
        }
        return Err(e.to_string());
    }
    *core.hotkey_error.lock().unwrap() = None;
    settings.hotkey = new;
    core.saver.save(settings.clone());
    Ok(hotkey::format_hotkey(&new))
}

#[tauri::command]
fn recheck_permissions(state: State<'_, AppState>) -> Result<PermissionStatus, String> {
    let core = state.core()?;
    let permissions = core.backend.permissions();
    let failed = core.hotkey_error.lock().unwrap().is_some();
    if permissions == PermissionStatus::Granted && failed {
        let hotkey = core.settings.lock().unwrap().hotkey;
        core.try_register_hotkey(hotkey);
    }
    Ok(permissions)
}

#[tauri::command]
fn open_permission_settings(
    permission: Permission,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .core()?
        .backend
        .open_permission_settings(permission)
        .map_err(|e| e.to_string())
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let platform = autoclick_input::detect_platform();
    let core =
        Core::start_up(platform).map_err(|e| format!("Could not start the input backend: {e}"));
    if let Err(e) = &core {
        log::error!("{e}");
    } else {
        log::info!("input backend: {platform:?}");
    }

    tauri::Builder::default()
        .manage(AppState(core))
        .manage(picker::PickerState::default())
        .setup(|app| {
            let state = app.state::<AppState>();
            if let (Ok(core), Some(window)) = (state.core(), app.get_webview_window("main")) {
                core.push_window_bounds(&window.as_ref().window());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            picker::on_window_event(window, event);
            if window.label() == "main"
                && matches!(
                    event,
                    WindowEvent::Moved(_)
                        | WindowEvent::Resized(_)
                        | WindowEvent::ScaleFactorChanged { .. }
                )
            {
                if let Some(state) = window.try_state::<AppState>() {
                    if let Ok(core) = state.core() {
                        core.push_window_bounds(window);
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_init,
            set_config,
            start,
            stop,
            get_state,
            set_hotkey,
            recheck_permissions,
            open_permission_settings,
            picker::pick_fixed_point,
            picker::picker_commit,
            picker::picker_cancel
        ])
        .build(tauri::generate_context!())
        .expect("error while building Auto Click")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(core) = state.core() {
                        core.saver.flush();
                    }
                }
            }
        });
}
