//! Settings persistence: one pretty-printed JSON file in the OS config dir.
//!
//! Loading never fails: a missing file gives defaults, a corrupt file gives
//! defaults and is renamed to `settings.json.bad`. Each top-level field is
//! parsed on its own, so one malformed field (or a partial nested value such
//! as a Hotkey without `modifiers`) falls back to that field's default
//! without discarding the rest. Unknown fields are ignored.
//!
//! Saving is debounced on a background thread and written atomically
//! (temp file in the same directory, then rename). `Saver::flush` writes any
//! pending value synchronously and is called on exit.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use autoclick_core::Capabilities;
use serde_json::{Map, Value};

use crate::settings::{AppSettings, TargetKind};

const DEBOUNCE: Duration = Duration::from_millis(500);

/// `AUTOCLICK_SETTINGS_PATH` if set, else `<config dir>/auto-click/settings.json`.
pub fn settings_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("AUTOCLICK_SETTINGS_PATH") {
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    dirs::config_dir().map(|d| d.join("auto-click").join("settings.json"))
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Load settings from `path`; see the module docs for the fallback rules.
pub fn load(path: &Path) -> AppSettings {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return AppSettings::default(),
        Err(e) => {
            log::warn!("could not read settings {}: {e}", path.display());
            set_aside(path);
            return AppSettings::default();
        }
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => merge_fields(map, path),
        Ok(_) => {
            log::warn!("settings {} is not a JSON object", path.display());
            set_aside(path);
            AppSettings::default()
        }
        Err(e) => {
            log::warn!("settings {} is not valid JSON: {e}", path.display());
            set_aside(path);
            AppSettings::default()
        }
    }
}

fn set_aside(path: &Path) {
    let bad = sibling(path, ".bad");
    match fs::rename(path, &bad) {
        Ok(()) => log::warn!("kept the unreadable settings file as {}", bad.display()),
        Err(e) => log::warn!("could not move {} aside: {e}", path.display()),
    }
}

/// Start from defaults and accept each stored field only if it parses.
fn merge_fields(stored: Map<String, Value>, path: &Path) -> AppSettings {
    let mut merged = match serde_json::to_value(AppSettings::default()) {
        Ok(Value::Object(m)) => m,
        _ => return AppSettings::default(),
    };
    for (key, value) in stored {
        let Some(slot) = merged.get_mut(&key) else {
            continue; // unknown field
        };
        let previous = std::mem::replace(slot, value);
        if serde_json::from_value::<AppSettings>(Value::Object(merged.clone())).is_err() {
            log::warn!("ignoring invalid `{key}` in {}", path.display());
            merged.insert(key, previous);
        }
    }
    serde_json::from_value(Value::Object(merged)).unwrap_or_default()
}

/// Make loaded settings usable on this platform. If they don't convert to an
/// engine config, fall back field by field (Cursor target, then default
/// interval/jitter, then default stop condition, then everything but the
/// hotkey).
pub fn sanitize(mut s: AppSettings, caps: Capabilities) -> AppSettings {
    let defaults = AppSettings::default();
    if s.to_engine_config(caps).is_ok() {
        return s;
    }
    s.target = TargetKind::Cursor;
    if s.to_engine_config(caps).is_ok() {
        return s;
    }
    s.interval_ms = defaults.interval_ms;
    s.jitter_ms = defaults.jitter_ms;
    if s.to_engine_config(caps).is_ok() {
        return s;
    }
    s.stop = defaults.stop;
    s.stop_clicks = defaults.stop_clicks;
    s.stop_duration_secs = defaults.stop_duration_secs;
    if s.to_engine_config(caps).is_ok() {
        return s;
    }
    AppSettings {
        hotkey: s.hotkey,
        ..defaults
    }
}

/// Atomically write `settings` to `path`, creating the directory if needed.
pub fn write(path: &Path, settings: &AppSettings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)?;
        }
    }
    let mut json = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    json.push('\n');
    let tmp = sibling(path, ".tmp");
    let result = fs::write(&tmp, json).and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

struct Shared {
    path: Option<PathBuf>,
    pending: Mutex<Option<AppSettings>>,
    wake: Condvar,
    /// Serialises writes so the thread and `flush` cannot interleave.
    writing: Mutex<()>,
}

impl Shared {
    fn write_pending(&self) {
        let _guard = self.writing.lock().unwrap();
        let Some(settings) = self.pending.lock().unwrap().take() else {
            return;
        };
        if let Some(path) = &self.path {
            if let Err(e) = write(path, &settings) {
                log::warn!("could not save settings to {}: {e}", path.display());
            }
        }
    }
}

/// Debounced background writer. `path: None` makes it a no-op.
pub struct Saver {
    shared: Arc<Shared>,
}

