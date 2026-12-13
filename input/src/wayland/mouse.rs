use std::fs::OpenOptions;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

use autoclick_core::{ClickAction, ClickKind, InputError, MouseButton};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode};

use super::keymap::{BTN_LEFT, BTN_MIDDLE, BTN_RIGHT};
use super::map_io_error;

pub const DEVICE_NAME: &str = "autoclick virtual mouse";

/// Compositors take a moment to start listening to a new input device.
const DEVICE_SETTLE: Duration = Duration::from_millis(200);
const DOUBLE_CLICK_GAP: Duration = Duration::from_millis(30);

pub fn uinput_writable() -> bool {
    OpenOptions::new().write(true).open("/dev/uinput").is_ok()
}

#[derive(Default)]
pub struct VirtualMouse {
    device: Mutex<Option<VirtualDevice>>,
}

impl VirtualMouse {
    pub fn click(&self, action: ClickAction) -> Result<(), InputError> {
        let mut guard = self.device.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(create_device()?);
            sleep(DEVICE_SETTLE);
        }
        let device = guard.as_mut().expect("device was just created");
        let code = button_code(action.button);
        let result = match action.kind {
            ClickKind::Single => press_release(device, code),
            ClickKind::Double => press_release(device, code).and_then(|()| {
                sleep(DOUBLE_CLICK_GAP);
                press_release(device, code)
            }),
        };
        result.map_err(|e| {
            *guard = None;
            map_io_error(e)
        })
    }
}

fn button_code(button: MouseButton) -> u16 {
    match button {
        MouseButton::Left => BTN_LEFT,
        MouseButton::Right => BTN_RIGHT,
        MouseButton::Middle => BTN_MIDDLE,
    }
}

fn press_release(device: &mut VirtualDevice, code: u16) -> std::io::Result<()> {
    device.emit(&[InputEvent::new(EventType::KEY.0, code, 1)])?;
    device.emit(&[InputEvent::new(EventType::KEY.0, code, 0)])
}

fn create_device() -> Result<VirtualDevice, InputError> {
    let build = || -> std::io::Result<VirtualDevice> {
        let buttons: AttributeSet<KeyCode> = [
            KeyCode::new(BTN_LEFT),
            KeyCode::new(BTN_RIGHT),
            KeyCode::new(BTN_MIDDLE),
        ]
        .into_iter()
        .collect();
        let axes: AttributeSet<RelativeAxisCode> =
            [RelativeAxisCode::REL_X, RelativeAxisCode::REL_Y]
                .into_iter()
                .collect();
        VirtualDevice::builder()?
            .name(DEVICE_NAME)
            .with_keys(&buttons)?
            .with_relative_axes(&axes)?
            .build()
    };
    build().map_err(map_io_error)
}
