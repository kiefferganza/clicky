use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle, sleep};
use std::time::{Duration, Instant};

use autoclick_core::{Hotkey, HotkeyCallback, HotkeyListener, InputError, Permission};
use evdev::{Device, EventType, KeyCode};

use super::keymap::{HotkeyMatcher, KEY_A, KEY_ENTER};
use super::map_io_error;
use super::mouse::DEVICE_NAME;

const INPUT_DIR: &str = "/dev/input";
const RESCAN_INTERVAL: Duration = Duration::from_secs(2);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

pub fn any_keyboard_readable() -> bool {
    !scan(&HashMap::new()).opened.is_empty()
}

#[derive(Default)]
struct ScanResult {
    opened: Vec<(PathBuf, Device)>,
    denied: bool,
}

/// Open every keyboard under `/dev/input` that is not already in `known`.
fn scan(known: &HashMap<PathBuf, Device>) -> ScanResult {
    let mut result = ScanResult::default();
    let Ok(entries) = std::fs::read_dir(INPUT_DIR) else {
        return result;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_event = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("event"));
        if !is_event || known.contains_key(&path) {
            continue;
        }
        match open_keyboard(&path) {
            Ok(Some(device)) => result.opened.push((path, device)),
            Ok(None) => {}
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => result.denied = true,
            Err(e) => log::debug!("skipping {}: {e}", path.display()),
        }
    }
    result
}

fn open_keyboard(path: &Path) -> io::Result<Option<Device>> {
    let device = Device::open(path)?;
    if device.name() == Some(DEVICE_NAME) {
        return Ok(None);
    }
    let is_keyboard = device
        .supported_keys()
        .is_some_and(|k| k.contains(KeyCode::new(KEY_A)) && k.contains(KeyCode::new(KEY_ENTER)));
    if !is_keyboard {
        return Ok(None);
    }
    device.set_nonblocking(true)?;
    Ok(Some(device))
}

#[derive(Default)]
pub struct EvdevHotkeyListener {
    worker: Option<Worker>,
}

struct Worker {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl HotkeyListener for EvdevHotkeyListener {
    fn register(&mut self, hotkey: Hotkey, on_press: HotkeyCallback) -> Result<(), InputError> {
        self.unregister();
        let matcher = HotkeyMatcher::new(hotkey)
            .ok_or(InputError::Unsupported("hotkey key has no Linux key code"))?;

        let first = scan(&HashMap::new());
        if first.opened.is_empty() && first.denied {
            return Err(InputError::PermissionDenied(Permission::InputGroup));
        }

        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("autoclick-hotkey".into())
            .spawn(move || run(first, matcher, on_press, &thread_stop))
            .map_err(map_io_error)?;
        self.worker = Some(Worker { stop, handle });
        Ok(())
    }

    fn unregister(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Ordering::Relaxed);
            let _ = worker.handle.join();
        }
    }
}

impl Drop for EvdevHotkeyListener {
    fn drop(&mut self) {
        self.unregister();
    }
}

fn run(first: ScanResult, mut matcher: HotkeyMatcher, on_press: HotkeyCallback, stop: &AtomicBool) {
    let mut devices: HashMap<PathBuf, Device> = first.opened.into_iter().collect();
    let mut last_scan = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        if last_scan.elapsed() >= RESCAN_INTERVAL {
            last_scan = Instant::now();
            devices.extend(scan(&devices).opened);
        }

        let mut gone = Vec::new();
        for (path, device) in devices.iter_mut() {
            match device.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        if ev.event_type() == EventType::KEY && matcher.feed(ev.code(), ev.value())
                        {
                            on_press();
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => {
                    log::debug!("dropping {}: {e}", path.display());
                    gone.push(path.clone());
                }
            }
        }
        if !gone.is_empty() {
            for path in gone {
                devices.remove(&path);
            }
            matcher.reset();
        }
        sleep(POLL_INTERVAL);
    }
}
