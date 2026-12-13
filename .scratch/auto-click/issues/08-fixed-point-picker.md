# Fixed Point picker

Status: ready-for-agent
Needs: manual checklist on macOS, Windows and X11
Blocked by: 07

## What

A "Pick point" button that opens a transparent, always-on-top overlay over every monitor. The next click is captured (not passed through), its global logical coordinate becomes the Fixed Point, and the overlay closes. Esc cancels.

- Show the picked coordinate in the GUI.
- Hidden on Wayland (the backend reports Fixed Point unsupported).
- No monitor-layout change detection; the user re-picks.

## Manual checklist

- [ ] Picking on each monitor of a two-monitor setup gives a point that clicks land on (macOS, Windows, X11).
- [ ] Esc cancels without changing the stored point.

## Comments

### 2026-12-13

Built the picker: `app/src/picker.rs`, `app/ui/picker.html`, plus a handler and enabled button in `app/ui/{app.js,index.html}`.

- Flow: `pick_fixed_point` (async command) checks the `fixed_point` capability, refuses during an active run, opens one borderless, transparent, always-on-top, all-workspaces overlay per `available_monitors()` (`picker-0`, `picker-1`, ...; positioned and sized in physical pixels from the monitor), and awaits a channel. A left `click` in any overlay calls `picker_commit`, which reads `backend.pointer_position()` (never webview coordinates, so the point is in the same space Fixed Point clicks use) and resolves the command. Esc calls `picker_cancel` (None). Destroying a picker window by any other route also cancels. All overlays are destroyed when the command resolves.
- app.js: on `Some(point)` it updates `settings.fixed_point`, `#fixed-point-text`, and saves through `set_config` (issue 09 persistence hooks there). On None nothing changes. The button is enabled only when `capabilities.fixed_point` (disabled with the existing note on Wayland) and is disabled with the rest of the form during a run.
- Transparency: kept real transparency (rgba(0,0,0,.25) body, centered hint). Needed `app.macOSPrivateApi: true` and the `macos-private-api` tauri feature. Capability `windows` now `["main", "picker-*"]`.
- Fix to existing code: the `on_window_event` bounds push now only runs for the `main` window, otherwise overlay Moved/Resized events would overwrite the Self-Click Guard bounds.
- Checks: build, clippy -D warnings, test, fmt --check pass; `node --check` on app.js; 5s `AUTOCLICK_BACKEND=stub` launch without panic. The overlay was not opened (it would need a click).

Unverified, manual checklist (still the two items above plus):
- [ ] Overlays cover each monitor fully (including macOS menu bar area and any Space/full-screen app) and the hint renders.
- [ ] Transparency works on macOS, Windows and X11 (X11 needs a compositor).
- [ ] The overlay receives keyboard focus so Esc works without a prior click (borderless windows on macOS/X11); if not, Esc may only work after focus.
- [ ] The click is swallowed (not delivered to the app underneath) and no stray mouse-up lands after the overlay closes.
- [ ] Mixed-DPI placement on Windows; Retina on macOS.
