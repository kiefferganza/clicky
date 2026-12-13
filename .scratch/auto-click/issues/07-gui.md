# GUI

Status: resolved
Blocked by: 02

## What

Build the Tauri window in `app`, wired to the engine (issue 02) and the runtime-selected backend.

- Controls: Interval (warning under 10ms), Jitter, mouse button, single/double, Target Mode, Stop Condition with its N or duration, Toggle Hotkey rebinding (default F6).
- Start/Stop button (Start runs the 3s Countdown, shown on screen), live status: state, clicks sent, stop reason.
- Send the window's screen bounds to the engine for the Self-Click Guard, updating on move/resize.
- Disable whatever the backend reports unsupported (Fixed Point, Self-Click Guard, Corner Failsafe) and show the "Wayland: limited safety" note there.
- macOS: blocking permission screen when Accessibility (or Input Monitoring) is missing, with a button that opens System Settings and a check every second.
- Wayland: setup screen when the backend reports the `input` group error, with the commands to fix it.
- Fixed Point picker is issue 08; settings persistence is issue 09. Leave hooks for both.

## Done when

All controls drive a real Click Run through the stub backend from issue 01, and the unsupported-feature and permission screens appear when the backend reports those states (can be forced in the stub).

## Comments

### 2026-12-13

Built the GUI in `app/`: Rust in `src/{main,settings,hotkey,bounds,status}.rs`, plain HTML/CSS/JS in `ui/{index.html,style.css,app.js}` (no bundler, no npm).

- Startup: `detect_platform` -> `backend` (Arc) -> `Engine` -> `hotkey_listener`, registering the Toggle Hotkey (default F6) with a callback calling `engine.toggle()`. The listener is kept in a Mutex so rebinding re-registers. A failed backend shows an error screen; a failed hotkey registration shows an inline message and is retried when permissions are re-checked.
- Commands: `get_init`, `set_config`, `start` (StartSource::Button), `stop`, `get_state`, `set_hotkey`, `recheck_permissions`, `open_permission_settings`. Serialized via app-side DTOs (`AppSettings`, `Status`); no core changes.
- UI polls `get_state` every 100ms: Idle / Starting in N.Ns / Running (clicks) / Stopped (reason, clicks, including Error messages). Form is disabled while a run is active; Start becomes Cancel during Countdown and Stop while running.
- Self-Click Guard bounds: `bounds::window_bounds(platform, pos, size, scale)` (unit-tested). macOS and stub use logical points (physical / scale), Windows and X11 physical pixels, Wayland None. Pushed at startup and on Moved/Resized/ScaleFactorChanged.
- Hotkey capture: JS sends `KeyboardEvent.code` plus modifier flags; `hotkey::parse_hotkey` (unit-tested) accepts F1-F24, A-Z, 0-9. Letters and digits require at least one modifier so a bare typing key can't be bound.
- Validation: interval >= 1ms, jitter >= 0, N >= 1, duration >= 1s, Fixed Point needs capability and a picked point.
- Permission screens: macOS Accessibility/Input Monitoring blocking screen with "Open System Settings"; Linux InputGroup setup screen with the usermod command, udev rule, log out/in, and the "reads every key" statement. Both re-check every second and drop into the main UI when granted. Wayland shows the "Wayland: limited safety" note and disables Fixed Point.

Force screens (stub): `AUTOCLICK_BACKEND=stub` plus `AUTOCLICK_STUB_PERMISSIONS=accessibility` (or `input-monitoring`, `input-group`, comma separated), `AUTOCLICK_STUB_CAPS=wayland`.

Checks: `cargo build --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo fmt --all` pass. Stub launch for 5s in the three modes above started without panics.

Unverified: how the UI looks and behaves in the webview (only `node --check` on the JS and a no-panic launch), real hotkey capture and global hotkey, window-bounds values on a Retina display, Self-Click Guard in practice.

Hooks: issue 08 - `AppSettings.fixed_point: Option<Point>` is already read by `to_engine_config`; the disabled "Pick point" button and `#fixed-point-text` are in `ui/`; add a command that sets `fixed_point` (and hide the row when `fixed_point` capability is false). Issue 09 - `AppSettings` (serde, `#[serde(default)]`) is the single struct to load at `Core::start_up` and save after `set_config` / `set_hotkey`.
