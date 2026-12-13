use std::sync::Mutex;

use autoclick_core::Point;
use tauri::async_runtime::{Sender, channel};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, State, WebviewUrl, WebviewWindowBuilder,
    Window, WindowEvent,
};

use crate::AppState;

const LABEL_PREFIX: &str = "picker-";

type Outcome = Option<Point>;

#[derive(Default)]
pub struct PickerState {
    pending: Mutex<Option<Sender<Outcome>>>,
}

impl PickerState {
    fn finish(&self, outcome: Outcome) {
        if let Some(tx) = self.pending.lock().unwrap().take() {
            let _ = tx.try_send(outcome);
        }
    }
}

fn close_overlays(app: &AppHandle) {
    for (label, window) in app.webview_windows() {
        if label.starts_with(LABEL_PREFIX) {
            let _ = window.destroy();
        }
    }
}

fn open_overlays(app: &AppHandle) -> Result<(), String> {
    let monitors = app.available_monitors().map_err(|e| e.to_string())?;
    if monitors.is_empty() {
        return Err("No monitors found.".into());
    }
    for (index, monitor) in monitors.iter().enumerate() {
        let scale = monitor.scale_factor();
        let position = monitor.position();
        let size = monitor.size();
        let window = WebviewWindowBuilder::new(
            app,
            format!("{LABEL_PREFIX}{index}"),
            WebviewUrl::App("picker.html".into()),
        )
        .title("Pick Fixed Point")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .visible(false)
        .position(f64::from(position.x) / scale, f64::from(position.y) / scale)
        .inner_size(
            f64::from(size.width) / scale,
            f64::from(size.height) / scale,
        )
        .build()
        .map_err(|e| e.to_string())?;
        let _ = window.set_position(PhysicalPosition::new(position.x, position.y));
        let _ = window.set_size(PhysicalSize::new(size.width, size.height));
        window.show().map_err(|e| e.to_string())?;
        if index == 0 {
            let _ = window.set_focus();
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn pick_fixed_point(
    app: AppHandle,
    state: State<'_, AppState>,
    picker: State<'_, PickerState>,
) -> Result<Outcome, String> {
    let core = state.core()?;
    let caps = core.capabilities();
    if !caps.fixed_point || !caps.pointer_position {
        return Err("Fixed Point is unavailable on this platform.".into());
    }
    if core.engine.state().is_active() {
        return Err("Stop the Click Run before picking a point.".into());
    }
    let (tx, mut rx) = channel(1);
    {
        let mut pending = picker.pending.lock().unwrap();
        if pending.is_some() {
            return Err("A point is already being picked.".into());
        }
        *pending = Some(tx);
    }
    if let Err(e) = open_overlays(&app) {
        picker.finish(None);
        close_overlays(&app);
        return Err(e);
    }
    let outcome = rx.recv().await.flatten();
    close_overlays(&app);
    Ok(outcome)
}

#[tauri::command]
pub fn picker_commit(
    state: State<'_, AppState>,
    picker: State<'_, PickerState>,
) -> Result<(), String> {
    let point = state.core()?.backend.pointer_position();
    picker.finish(point);
    Ok(())
}

#[tauri::command]
pub fn picker_cancel(picker: State<'_, PickerState>) {
    picker.finish(None);
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if window.label().starts_with(LABEL_PREFIX) && matches!(event, WindowEvent::Destroyed) {
        if let Some(picker) = window.try_state::<PickerState>() {
            picker.finish(None);
        }
    }
}
