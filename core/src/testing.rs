//! Fakes for driving the engine deterministically. Enabled by the `testing`
//! feature for other crates.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::engine::JitterRng;
use crate::model::{Capabilities, ClickAction, Point, Rect, TargetMode};
use crate::ports::{Clock, InputBackend, InputError};

/// Virtual clock. In auto mode `sleep` advances time instantly; in manual
/// mode `sleep` blocks until the test calls `advance` (or a real millisecond passes).
pub struct FakeClock {
    now: Mutex<Duration>,
    cv: Condvar,
    manual: bool,
}

impl FakeClock {
    pub fn auto() -> Arc<Self> {
        Arc::new(Self {
            now: Mutex::new(Duration::ZERO),
            cv: Condvar::new(),
            manual: false,
        })
    }

    pub fn manual() -> Arc<Self> {
        Arc::new(Self {
            now: Mutex::new(Duration::ZERO),
            cv: Condvar::new(),
            manual: true,
        })
    }

    pub fn advance(&self, d: Duration) {
        *self.now.lock().unwrap() += d;
        self.cv.notify_all();
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap()
    }

    fn sleep(&self, d: Duration) {
        if !self.manual {
            self.advance(d);
            return;
        }
        let now = self.now.lock().unwrap();
        let target = *now + d;
        if *now < target {
            // Return early after a real millisecond so a caller that raced
            // with `advance` re-checks its own deadline instead of hanging.
            let _ = self.cv.wait_timeout(now, Duration::from_millis(1)).unwrap();
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordedClick {
    pub at: Duration,
    pub action: ClickAction,
    pub target: TargetMode,
}

/// Click sink that records every click with its virtual timestamp.
pub struct FakeBackend {
    clock: Arc<FakeClock>,
    caps: Capabilities,
    pointer: Mutex<Option<Point>>,
    screens: Mutex<Vec<Rect>>,
    clicks: Mutex<Vec<RecordedClick>>,
    error: Mutex<Option<InputError>>,
}

impl FakeBackend {
    pub fn new(clock: Arc<FakeClock>) -> Arc<Self> {
        Arc::new(Self {
            clock,
            caps: Capabilities::FULL,
            pointer: Mutex::new(Some(Point { x: 500.0, y: 500.0 })),
            screens: Mutex::new(vec![Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            }]),
            clicks: Mutex::new(Vec::new()),
            error: Mutex::new(None),
        })
    }

    pub fn set_pointer(&self, p: Option<Point>) {
        *self.pointer.lock().unwrap() = p;
    }

    pub fn set_screens(&self, screens: Vec<Rect>) {
        *self.screens.lock().unwrap() = screens;
    }

    pub fn fail_clicks_with(&self, e: Option<InputError>) {
        *self.error.lock().unwrap() = e;
    }

    pub fn clicks(&self) -> Vec<RecordedClick> {
        self.clicks.lock().unwrap().clone()
    }

    pub fn click_times(&self) -> Vec<Duration> {
        self.clicks().iter().map(|c| c.at).collect()
    }
}

impl InputBackend for FakeBackend {
    fn capabilities(&self) -> Capabilities {
        self.caps
    }

    fn click(&self, action: ClickAction, target: TargetMode) -> Result<(), InputError> {
        if let Some(e) = self.error.lock().unwrap().clone() {
            return Err(e);
        }
        self.clicks.lock().unwrap().push(RecordedClick {
            at: self.clock.now(),
            action,
            target,
        });
        Ok(())
    }

    fn pointer_position(&self) -> Option<Point> {
        *self.pointer.lock().unwrap()
    }

    fn screens(&self) -> Vec<Rect> {
        self.screens.lock().unwrap().clone()
    }
}

/// Returns a fixed sequence of values in [0, 1), repeating the last one.
pub struct ScriptedRng {
    values: Vec<f64>,
    next: AtomicU64,
}

impl ScriptedRng {
    pub fn new(values: Vec<f64>) -> Self {
        Self {
            values,
            next: AtomicU64::new(0),
        }
    }
}

impl JitterRng for ScriptedRng {
    fn next_unit(&mut self) -> f64 {
        let i = self.next.fetch_add(1, Ordering::Relaxed) as usize;
        self.values[i.min(self.values.len() - 1)]
    }
}

/// Poll `cond` until it holds, failing the test after five real seconds.
pub fn wait_until(mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !cond() {
        assert!(Instant::now() < deadline, "condition not reached in time");
        std::thread::yield_now();
    }
}
