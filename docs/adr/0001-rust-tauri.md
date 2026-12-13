# Rust and Tauri for the app

We build Auto Click in Rust with a Tauri GUI. It needs global hotkeys and synthetic mouse input on macOS, Windows and Linux, including a raw `uinput` path for Wayland, and ships as small unsigned binaries from a GitHub Actions build matrix. Rust gives direct access to each OS input API and to `evdev`/`uinput` without cgo or native-module rebuilds.

## Considered Options

- Go with Fyne or Wails: `robotgo` relies on cgo, which makes cross-compiling painful, and its Wayland support is weak.
- Python with pynput: fastest to write, but PyInstaller bundles are large, often flagged by antivirus, and pynput does not work on Wayland.
- Electron with nut.js: 100MB+ binaries and native modules that must be rebuilt per platform.
