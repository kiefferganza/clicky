# Windows input backend

Status: ready-for-agent
Blocked by: 01
Needs: manual checklist on a real Windows machine

## What

Implement the `input` traits for Windows.

- Click Actions via `SendInput` (left/right/middle, single/double).
- Move the pointer to a Fixed Point before clicking; handle per-monitor DPI so logical coordinates map correctly (declare per-monitor DPI awareness).
- Pointer position and virtual-screen bounds across monitors, including monitors left of or above the primary (negative coordinates).
- Global Toggle Hotkey via `RegisterHotKey`; report a clear error if the key is already taken.

## Manual checklist (real Windows machine)

- [ ] Left, right, middle single clicks land in Notepad / Explorer.
- [ ] Double click selects a word in Notepad.
- [ ] Fixed Point lands correctly on a 150% scaled monitor and on a monitor with negative coordinates.
- [ ] F6 starts and stops a run while another app has focus.
- [ ] Clicks into an elevated window fail silently (expected; documented in issue 10).

## Comments

### 2026-12-13

Built `input/src/windows.rs` (no new dependencies; the existing `windows` 0.61 features were sufficient).

- Clicks: `SendInput` with `MOUSEEVENTF_*DOWN/UP`; double = two down/up pairs in one call. Fixed Point calls `SetCursorPos` first and leaves the pointer there. A short `SendInput` count returns `InputError::Os` (typically UIPI blocking an elevated target).
- DPI: `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)` once when the backend is created; failure (already set) is ignored.
- Coordinate space: `Point`/`Rect` are physical pixels of the virtual screen (origin at the primary monitor's top-left, negative left/above). The picker (issue 08) must produce Fixed Points in this same space.
- `pointer_position` = `GetCursorPos`; `screens` = `EnumDisplayMonitors` + `GetMonitorInfoW` (`rcMonitor`).
- Hotkey: dedicated thread registers with `RegisterHotKey(None, ..)`, runs `GetMessageW`, calls the callback on `WM_HOTKEY`. The registration result is returned synchronously via a channel; `ERROR_HOTKEY_ALREADY_REGISTERED` maps to `InputError::HotkeyTaken`. `unregister` (also on drop) posts `WM_QUIT` and joins the thread. Modifiers map to `MOD_CONTROL/ALT/SHIFT/WIN` plus `MOD_NOREPEAT`; keys F1..F24, A-Z, 0-9 map to VK codes. Out-of-range keys return `Unsupported`.
- Permissions: always Granted (trait default).

Verification: type-checked only (`cargo check` and `cargo clippy --all-targets -D warnings` on `x86_64-pc-windows-msvc`, both clean). Not compiled/linked or run on Windows. Unit tests (key mapping, modifier flags, double-click event count) are windows-gated and have not been run.

Caveats: the whole manual checklist is unrun. Clicks into elevated windows will return an `Os` error rather than fail silently; the engine may want to treat it as non-fatal. Mixed-DPI behaviour of `SetCursorPos` after per-monitor-v2 opt-in needs checking on a 150% monitor. If Tauri's manifest already sets DPI awareness, our call is a no-op.
