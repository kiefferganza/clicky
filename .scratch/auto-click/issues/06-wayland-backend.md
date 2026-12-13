# Linux Wayland backend (uinput + evdev)

Status: ready-for-agent
Blocked by: 01

## What

Implement the `input` traits for Wayland, per ADR-0002.

- Create a virtual `uinput` mouse device and send Click Actions through it (left/right/middle, single/double). Cursor Target Mode only.
- Capabilities report: Fixed Point, Self-Click Guard and Corner Failsafe unsupported; pointer position unknown.
- Toggle Hotkey: read key events from every keyboard under `/dev/input/event*` via `evdev`, without grabbing them (other apps still receive the keys). Pick up keyboards plugged in after launch.
- When `/dev/uinput` or `/dev/input` cannot be opened, return a specific "not in input group" error so the GUI can show setup instructions instead of failing silently.

## Manual checklist (real Wayland session, GNOME and KDE if possible)

- [ ] Left, right, middle single clicks land in native Wayland apps and in XWayland apps.
- [ ] Double click selects a word.
- [ ] F6 starts and stops a run while another app has focus.
- [ ] A user outside the `input` group sees the setup error, and it works after joining the group and logging back in.
- [ ] A keyboard plugged in after launch triggers the hotkey.

Needs: manual checklist on a real Wayland session

## Comments

### 2026-12-13

Built the Wayland backend in `input/src/wayland.rs` plus `input/src/wayland/{mouse,hotkey,keymap}.rs`.

- Clicks: one virtual uinput mouse (BTN_LEFT/RIGHT/MIDDLE plus REL_X/REL_Y) created lazily on the first click, then kept for the backend's lifetime behind a Mutex; 200ms settle sleep after creation. Press and release are separate emits (each followed by SYN_REPORT); double click is two pairs 30ms apart. The device is dropped and recreated if an emit fails.
- Capabilities are `WAYLAND_CAPABILITIES`; Fixed Point returns `Unsupported`; pointer position `None`; screens empty.
- `permissions()` reports `Missing([InputGroup])` unless `/dev/uinput` opens for writing and at least one keyboard under `/dev/input/event*` opens. `backend()` always succeeds so the GUI can show setup. EACCES/EPERM map to `PermissionDenied(InputGroup)`.
- Hotkey: a dedicated thread opens every event device that supports KEY_A and KEY_ENTER (skipping our own virtual device), reads non-blocking without grabbing, polls every 10ms and rescans `/dev/input` every 2s for hotplugged keyboards. Fires on key-down (value 1) when held modifiers match exactly (left/right Ctrl/Alt/Shift/Meta). `register` returns `PermissionDenied(InputGroup)` when devices exist but none can be opened. `unregister`/drop stops and joins the thread.
- Pure logic (key code mapping F1..F24, letters, digits; modifier tracking and matching) lives in `keymap.rs` with unit tests.

Caveats:
- Type-checked and clippy-checked only for `x86_64-unknown-linux-gnu`; never run on Wayland. The unit tests compile for linux but could not be executed on this Mac.
- If a keyboard is unplugged while a modifier is held, modifier state is reset; if the hotkey thread starts with a permission-denied device alongside readable ones, the denied ones are silently skipped.
- A rescan retries denied devices every 2s (cheap, but repeated failed opens).
- After a SYN_DROPPED resync, evdev may inject synthetic key-down events for held keys, which could cause a spurious hotkey trigger (not guarded).
