use autoclick_core::{RunState, StopReason};
use serde::Serialize;

#[derive(Debug, Serialize, PartialEq)]
pub struct Status {
    pub phase: &'static str,
    pub remaining_secs: f64,
    pub clicks: u64,
    pub reason: Option<String>,
}

pub fn describe(state: &RunState) -> Status {
    let (phase, remaining_secs, reason) = match state {
        RunState::Idle => ("idle", 0.0, None),
        RunState::CountingDown { remaining } => ("counting_down", remaining.as_secs_f64(), None),
        RunState::Running { .. } => ("running", 0.0, None),
        RunState::Stopped { reason, .. } => ("stopped", 0.0, Some(describe_reason(reason))),
    };
    Status {
        phase,
        remaining_secs,
        clicks: state.clicks_sent(),
        reason,
    }
}

fn describe_reason(reason: &StopReason) -> String {
    match reason {
        StopReason::User => "Stopped by you".into(),
        StopReason::ClicksReached => "Reached the click count".into(),
        StopReason::DurationElapsed => "Duration elapsed".into(),
        StopReason::CornerFailsafe => "Corner Failsafe: pointer reached a screen corner".into(),
        StopReason::Error(e) => format!("Error: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use autoclick_core::{InputError, Permission};
    use std::time::Duration;

    #[test]
    fn countdown_reports_remaining_seconds() {
        let s = describe(&RunState::CountingDown {
            remaining: Duration::from_millis(2400),
        });
        assert_eq!(s.phase, "counting_down");
        assert!((s.remaining_secs - 2.4).abs() < 1e-9);
    }

    #[test]
    fn stopped_carries_reason_and_clicks() {
        let s = describe(&RunState::Stopped {
            reason: StopReason::Error(InputError::PermissionDenied(Permission::Accessibility)),
            clicks: 3,
        });
        assert_eq!(s.clicks, 3);
        assert!(s.reason.unwrap().starts_with("Error: missing permission"));
    }
}
