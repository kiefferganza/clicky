//! The Click Run engine: timing, Jitter, Stop Conditions, Countdown and the
//! safety checks. Talks to the OS only through `InputBackend` and `Clock`.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::model::{ClickAction, Point, Rect, StopCondition, TargetMode};
use crate::ports::{Clock, InputBackend, InputError};

/// Wait between pressing Start and the first Click Action.
pub const COUNTDOWN: Duration = Duration::from_secs(3);
/// Smallest Interval and smallest effective wait after Jitter.
pub const MIN_WAIT: Duration = Duration::from_millis(1);
/// Corner Failsafe trips when the pointer is within this many pixels of a
/// screen corner on both axes.
pub const CORNER_FAILSAFE_PX: f64 = 2.0;
const STOP_POLL: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EngineConfig {
    pub action: ClickAction,
    pub interval: Duration,
    pub jitter: Duration,
    pub target: TargetMode,
    pub stop: StopCondition,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            action: ClickAction::default(),
            interval: Duration::from_millis(100),
            jitter: Duration::ZERO,
            target: TargetMode::default(),
            stop: StopCondition::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartSource {
    /// On-screen Start button: runs the Countdown first.
    Button,
    /// Toggle Hotkey: starts immediately.
    Hotkey,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum StopReason {
    User,
    ClicksReached,
    DurationElapsed,
    CornerFailsafe,
    /// The backend refused to click (`Unsupported` or `PermissionDenied`).
    Error(InputError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum RunState {
    Idle,
    CountingDown { remaining: Duration },
    Running { clicks: u64 },
    Stopped { reason: StopReason, clicks: u64 },
}

impl RunState {
    pub fn clicks_sent(&self) -> u64 {
        match self {
            RunState::Running { clicks } | RunState::Stopped { clicks, .. } => *clicks,
            _ => 0,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            RunState::CountingDown { .. } | RunState::Running { .. }
        )
    }
}

/// Source of uniform random numbers for Jitter.
pub trait JitterRng: Send {
    /// A value in `[0, 1)`.
    fn next_unit(&mut self) -> f64;
}

pub struct XorShiftRng(u64);

impl XorShiftRng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn from_time() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::new(nanos ^ 0x9E37_79B9_7F4A_7C15)
    }
}

impl JitterRng for XorShiftRng {
    fn next_unit(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Wait before the next tick: the Interval (floored at 1ms) offset by
/// `(unit * 2 - 1) * jitter`, then floored at 1ms again.
pub fn effective_wait(interval: Duration, jitter: Duration, unit: f64) -> Duration {
    let base = interval.max(MIN_WAIT).as_secs_f64();
    let offset = (unit * 2.0 - 1.0) * jitter.as_secs_f64();
    Duration::from_secs_f64((base + offset).max(0.0)).max(MIN_WAIT)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Sleep this long, then call `step` again.
    Wait(Duration),
    Finished(StopReason),
}

/// One running Click Run as a synchronous state machine. The engine thread
/// drives it; tests can drive it directly with a fake clock.
pub struct Run {
    config: EngineConfig,
    backend: Arc<dyn InputBackend>,
    clock: Arc<dyn Clock>,
    next_due: Duration,
    end_at: Option<Duration>,
    wake_at: Duration,
    clicks: u64,
}

impl Run {
    pub fn new(
        config: EngineConfig,
        backend: Arc<dyn InputBackend>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let started = clock.now();
        let end_at = match config.stop {
            StopCondition::AfterDuration(d) => Some(started + d),
            _ => None,
        };
        Self {
            config,
            backend,
            clock,
            next_due: started,
            end_at,
            wake_at: started,
            clicks: 0,
        }
    }

    pub fn clicks(&self) -> u64 {
        self.clicks
    }

    /// Absolute clock time at which the last `Step::Wait` ends.
    pub fn wake_at(&self) -> Duration {
        self.wake_at
    }

    fn clicks_reached(&self) -> bool {
        matches!(self.config.stop, StopCondition::AfterClicks(n) if self.clicks >= n)
    }

    fn in_corner(&self, p: Point) -> bool {
        self.backend.screens().iter().any(|s| {
            s.corners().iter().any(|c| {
                (p.x - c.x).abs() <= CORNER_FAILSAFE_PX && (p.y - c.y).abs() <= CORNER_FAILSAFE_PX
            })
        })
    }

    /// Run one tick: check Stop Conditions and safety rules, send a Click
    /// Action if allowed, and say how long to wait for the next tick.
    pub fn step(&mut self, app_bounds: Option<Rect>, rng: &mut dyn JitterRng) -> Step {
        let now = self.clock.now();
        if self.end_at.is_some_and(|end| now >= end) {
            return Step::Finished(StopReason::DurationElapsed);
        }
        if self.clicks_reached() {
            return Step::Finished(StopReason::ClicksReached);
        }

        let landing = match self.config.target {
            TargetMode::Cursor => {
                let pointer = self.backend.pointer_position();
                if pointer.is_some_and(|p| self.in_corner(p)) {
                    return Step::Finished(StopReason::CornerFailsafe);
                }
                pointer
            }
            TargetMode::FixedPoint(p) => Some(p),
        };

        let over_app = matches!((app_bounds, landing), (Some(b), Some(p)) if b.contains(p));
        if !over_app {
            match self.backend.click(self.config.action, self.config.target) {
                Ok(()) => self.clicks += 1,
                Err(InputError::Os(msg)) => log::warn!("click dropped by the OS: {msg}"),
                Err(e) => return Step::Finished(StopReason::Error(e)),
            }
            if self.clicks_reached() {
                return Step::Finished(StopReason::ClicksReached);
            }
        }

        let unit = if self.config.jitter.is_zero() {
            0.5
        } else {
            rng.next_unit()
        };
        let wait = effective_wait(self.config.interval, self.config.jitter, unit);
        self.next_due = (self.next_due + wait).max(now);
        self.wake_at = self.end_at.map_or(self.next_due, |e| self.next_due.min(e));
        Step::Wait(self.wake_at.saturating_sub(now))
    }
}

#[derive(Debug, Clone)]
enum Phase {
    Idle,
    CountingDown { ends_at: Duration },
    Running { clicks: u64 },
    Stopped { reason: StopReason, clicks: u64 },
}

struct Pending {
    generation: u64,
    source: StartSource,
    config: EngineConfig,
    countdown_ends: Option<Duration>,
}

struct Inner {
    config: EngineConfig,
    bounds: Option<Rect>,
    phase: Phase,
    generation: u64,
    pending: Option<Pending>,
    shutdown: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    wake: Condvar,
    backend: Arc<dyn InputBackend>,
    clock: Arc<dyn Clock>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    fn alive(&self, generation: u64) -> bool {
        let g = self.lock();
        !g.shutdown && g.generation == generation
    }

    fn sleep_until(&self, generation: u64, deadline: Duration) -> bool {
        loop {
            if !self.alive(generation) {
                return false;
            }
            let remaining = deadline.saturating_sub(self.clock.now());
            if remaining.is_zero() {
                return true;
            }
            self.clock.sleep(remaining.min(STOP_POLL));
        }
    }

    fn publish(&self, generation: u64, phase: Phase) -> bool {
        let mut g = self.lock();
        if g.shutdown || g.generation != generation {
            return false;
        }
        g.phase = phase;
        true
    }

    fn thread_main(&self, mut rng: Box<dyn JitterRng>) {
        loop {
            let pending = {
                let mut g = self.lock();
                loop {
                    if g.shutdown {
                        return;
                    }
                    match g.pending.take() {
                        Some(p) if p.generation == g.generation => break p,
                        Some(_) => {}
                        None => g = self.wake.wait(g).unwrap(),
                    }
                }
            };
            self.run_session(pending, rng.as_mut());
        }
    }

    fn run_session(&self, p: Pending, rng: &mut dyn JitterRng) {
        let generation = p.generation;
        if p.source == StartSource::Button {
            let ends = p.countdown_ends.unwrap_or_default();
            if !self.sleep_until(generation, ends) {
                return;
            }
            if !self.publish(generation, Phase::Running { clicks: 0 }) {
                return;
            }
        }

        let mut run = Run::new(p.config, self.backend.clone(), self.clock.clone());
        let mut published = 0;
        loop {
            let Some(bounds) = ({
                let g = self.lock();
                (!g.shutdown && g.generation == generation).then_some(g.bounds)
            }) else {
                return;
            };
            let step = run.step(bounds, rng);
            if run.clicks() != published {
                published = run.clicks();
                if !self.publish(generation, Phase::Running { clicks: published }) {
                    return;
                }
            }
            match step {
                Step::Wait(_) => {
                    if !self.sleep_until(generation, run.wake_at()) {
                        return;
                    }
                }
                Step::Finished(reason) => {
                    self.publish(
                        generation,
                        Phase::Stopped {
                            reason,
                            clicks: run.clicks(),
                        },
                    );
                    return;
                }
            }
        }
    }
}

/// Owns the engine thread and the shared Click Run state. Cheap to call from
/// the GUI: every method only takes a short lock.
pub struct Engine {
    shared: Arc<Shared>,
}

impl Engine {
    pub fn new(backend: Arc<dyn InputBackend>, clock: Arc<dyn Clock>) -> Self {
        Self::with_rng(backend, clock, Box::new(XorShiftRng::from_time()))
    }

    pub fn with_rng(
        backend: Arc<dyn InputBackend>,
        clock: Arc<dyn Clock>,
        rng: Box<dyn JitterRng>,
    ) -> Self {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                config: EngineConfig::default(),
                bounds: None,
                phase: Phase::Idle,
                generation: 0,
                pending: None,
                shutdown: false,
            }),
            wake: Condvar::new(),
            backend,
            clock,
        });
        let worker = shared.clone();
        thread::Builder::new()
            .name("autoclick-engine".into())
            .spawn(move || worker.thread_main(rng))
            .expect("spawn engine thread");
        Self { shared }
    }

    /// Settings for the next Click Run; a run in progress keeps its own copy.
    pub fn configure(&self, config: EngineConfig) {
        self.shared.lock().config = config;
    }

    pub fn config(&self) -> EngineConfig {
        self.shared.lock().config
    }

    /// Start a Click Run. Returns false if one is already counting down or
    /// running.
    pub fn start(&self, source: StartSource) -> bool {
        let mut g = self.shared.lock();
        if g.shutdown || matches!(g.phase, Phase::CountingDown { .. } | Phase::Running { .. }) {
            return false;
        }
        g.generation += 1;
        let countdown_ends =
            (source == StartSource::Button).then(|| self.shared.clock.now() + COUNTDOWN);
        g.phase = match countdown_ends {
            Some(ends_at) => Phase::CountingDown { ends_at },
            None => Phase::Running { clicks: 0 },
        };
        g.pending = Some(Pending {
            generation: g.generation,
            source,
            config: g.config,
            countdown_ends,
        });
        self.shared.wake.notify_all();
        true
    }

    /// Stop the current run. Cancelling a Countdown returns to idle; stopping
    /// a running run reports `StopReason::User`.
    pub fn stop(&self) {
        let mut g = self.shared.lock();
        match g.phase {
            Phase::CountingDown { .. } => g.phase = Phase::Idle,
            Phase::Running { clicks } => {
                g.phase = Phase::Stopped {
                    reason: StopReason::User,
                    clicks,
                };
            }
            _ => return,
        }
        g.generation += 1;
        g.pending = None;
    }

    /// Toggle Hotkey behaviour: start immediately when inactive, else stop.
    pub fn toggle(&self) {
        if self.state().is_active() {
            self.stop();
        } else {
            self.start(StartSource::Hotkey);
        }
    }

    /// The app window's bounds for the Self-Click Guard, or `None` to disable.
    pub fn set_app_window_bounds(&self, bounds: Option<Rect>) {
        self.shared.lock().bounds = bounds;
    }

    pub fn state(&self) -> RunState {
        let g = self.shared.lock();
        match &g.phase {
            Phase::Idle => RunState::Idle,
            &Phase::CountingDown { ends_at } => RunState::CountingDown {
                remaining: ends_at.saturating_sub(self.shared.clock.now()),
            },
            &Phase::Running { clicks } => RunState::Running { clicks },
            Phase::Stopped { reason, clicks } => RunState::Stopped {
                reason: reason.clone(),
                clicks: *clicks,
            },
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let mut g = self.shared.lock();
        g.shutdown = true;
        g.generation += 1;
        self.shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClickKind, MouseButton};
    use crate::testing::{FakeBackend, FakeClock, ScriptedRng, wait_until};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn cfg(stop: StopCondition) -> EngineConfig {
        EngineConfig {
            stop,
            ..EngineConfig::default()
        }
    }

    fn setup() -> (Arc<FakeClock>, Arc<FakeBackend>) {
        let clock = FakeClock::auto();
        let backend = FakeBackend::new(clock.clone());
        (clock, backend)
    }

    fn drive(
        run: &mut Run,
        clock: &FakeClock,
        bounds: Option<Rect>,
        rng: &mut dyn JitterRng,
    ) -> StopReason {
        loop {
            match run.step(bounds, rng) {
                Step::Wait(d) => clock.advance(d),
                Step::Finished(r) => return r,
            }
        }
    }

    fn new_run(config: EngineConfig, clock: &Arc<FakeClock>, b: &Arc<FakeBackend>) -> Run {
        Run::new(config, b.clone(), clock.clone())
    }

    fn rng() -> XorShiftRng {
        XorShiftRng::new(42)
    }

    #[test]
    fn interval_timing() {
        let (clock, backend) = setup();
        let mut run = new_run(
            EngineConfig {
                interval: ms(100),
                ..cfg(StopCondition::AfterClicks(4))
            },
            &clock,
            &backend,
        );
        drive(&mut run, &clock, None, &mut rng());
        assert_eq!(backend.click_times(), [0, 100, 200, 300].map(ms));
    }

    #[test]
    fn interval_is_floored_at_one_ms() {
        let (clock, backend) = setup();
        let mut run = new_run(
            EngineConfig {
                interval: Duration::ZERO,
                ..cfg(StopCondition::AfterClicks(3))
            },
            &clock,
            &backend,
        );
        drive(&mut run, &clock, None, &mut rng());
        assert_eq!(backend.click_times(), [0, 1, 2].map(ms));
    }

    #[test]
    fn jitter_offsets_each_wait_and_is_bounded() {
        assert_eq!(effective_wait(ms(100), ms(30), 0.0), ms(70));
        assert_eq!(effective_wait(ms(100), ms(30), 0.5), ms(100));
        let hi = effective_wait(ms(100), ms(30), 0.999_999_9);
        assert!(hi <= ms(130) && hi > ms(129));

        let mut r = rng();
        for _ in 0..10_000 {
            let w = effective_wait(ms(100), ms(30), r.next_unit());
            assert!(w >= ms(70) && w <= ms(130));
        }

        let (clock, backend) = setup();
        let mut run = new_run(
            EngineConfig {
                interval: ms(100),
                jitter: ms(30),
                ..cfg(StopCondition::AfterClicks(3))
            },
            &clock,
            &backend,
        );
        drive(
            &mut run,
            &clock,
            None,
            &mut ScriptedRng::new(vec![0.0, 1.0 - 1e-9]),
        );
        assert_eq!(backend.click_times(), [0, 70, 200].map(ms));
    }

    #[test]
    fn jitter_wait_never_drops_below_one_ms() {
        assert_eq!(effective_wait(ms(5), ms(50), 0.0), ms(1));
        assert_eq!(effective_wait(ms(1), ms(1), 0.0), ms(1));
        let mut r = rng();
        for _ in 0..10_000 {
            assert!(effective_wait(ms(2), ms(10), r.next_unit()) >= ms(1));
        }
    }

    #[test]
    fn stop_after_n_clicks() {
        let (clock, backend) = setup();
        let mut run = new_run(cfg(StopCondition::AfterClicks(3)), &clock, &backend);
        let reason = drive(&mut run, &clock, None, &mut rng());
        assert_eq!(reason, StopReason::ClicksReached);
        assert_eq!(backend.clicks().len(), 3);
        assert_eq!(clock.now(), ms(200));
    }

    #[test]
    fn stop_after_zero_clicks_sends_nothing() {
        let (clock, backend) = setup();
        let mut run = new_run(cfg(StopCondition::AfterClicks(0)), &clock, &backend);
        let reason = drive(&mut run, &clock, None, &mut rng());
        assert_eq!(reason, StopReason::ClicksReached);
        assert!(backend.clicks().is_empty());
    }

    #[test]
    fn stop_after_duration() {
        let (clock, backend) = setup();
        clock.advance(ms(1000));
        let mut run = new_run(cfg(StopCondition::AfterDuration(ms(250))), &clock, &backend);
        let reason = drive(&mut run, &clock, None, &mut rng());
        assert_eq!(reason, StopReason::DurationElapsed);
        assert_eq!(backend.click_times(), [1000, 1100, 1200].map(ms));
        assert_eq!(clock.now(), ms(1250));
    }

    #[test]
    fn until_stopped_keeps_clicking() {
        let (clock, backend) = setup();
        let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
        for _ in 0..50 {
            assert!(matches!(run.step(None, &mut rng()), Step::Wait(_)));
        }
        assert_eq!(run.clicks(), 50);
    }

    #[test]
    fn cursor_target_mode_clicks_at_cursor() {
        let (clock, backend) = setup();
        let action = ClickAction {
            button: MouseButton::Right,
            kind: ClickKind::Double,
        };
        let mut run = new_run(
            EngineConfig {
                action,
                ..cfg(StopCondition::AfterClicks(1))
            },
            &clock,
            &backend,
        );
        drive(&mut run, &clock, None, &mut rng());
        let c = backend.clicks();
        assert_eq!(c[0].target, TargetMode::Cursor);
        assert_eq!(c[0].action, action);
    }

    #[test]
    fn fixed_point_target_mode_clicks_at_point() {
        let (clock, backend) = setup();
        let p = Point { x: 300.0, y: 400.0 };
        let mut run = new_run(
            EngineConfig {
                target: TargetMode::FixedPoint(p),
                ..cfg(StopCondition::AfterClicks(2))
            },
            &clock,
            &backend,
        );
        drive(&mut run, &clock, None, &mut rng());
        let c = backend.clicks();
        assert_eq!(c.len(), 2);
        assert!(c.iter().all(|c| c.target == TargetMode::FixedPoint(p)));
    }

    fn window() -> Rect {
        Rect {
            x: 100.0,
            y: 100.0,
            width: 400.0,
            height: 300.0,
        }
    }

    #[test]
    fn self_click_guard_skips_ticks_without_counting() {
        let (clock, backend) = setup();
        backend.set_pointer(Some(Point { x: 200.0, y: 200.0 }));
        let mut run = new_run(cfg(StopCondition::AfterClicks(2)), &clock, &backend);
        let mut r = rng();
        for _ in 0..3 {
            assert!(matches!(run.step(Some(window()), &mut r), Step::Wait(_)));
        }
        assert_eq!(run.clicks(), 0);
        assert!(backend.clicks().is_empty());

        backend.set_pointer(Some(Point { x: 900.0, y: 700.0 }));
        assert!(matches!(run.step(Some(window()), &mut r), Step::Wait(_)));
        assert_eq!(run.clicks(), 1);
        assert_eq!(
            run.step(Some(window()), &mut r),
            Step::Finished(StopReason::ClicksReached)
        );
    }

    #[test]
    fn self_click_guard_does_not_count_skipped_ticks_toward_stop() {
        let (clock, backend) = setup();
        backend.set_pointer(Some(Point { x: 200.0, y: 200.0 }));
        let mut run = new_run(cfg(StopCondition::AfterClicks(1)), &clock, &backend);
        let mut r = rng();
        for _ in 0..10 {
            assert!(matches!(run.step(Some(window()), &mut r), Step::Wait(_)));
        }
        assert_eq!(run.clicks(), 0);
    }

    #[test]
    fn self_click_guard_skipped_when_pointer_unknown_or_no_bounds() {
        let (clock, backend) = setup();
        backend.set_pointer(None);
        let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
        run.step(Some(window()), &mut rng());
        assert_eq!(run.clicks(), 1);

        backend.set_pointer(Some(Point { x: 200.0, y: 200.0 }));
        run.step(None, &mut rng());
        assert_eq!(run.clicks(), 2);
    }

    #[test]
    fn self_click_guard_checks_fixed_point_inside_window() {
        let (clock, backend) = setup();
        let mut run = new_run(
            EngineConfig {
                target: TargetMode::FixedPoint(Point { x: 200.0, y: 200.0 }),
                ..cfg(StopCondition::UntilStopped)
            },
            &clock,
            &backend,
        );
        run.step(Some(window()), &mut rng());
        assert_eq!(run.clicks(), 0);
    }

    #[test]
    fn corner_failsafe_stops_in_every_corner() {
        for (x, y) in [
            (0.0, 0.0),
            (1.0, 1.0),
            (1919.0, 0.0),
            (0.0, 1079.0),
            (1919.0, 1079.0),
        ] {
            let (clock, backend) = setup();
            backend.set_pointer(Some(Point { x, y }));
            let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
            assert_eq!(
                run.step(None, &mut rng()),
                Step::Finished(StopReason::CornerFailsafe),
                "({x}, {y})"
            );
            assert_eq!(run.clicks(), 0);
        }
    }

    #[test]
    fn corner_failsafe_applies_to_any_screen() {
        let (clock, backend) = setup();
        backend.set_screens(vec![
            Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            Rect {
                x: 1920.0,
                y: 0.0,
                width: 1280.0,
                height: 1024.0,
            },
        ]);
        backend.set_pointer(Some(Point {
            x: 3199.0,
            y: 1023.0,
        }));
        let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
        assert_eq!(
            run.step(None, &mut rng()),
            Step::Finished(StopReason::CornerFailsafe)
        );
    }

    #[test]
    fn corner_failsafe_ignores_pointer_away_from_corners() {
        let (clock, backend) = setup();
        for p in [(960.0, 540.0), (5.0, 5.0), (960.0, 0.0), (0.0, 540.0)] {
            backend.set_pointer(Some(Point { x: p.0, y: p.1 }));
            let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
            assert!(matches!(run.step(None, &mut rng()), Step::Wait(_)), "{p:?}");
        }
    }

    #[test]
    fn corner_failsafe_skipped_when_unknown_or_fixed_point() {
        let (clock, backend) = setup();
        backend.set_pointer(None);
        let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
        assert!(matches!(run.step(None, &mut rng()), Step::Wait(_)));

        backend.set_pointer(Some(Point { x: 0.0, y: 0.0 }));
        backend.set_screens(Vec::new());
        let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
        assert!(matches!(run.step(None, &mut rng()), Step::Wait(_)));

        backend.set_screens(vec![Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        }]);
        let mut run = new_run(
            EngineConfig {
                target: TargetMode::FixedPoint(Point { x: 500.0, y: 500.0 }),
                ..cfg(StopCondition::UntilStopped)
            },
            &clock,
            &backend,
        );
        assert!(matches!(run.step(None, &mut rng()), Step::Wait(_)));
        assert_eq!(run.clicks(), 1);
    }

    #[test]
    fn os_error_is_not_counted_and_run_continues() {
        let (clock, backend) = setup();
        let mut run = new_run(cfg(StopCondition::AfterClicks(1)), &clock, &backend);
        backend.fail_clicks_with(Some(InputError::Os("dropped".into())));
        assert!(matches!(run.step(None, &mut rng()), Step::Wait(_)));
        assert_eq!(run.clicks(), 0);

        backend.fail_clicks_with(None);
        assert!(matches!(
            run.step(None, &mut rng()),
            Step::Finished(StopReason::ClicksReached)
        ));
        assert_eq!(run.clicks(), 1);
    }

    #[test]
    fn unsupported_error_stops_run_with_reason() {
        let (clock, backend) = setup();
        let e = InputError::Unsupported("Fixed Point");
        backend.fail_clicks_with(Some(e.clone()));
        let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
        assert_eq!(
            run.step(None, &mut rng()),
            Step::Finished(StopReason::Error(e))
        );
        assert_eq!(run.clicks(), 0);
    }

    #[test]
    fn permission_denied_stops_run_with_reason() {
        let (clock, backend) = setup();
        let e = InputError::PermissionDenied(crate::model::Permission::Accessibility);
        backend.fail_clicks_with(Some(e.clone()));
        let mut run = new_run(cfg(StopCondition::UntilStopped), &clock, &backend);
        assert_eq!(
            run.step(None, &mut rng()),
            Step::Finished(StopReason::Error(e))
        );
    }

    fn manual_engine() -> (Engine, Arc<FakeClock>, Arc<FakeBackend>) {
        let clock = FakeClock::manual();
        let backend = FakeBackend::new(clock.clone());
        let engine = Engine::new(backend.clone(), clock.clone());
        (engine, clock, backend)
    }

    #[test]
    fn button_start_counts_down_three_seconds_then_runs() {
        let (engine, clock, backend) = manual_engine();
        assert_eq!(engine.state(), RunState::Idle);
        assert!(engine.start(StartSource::Button));
        assert_eq!(
            engine.state(),
            RunState::CountingDown {
                remaining: ms(3000)
            }
        );
        clock.advance(ms(1000));
        assert_eq!(
            engine.state(),
            RunState::CountingDown {
                remaining: ms(2000)
            }
        );
        assert!(backend.clicks().is_empty());

        clock.advance(ms(2000));
        wait_until(|| engine.state() == RunState::Running { clicks: 1 });
        assert_eq!(backend.click_times(), [ms(3000)]);
        engine.stop();
    }

    #[test]
    fn hotkey_start_skips_countdown() {
        let (engine, _clock, backend) = manual_engine();
        assert!(engine.start(StartSource::Hotkey));
        wait_until(|| engine.state() == RunState::Running { clicks: 1 });
        assert_eq!(backend.click_times(), [Duration::ZERO]);
        engine.stop();
    }

    #[test]
    fn stop_during_countdown_cancels_the_run() {
        let (engine, clock, backend) = manual_engine();
        engine.start(StartSource::Button);
        clock.advance(ms(1000));
        engine.stop();
        assert_eq!(engine.state(), RunState::Idle);
        clock.advance(ms(10_000));

        assert!(engine.start(StartSource::Hotkey));
        wait_until(|| engine.state() == RunState::Running { clicks: 1 });
        assert_eq!(backend.clicks().len(), 1);
        engine.stop();
    }

    #[test]
    fn stop_reports_user_reason_and_clicks_sent() {
        let (engine, clock, backend) = manual_engine();
        engine.start(StartSource::Hotkey);
        wait_until(|| engine.state().clicks_sent() == 1);
        clock.advance(ms(100));
        wait_until(|| engine.state().clicks_sent() == 2);
        engine.stop();
        assert_eq!(
            engine.state(),
            RunState::Stopped {
                reason: StopReason::User,
                clicks: 2
            }
        );
        clock.advance(ms(1000));
        engine.start(StartSource::Hotkey);
        wait_until(|| engine.state().clicks_sent() == 1);
        assert_eq!(backend.clicks().len(), 3);
        engine.stop();
    }

    #[test]
    fn toggle_starts_then_stops_and_start_while_active_is_refused() {
        let (engine, _clock, _backend) = manual_engine();
        engine.toggle();
        assert!(engine.state().is_active());
        assert!(!engine.start(StartSource::Button));
        engine.toggle();
        assert!(matches!(
            engine.state(),
            RunState::Stopped {
                reason: StopReason::User,
                ..
            }
        ));
    }

    #[test]
    fn engine_thread_finishes_a_counted_run_after_countdown() {
        let clock = FakeClock::auto();
        let backend = FakeBackend::new(clock.clone());
        let engine = Engine::new(backend.clone(), clock);
        engine.configure(EngineConfig {
            interval: ms(100),
            ..cfg(StopCondition::AfterClicks(3))
        });
        engine.start(StartSource::Button);
        wait_until(|| matches!(engine.state(), RunState::Stopped { .. }));
        assert_eq!(
            engine.state(),
            RunState::Stopped {
                reason: StopReason::ClicksReached,
                clicks: 3
            }
        );
        assert_eq!(backend.click_times(), [3000, 3100, 3200].map(ms));
    }

    #[test]
    fn engine_thread_stops_on_failsafe_and_backend_error() {
        let clock = FakeClock::auto();
        let backend = FakeBackend::new(clock.clone());
        let engine = Engine::new(backend.clone(), clock);
        backend.set_pointer(Some(Point { x: 0.0, y: 0.0 }));
        engine.start(StartSource::Hotkey);
        wait_until(|| matches!(engine.state(), RunState::Stopped { .. }));
        assert_eq!(
            engine.state(),
            RunState::Stopped {
                reason: StopReason::CornerFailsafe,
                clicks: 0
            }
        );

        backend.set_pointer(Some(Point { x: 500.0, y: 500.0 }));
        let e = InputError::Unsupported("Fixed Point");
        backend.fail_clicks_with(Some(e.clone()));
        engine.start(StartSource::Hotkey);
        wait_until(|| {
            engine.state()
                == RunState::Stopped {
                    reason: StopReason::Error(e.clone()),
                    clicks: 0,
                }
        });
    }

    #[test]
    fn engine_thread_uses_configured_stop_duration() {
        let clock = FakeClock::auto();
        let backend = FakeBackend::new(clock.clone());
        let engine = Engine::new(backend.clone(), clock.clone());
        engine.configure(cfg(StopCondition::AfterDuration(ms(250))));
        engine.start(StartSource::Hotkey);
        wait_until(|| matches!(engine.state(), RunState::Stopped { .. }));
        assert_eq!(
            engine.state(),
            RunState::Stopped {
                reason: StopReason::DurationElapsed,
                clicks: 3
            }
        );
        assert_eq!(clock.now(), ms(250));
    }
}
