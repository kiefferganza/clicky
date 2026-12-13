# macOS input backend

Status: ready-for-agent
Needs: manual checklist on a real Mac
Blocked by: 01

## What

Implement the `input` traits for macOS.

- Click Actions via `CGEvent` (left/right/middle, single/double with the correct click-count field so double clicks register as double).
- Move the pointer to a Fixed Point before clicking.
- Pointer position and screen bounds in global logical coordinates (multi-monitor, Retina).
- Global Toggle Hotkey.
- Permission check: report whether Accessibility (and Input Monitoring, if the hotkey approach needs it) is granted, and expose a call that opens the matching System Settings pane. The GUI uses this for its blocking screen (issue 07).

## Manual checklist (real Mac)

- [ ] Left, right, middle single clicks land in TextEdit / Finder.
- [ ] Double click selects a word in TextEdit.
- [ ] Fixed Point lands correctly on a second monitor and on a Retina display.
- [ ] F6 starts and stops a run while another app has focus.
- [ ] With Accessibility revoked, the permission check reports it missing; granting it is detected without relaunch.

## Comments

2026-12-13: Implemented in `input/src/macos.rs`.

- Clicks: `CGEvent` posted to the HID tap; click-state field set to 1 then 2 for double clicks; middle = `CGMouseButton::Center` with OtherMouseDown/Up. Fixed Point posts a MouseMoved event at the point, then clicks there, leaving the pointer in place. `click` returns `PermissionDenied(Accessibility)` when untrusted.
- `pointer_position` via `CGEvent::new(..).location()`; `screens` from `CGDisplay::active_displays` bounds (global logical points, top-left origin).
- Permissions: Accessibility via `AXIsProcessTrusted`, Input Monitoring via `CGPreflightListenEventAccess` (the listen-only tap needs it). `permissions()` reports both when missing. `open_permission_settings` runs `open x-apple.systempreferences:...?Privacy_Accessibility` / `Privacy_ListenEvent`.
- Hotkey: listen-only `CGEventTap` (Session, KeyDown) on a dedicated thread with its own run loop, polled every 200ms against a stop flag; `unregister` stops and joins it. Matches key code plus exactly the configured modifiers, ignores autorepeat. F1..F20, A-Z and 0-9 are mapped (ANSI virtual key codes); F21..F24 return `Unsupported`. Tap creation failure maps to `PermissionDenied(InputMonitoring)`.
- Build, clippy (-D warnings) and unit tests pass (key-code mapping, modifier matching, URLs). No events were posted or taps installed during tests.

Unverified: the manual checklist above. Caveats: the tap is listen-only, so F6 still reaches the focused app. The tap is not re-enabled if macOS disables it on timeout (callback is trivial, so unlikely). `CGPreflightListenEventAccess` may report a stale value until relaunch on some macOS versions, so "granted without relaunch" needs checking for Input Monitoring. `cargo fmt --all` could not run workspace-wide because another in-progress backend (wayland) had a missing module; macos.rs was formatted with rustfmt directly.