impl Saver {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self::with_debounce(path, DEBOUNCE)
    }

    fn with_debounce(path: Option<PathBuf>, debounce: Duration) -> Self {
        let shared = Arc::new(Shared {
            path,
            pending: Mutex::new(None),
            wake: Condvar::new(),
            writing: Mutex::new(()),
        });
        if shared.path.is_some() {
            let worker = shared.clone();
            thread::spawn(move || {
                loop {
                    {
                        let mut pending = worker.pending.lock().unwrap();
                        while pending.is_none() {
                            pending = worker.wake.wait(pending).unwrap();
                        }
                    }
                    thread::sleep(debounce);
                    worker.write_pending();
                }
            });
        }
        Self { shared }
    }

    /// Queue `settings` for writing; later calls within the debounce window
    /// replace it.
    pub fn save(&self, settings: AppSettings) {
        if self.shared.path.is_none() {
            return;
        }
        *self.shared.pending.lock().unwrap() = Some(settings);
        self.shared.wake.notify_one();
    }

    /// Write any pending value now.
    pub fn flush(&self) {
        self.shared.write_pending();
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::StopKind;
    use autoclick_core::{ClickKind, Hotkey, Key, Modifiers, MouseButton, Point};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "autoclick-persist-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn custom() -> AppSettings {
        AppSettings {
            interval_ms: 250,
            jitter_ms: 20,
            button: MouseButton::Right,
            kind: ClickKind::Double,
            target: TargetKind::FixedPoint,
            fixed_point: Some(Point { x: 10.5, y: -20.0 }),
            stop: StopKind::AfterClicks,
            stop_clicks: 42,
            stop_duration_secs: 9,
            hotkey: Hotkey {
                key: Key::F(9),
                modifiers: Modifiers {
                    ctrl: true,
                    ..Modifiers::default()
                },
            },
        }
    }

    #[test]
    fn round_trip() {
        let dir = TempDir::new("rt");
        write(&dir.file(), &custom()).unwrap();
        assert_eq!(load(&dir.file()), custom());
        let text = fs::read_to_string(dir.file()).unwrap();
        assert!(text.contains("\n  "), "expected pretty-printed JSON");
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = TempDir::new("missing");
        assert_eq!(load(&dir.file()), AppSettings::default());
        assert!(!dir.file().exists());
    }

    #[test]
    fn corrupt_file_gives_defaults_and_is_kept() {
        let dir = TempDir::new("corrupt");
        fs::write(dir.file(), "{ not json").unwrap();
        assert_eq!(load(&dir.file()), AppSettings::default());
        assert!(!dir.file().exists());
        let bad = dir.0.join("settings.json.bad");
        assert_eq!(fs::read_to_string(bad).unwrap(), "{ not json");
    }

    #[test]
    fn non_object_json_is_treated_as_corrupt() {
        let dir = TempDir::new("array");
        fs::write(dir.file(), "[1,2]").unwrap();
        assert_eq!(load(&dir.file()), AppSettings::default());
        assert!(dir.0.join("settings.json.bad").exists());
    }

    #[test]
    fn file_missing_newer_fields_takes_defaults() {
        let dir = TempDir::new("older");
        fs::write(dir.file(), r#"{"interval_ms": 7, "stop_clicks": 3}"#).unwrap();
        let s = load(&dir.file());
        assert_eq!(s.interval_ms, 7);
        assert_eq!(s.stop_clicks, 3);
        assert_eq!(s.hotkey, Hotkey::default());
        assert_eq!(
            s.stop_duration_secs,
            AppSettings::default().stop_duration_secs
        );
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let dir = TempDir::new("unknown");
        fs::write(
            dir.file(),
            r#"{"interval_ms": 7, "from_the_future": {"a": 1}}"#,
        )
        .unwrap();
        let s = load(&dir.file());
        assert_eq!(s.interval_ms, 7);
        assert!(!dir.0.join("settings.json.bad").exists());
    }

    #[test]
    fn one_bad_field_does_not_lose_the_others() {
        let dir = TempDir::new("badfield");
        fs::write(
            dir.file(),
            r#"{"interval_ms": 7, "hotkey": {"key": "Nope"}, "jitter_ms": "x", "stop_clicks": 5}"#,
        )
        .unwrap();
        let s = load(&dir.file());
        assert_eq!(s.interval_ms, 7);
        assert_eq!(s.stop_clicks, 5);
        assert_eq!(s.hotkey, Hotkey::default());
        assert_eq!(s.jitter_ms, 0);
    }

    #[test]
    fn write_creates_dir_and_leaves_no_temp_file() {
        let dir = TempDir::new("atomic");
        let path = dir
            .0
            .join("nested")
            .join("auto-click")
            .join("settings.json");
        write(&path, &custom()).unwrap();
        write(&path, &AppSettings::default()).unwrap();
        let names: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["settings.json".to_string()]);
        assert_eq!(load(&path), AppSettings::default());
    }

    #[test]
    fn sanitize_falls_back_to_cursor_target() {
        let no_fixed = Capabilities {
            fixed_point: false,
            pointer_position: false,
        };
        let s = sanitize(
            AppSettings {
                interval_ms: 33,
                ..custom()
            },
            no_fixed,
        );
        assert_eq!(s.target, TargetKind::Cursor);
        assert_eq!(s.interval_ms, 33);
        assert_eq!(s.stop_clicks, 42);
    }

    #[test]
    fn sanitize_resets_invalid_numbers_but_keeps_hotkey() {
        let s = AppSettings {
            interval_ms: 0,
            hotkey: custom().hotkey,
            ..Default::default()
        };
        let s = sanitize(s, Capabilities::FULL);
        assert_eq!(s.interval_ms, AppSettings::default().interval_ms);
        assert_eq!(s.hotkey, custom().hotkey);
    }

    #[test]
    fn saver_debounces_and_flush_writes_latest() {
        let dir = TempDir::new("saver");
        let saver = Saver::with_debounce(Some(dir.file()), Duration::from_millis(20));
        saver.save(AppSettings::default());
        saver.save(custom());
        saver.flush();
        assert_eq!(load(&dir.file()), custom());

        let later = AppSettings {
            interval_ms: 999,
            ..Default::default()
        };
        saver.save(later.clone());
        thread::sleep(Duration::from_millis(400));
        assert_eq!(load(&dir.file()), later);
    }

    #[test]
    fn drop_flushes_pending() {
        let dir = TempDir::new("drop");
        {
            let saver = Saver::with_debounce(Some(dir.file()), Duration::from_secs(60));
            saver.save(custom());
        }
        assert_eq!(load(&dir.file()), custom());
    }
}
