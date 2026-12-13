# Auto Click v1 spec

A general-purpose desktop auto clicker for personal use on macOS, Windows and Linux (X11 and Wayland). Vocabulary follows `GLOSSARY.md`; architecture decisions are in `docs/adr/`.

## Product

- **Form factor**: small desktop GUI window plus a global Toggle Hotkey. No CLI and no tray icon in v1.
- **Click Action**: left, right or middle button; single or double click. No hold-down mode.
- **Interval**: minimum 1ms, default 100ms. The UI warns when it is under 10ms.
- **Jitter**: optional maximum J; each tick's offset is drawn uniformly from [-J, +J]. The effective wait never drops below 1ms.
- **Target Mode**: Cursor (default) or Fixed Point.
  - Fixed Point is picked with a full-screen "click anywhere" overlay and stored in OS global logical coordinates. If the monitor layout changes, the user re-picks; v1 does not detect layout changes.
  - In Fixed Point mode the pointer is moved to the point and left there.
  - Background clicking without moving the pointer is out of scope.
- **Stop Condition**: Until Stopped (default), After N Clicks, or After Duration. The Toggle Hotkey always stops a run too.
- **Toggle Hotkey**: global, rebindable, default F6. It starts a Click Run immediately (no Countdown).
- **Countdown**: 3 seconds when a run is started with the on-screen Start button.
- **Self-Click Guard**: no Click Action is sent while the pointer is over the app's own window.
- **Corner Failsafe**: moving the pointer into any screen corner stops the run. Cursor Target Mode only.
- **Settings**: Interval, Jitter, Click Action, Target Mode, Fixed Point, Stop Condition and Toggle Hotkey persist in one JSON file in the OS config directory. No named profiles.

## Platform rules

- **macOS**: synthetic input needs Accessibility permission, and the hotkey may need Input Monitoring. At launch, if a permission is missing, show a blocking screen with a button that opens the right System Settings pane, and re-check every second.
- **Windows**: clicks do not reach elevated (administrator) windows unless Auto Click is also elevated. Document this rather than work around it.
- **Linux X11**: XTest for input, an X key grab for the hotkey.
- **Linux Wayland** (ADR-0002): input goes through a virtual `uinput` device, and the hotkey is read from `/dev/input` keyboards via `evdev`. Both need `input` group membership. Fixed Point, Self-Click Guard and Corner Failsafe are unavailable; the UI shows them disabled with a "Wayland: limited safety" note. The docs must say plainly that `evdev` access lets the app see every key the user presses.

## Architecture (ADR-0001)

One Cargo workspace, MIT licensed:

- `core`: the Click Run engine (timing, Jitter, Stop Conditions, Countdown, safety checks). No OS code. Talks to the OS only through traits.
- `input`: one backend per platform (macOS, Windows, X11, Wayland/uinput) behind a shared trait, chosen at runtime.
- `app`: the Tauri GUI.

## Testing

- `core` is unit-tested against a fake clock and a fake click sink.
- Each OS backend is checked by hand on a real machine against the checklist in its issue.
- Xvfb end-to-end tests are deferred until X11 bugs show up.

## Distribution

Unsigned binaries per OS from a GitHub Actions build matrix, attached to GitHub Releases. The README covers bypassing macOS Gatekeeper, granting macOS permissions, the Linux `input` group setup, the `evdev` keyboard-access disclosure, and the Windows elevation limit. No auto-update.

## Out of scope for v1

Sequences of points (macro recording), hold-down mode, named profiles, CLI, tray icon, auto-update, code signing and notarization, background (per-window) clicking, detecting monitor layout changes, and evading game anti-cheat.
