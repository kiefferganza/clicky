# Click Run engine

Status: resolved
Blocked by: 01

## What

Implement the Click Run engine in `core`, OS-free, using the traits from issue 01. See `../spec.md` and `GLOSSARY.md`.

- Start and stop a Click Run; starting from the button adds the 3s Countdown, starting from the Toggle Hotkey does not. Stopping during the Countdown cancels the run.
- Interval with a 1ms floor; Jitter drawn uniformly from [-J, +J], with the effective wait clamped to at least 1ms.
- Stop Conditions: Until Stopped, After N Clicks, After Duration.
- Target Mode: send each Click Action to the cursor or to the Fixed Point.
- Self-Click Guard: skip a tick (do not count it as a click) while the pointer is over the app window. The engine receives the window's bounds from the app; skip the check when the pointer position is unknown.
- Corner Failsafe: in Cursor mode, stop when the pointer is within a few pixels of any screen corner. Skip when the pointer position or screen bounds are unknown.
- Expose run state (idle / counting down / running / stopped with reason, clicks sent) for the GUI.
- Run timing on its own thread so a slow GUI never delays clicks.

## Done when

Unit tests with a fake clock and a fake click sink cover: Interval timing, Jitter bounds and the 1ms clamp, each Stop Condition, Countdown and cancel during it, Self-Click Guard skipping, Corner Failsafe stopping, and both Target Modes.

## Comments

2026-12-13: Implemented in `core/src/engine.rs`, with fakes in `core/src/testing.rs` (behind `cfg(test)` or the new `testing` feature). 31 core tests pass, clippy clean.

Public API: `Engine::{new, with_rng, configure, config, start(StartSource) -> bool, stop, toggle, set_app_window_bounds, state() -> RunState}`. `EngineConfig { action, interval, jitter, target, stop }`. `RunState::{Idle, CountingDown{remaining}, Running{clicks}, Stopped{reason, clicks}}`. `StopReason::{User, ClicksReached, DurationElapsed, CornerFailsafe, Error(InputError)}`. `Run::step(app_bounds, rng) -> Step` is the synchronous state machine the thread drives, for tests that want no thread. Constants: `COUNTDOWN` (3s), `MIN_WAIT` (1ms), `CORNER_FAILSAFE_PX` (2.0).

Behaviour notes:
- First click is sent immediately at run start (after Countdown). Cancelling a Countdown returns to `Idle`; stopping a running run gives `Stopped { User }`.
- `AfterDuration` ends exactly at the duration; the wait is truncated to it. Skipped ticks (Self-Click Guard) are not counted toward `AfterClicks`.
- Self-Click Guard also checks the Fixed Point itself, since the click lands there.
- Click errors: `InputError::Os` is logged, not counted, and the run continues. `Unsupported` and `PermissionDenied` stop the run with `StopReason::Error`.
- Config is copied at start; `configure` affects the next run. App window bounds are read live each tick.
- Jitter RNG is an injectable `JitterRng` (default xorshift, no new deps).

Left undone: no tests for live `set_app_window_bounds` through the thread (covered synchronously via `Run::step`). `Engine` drop signals the thread but does not join it.
