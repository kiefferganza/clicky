# Settings persistence

Status: resolved
Blocked by: 07

## What

Save Interval, Jitter, Click Action, Target Mode, Fixed Point, Stop Condition and Toggle Hotkey to one JSON file in the OS config directory (`dirs::config_dir()/auto-click/settings.json`), and load them at launch.

- Save on change (debounced), not only on quit.
- A missing, unreadable or invalid file falls back to defaults without crashing; unknown fields are ignored and missing fields take defaults, so older files keep loading.
- No named profiles.

## Done when

Unit tests cover round-trip, a missing file, a corrupt file, and a file missing newer fields. Settings survive a relaunch on each OS.

## Comments

### 2026-12-13

Built `app/src/persist.rs` (plus `mod persist;`, a `saver` field on `Core`, and small hooks in `main.rs`; new dependency `dirs = "6"`).

- File: `dirs::config_dir()/auto-click/settings.json` (macOS `~/Library/Application Support/auto-click/`). Override with `AUTOCLICK_SETTINGS_PATH=<file>`. Pretty-printed JSON.
- Load (`Core::start_up`): missing file gives defaults silently. Invalid JSON, a non-object, or an unreadable file gives defaults, logs a warning, and renames the file to `settings.json.bad`. Each top-level field is parsed on its own, so a malformed field (including a partial `hotkey` or `fixed_point`) falls back to that field's default and the rest still load. Unknown fields are ignored, missing ones default.
- After load, `sanitize` makes the settings usable: if `to_engine_config` fails it falls back to Cursor target first, then default interval/jitter, then default stop condition, then all defaults except the hotkey. The engine is configured from that and the stored hotkey is registered (a failed registration keeps the existing inline error).
- Save: `set_config` and `set_hotkey` hand the new settings to `Saver`, a background thread that writes the latest value 500ms after the first change in a burst. Writes go to `settings.json.tmp` in the same directory, then rename; the directory is created if missing. `Saver::flush` runs on `RunEvent::Exit` and on drop.
- Tests (`persist::tests`, temp dirs only): round-trip, missing file, corrupt file (defaults + `.bad` kept), non-object JSON, missing newer fields, unknown fields, one bad field, atomic write leaves no temp file, sanitize fallbacks, debounce/flush, flush on drop.

Checks: `cargo build --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo fmt --all` pass. Stub launch with a corrupt settings file in the scratchpad produced the warning and `settings.json.bad`; nothing was created in the real config dir.

Unverified: relaunch survival on Windows and Linux (and a full GUI edit-quit-relaunch cycle on macOS); the exit flush via `RunEvent::Exit` was not exercised (the stub run was killed). Writes are debounced, so a hard kill within 500ms of a change loses it.
