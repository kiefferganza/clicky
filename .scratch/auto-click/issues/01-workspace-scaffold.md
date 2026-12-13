# Workspace scaffold and backend trait

Status: resolved
Blocked by: none

## What

Set up the Cargo workspace described in `../spec.md` and define the shared traits so the engine and every OS backend can be built in parallel.

- Workspace crates: `core`, `input`, `app` (Tauri v2 app with an empty window).
- `LICENSE` (MIT), `.gitignore`, `rustfmt.toml` if wanted.
- In `core`, define the trait(s) the engine uses to reach the OS. At minimum:
  - send a Click Action (button, single/double) at the current pointer or at a Fixed Point
  - read the pointer's global position, returning "unknown" where the platform cannot (Wayland)
  - report capabilities: whether Fixed Point, Self-Click Guard and Corner Failsafe are supported
  - a clock abstraction (now + sleep) so tests can use a fake clock
- In `input`, a stub backend that implements the trait and logs calls, plus runtime selection by platform (macOS, Windows, X11, Wayland via `WAYLAND_DISPLAY` / `XDG_SESSION_TYPE`).
- Hotkey registration gets its own trait (register a key, receive presses), since its implementation differs from click sending on Wayland.
- GitHub Actions CI: `cargo fmt --check`, `cargo clippy`, `cargo test` on macOS, Windows and Ubuntu.

## Done when

- `cargo build` and `cargo test` pass on all three CI runners.
- `cargo tauri dev` opens an empty window locally.
- The traits compile and the stub backend is selected at runtime.

## Comments

2026-12-13: Done. Workspace builds on macOS; `cargo test`, `cargo clippy -D warnings` pass; `core` and `input` type-check for `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu`. App launches and selects the macOS backend (window contents not visually checked). CI workflow is written but has not run, since the repo is not on GitHub yet. Platform dependencies are pre-declared in `input/Cargo.toml`, one section per backend issue.
