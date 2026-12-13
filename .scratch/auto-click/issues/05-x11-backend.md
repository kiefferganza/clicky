# Linux X11 input backend

Status: ready-for-agent
Blocked by: 01

## What

Implement the `input` traits for X11.

- Click Actions via XTest (left/right/middle, single/double).
- Move the pointer to a Fixed Point before clicking.
- Pointer position and root-window bounds.
- Global Toggle Hotkey via an X key grab, ignoring NumLock/CapsLock modifier state.

## Manual checklist (real X11 session, e.g. Xfce or GNOME on Xorg)

- [ ] Left, right, middle single clicks land in a text editor / file manager.
- [ ] Double click selects a word.
- [ ] Fixed Point lands correctly with two monitors.
- [ ] F6 starts and stops a run while another app has focus, with NumLock on and off.

## Comments

### 2026-12-13

Built `input/src/x11.rs` on x11rb (`RustConnection`, pure Rust).

- Clicks: XTest `fake_input` button press/release (1/2/3), flushed after each event; double click is two pairs. Fixed Point uses `warp_pointer` on the root window and leaves the pointer there.
- `pointer_position` via `query_pointer` on root; `screens` via RandR `get_monitors`, falling back to root geometry.
- Hotkey: `grab_key` on root for each of base, +CapsLock, +NumLock, +both, so lock state is ignored. Key to keysym to keycode via `get_keyboard_mapping`. Grab `BadAccess` maps to `HotkeyTaken`. Event loop runs on its own thread and connection; `unregister` sends a ClientMessage to a 1x1 input-only window to wake and join it, and closing the connection releases the grabs. Key auto-repeat (release+press pairs with equal timestamps) is swallowed so holding the key fires once.
- No DISPLAY or no XTEST gives `InputError::Os` with a clear message. Permissions always Granted.
- Unit tests cover keysym mapping, modifier masks, lock-variant expansion and keycode lookup. They sit inside the linux-only module, so they compile with `--target x86_64-unknown-linux-gnu` but do not run on macOS.

Status: type-checked and clippy-clean only. Not run on X11.

Caveats:
- Auto-repeat suppression relies on the repeat press already being queued when the release is read; a rare race could fire twice.
- Keys are looked up in the current layout (unshifted column first); a key absent from the layout returns `InputError::Os`.
- Keyboard layout changes after `register` are not picked up until re-registered.
- Fixed Point coordinates are rounded and clamped to i16 (X11 pointer limits).

Needs: manual checklist on a real X11 session
