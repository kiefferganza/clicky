# Auto Click

A desktop auto clicker for macOS, Windows and Linux, written in Rust with a Tauri GUI.

A **Click Run** sends repeated synthetic mouse clicks until a **Stop Condition** is met or you stop it. Each tick sends one **Click Action** (left, right or middle button; single or double click). The **Interval** is the base time between clicks, and an optional **Jitter** adds or subtracts a random amount up to a maximum you set. **Target Mode** is either Cursor (click wherever the pointer is) or **Fixed Point** (click a screen coordinate you picked beforehand).

Safety features:

- **Toggle Hotkey** (default F6) starts and stops a Click Run from any app.
- **Countdown**: pressing the on-screen Start button waits 3 seconds before the first click so you can move the pointer away. Starting with the hotkey skips it.
- **Self-Click Guard**: no click is sent while the pointer is over Auto Click's own window.
- **Corner Failsafe**: moving the pointer into any screen corner stops the run. Cursor Target Mode only.

The terms are defined in [GLOSSARY.md](GLOSSARY.md).

## Status

Early. The code builds and its unit tests pass, but it has not been tried on real hardware, and nothing in the release workflow has run yet. Per-platform manual checklists are in [.scratch/auto-click/issues/](.scratch/auto-click/issues/). Expect rough edges.

## Install

Download the installer for your OS from the GitHub Releases page. The builds are unsigned and there is no auto-update.

### macOS

Download the `.dmg` (a universal build for Apple Silicon and Intel) and drag Auto Click to Applications. Because the app is unsigned, Gatekeeper blocks the first launch. Either right-click the app and choose Open, or run:

```
xattr -dr com.apple.quarantine "/Applications/Auto Click.app"
```

Auto Click needs two permissions in System Settings > Privacy & Security: **Accessibility** (to send clicks) and **Input Monitoring** (to see the Toggle Hotkey). Until both are granted the app shows a screen listing what is missing, with an "Open System Settings" button for each. It re-checks every second and continues once they are granted. macOS sometimes reports Input Monitoring as still missing until the app is relaunched; if the screen does not clear, quit and reopen Auto Click.

The hotkey is listen-only, so F6 is still delivered to whichever app has focus. If that matters, bind a different key (see "Using it").

### Windows

Download the `.msi` or the NSIS `.exe` installer. SmartScreen will warn about an unknown publisher: choose "More info", then "Run anyway".

Clicks do not reach windows that run as administrator unless Auto Click is also run as administrator.

### Linux

Download the `.deb` or the `.AppImage` (mark it executable with `chmod +x` before running).

**X11** works with no extra setup.

**Wayland** does not let ordinary apps send input or register global hotkeys, so Auto Click uses a virtual `uinput` device for clicks and reads your keyboards from `/dev/input` for the hotkey. Both need access through the `input` group:

1. Add yourself to the group: `sudo usermod -aG input $USER`
2. Create `/etc/udev/rules.d/99-uinput.rules` containing:
   ```
   KERNEL=="uinput", GROUP="input", MODE="0660"
   ```
3. Reload the rules (`sudo udevadm control --reload-rules && sudo udevadm trigger`) or reboot.
4. Log out and back in so the new group applies.

The app shows the same instructions on a setup screen until access works.

**Security note:** on Wayland, membership of the `input` group lets Auto Click, and any other program you run, read every key pressed on the machine. Only do this on a machine where you accept that.

On Wayland, Fixed Point, Self-Click Guard and Corner Failsafe are unavailable. Wayland never exposes the pointer's global position to applications, so there is nothing to compare against or to pick. The UI shows these as unavailable and notes the reduced safety, and the Toggle Hotkey is then your main way to stop a run.

## Using it

- Choose the mouse button, single or double click, the Interval (minimum 1 ms), and an optional Jitter maximum.
- Choose a Stop Condition: Until Stopped (default), After N Clicks (N at least 1), or After Duration (at least 1 second).
- Choose a Target Mode. For Fixed Point, press "Pick point": a translucent overlay covers each monitor, click anywhere to choose that point, or press Esc to cancel. Fixed Point is unavailable on Wayland.
- Start with the Start button (3 second Countdown; the button becomes Cancel while counting down, then Stop) or with the Toggle Hotkey (immediate). The first click is sent as soon as the run begins. The form is locked during a run.
- Change the Toggle Hotkey in the app by capturing a key. F1-F24 work alone; letters and digits require at least one modifier (Ctrl, Alt, Shift or Meta) so a plain typing key cannot be bound. On macOS, F21-F24 are not supported.
- A run also stops if sending clicks fails with a permission or unsupported-operation error; the status line shows the reason. Skipped ticks (pointer over the app window) do not count toward After N Clicks.

Settings are saved automatically, a moment after each change.

## Settings file

| OS | Path |
| --- | --- |
| macOS | `~/Library/Application Support/auto-click/settings.json` |
| Windows | `%APPDATA%\auto-click\settings.json` |
| Linux | `~/.config/auto-click/settings.json` |

Set `AUTOCLICK_SETTINGS_PATH` to a file path to use a different location. A missing file gives defaults. If the file is not valid JSON, the app starts with defaults and renames it to `settings.json.bad` (next to the original) so you can inspect it. A single malformed field falls back to its own default and the rest are kept. Because saves are debounced by about half a second, killing the app immediately after a change can lose that change.

## Building from source

You need stable Rust and the Tauri CLI:

```
cargo install tauri-cli --version '^2' --locked
```

On Linux, install the WebKitGTK build dependencies (Debian/Ubuntu names):

```
sudo apt-get install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev patchelf
```

The workspace has three crates: `core` (engine and types), `input` (per-OS backends) and `app` (Tauri GUI; `tauri.conf.json` and the plain HTML/JS UI in `ui/` live here).

```
cd app
cargo tauri dev        # run the app
cargo tauri build      # build installers for this OS
cd ..
cargo test --workspace
```

Developer environment variables:

- `AUTOCLICK_BACKEND`: force a backend (`stub`, `macos`, `windows`, `x11`, `wayland`). `stub` sends no real input.
- `AUTOCLICK_STUB_CAPS=wayland`: with the stub backend, report Wayland's reduced capabilities.
- `AUTOCLICK_STUB_PERMISSIONS`: with the stub backend, report permissions as missing, comma separated from `accessibility`, `input-monitoring`, `input-group`. Useful for viewing the permission screens.

Pushing a tag such as `v0.1.0` runs `.github/workflows/release.yml`, which builds unsigned bundles on all three OSes and attaches them to a draft GitHub Release.

## Out of scope

- Games with anti-cheat. Synthetic input may be blocked, and using an auto clicker there may get you banned.
- Auto-update.
- Code signing and notarization.
- Background clicking into a specific window; clicks go to the screen position.
- Macro or multi-step click sequences.

## License

MIT. See [LICENSE](LICENSE).
