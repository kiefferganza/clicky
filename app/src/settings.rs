use autoclick_core::{
    Capabilities, ClickAction, ClickKind, EngineConfig, Hotkey, MouseButton, Point, StopCondition,
    TargetMode,
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TargetKind {
    #[default]
    Cursor,
    FixedPoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StopKind {
    #[default]
    UntilStopped,
    AfterClicks,
    AfterDuration,
}

/// Everything the user can set, in the shape the form reads and writes.
/// This is the unit that settings persistence (issue 09) will load and save.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub interval_ms: u64,
    pub jitter_ms: u64,
    pub button: MouseButton,
    pub kind: ClickKind,
    pub target: TargetKind,
    pub fixed_point: Option<Point>,
    pub stop: StopKind,
    pub stop_clicks: u64,
    pub stop_duration_secs: u64,
    pub hotkey: Hotkey,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            interval_ms: 100,
            jitter_ms: 0,
            button: MouseButton::default(),
            kind: ClickKind::default(),
            target: TargetKind::default(),
            fixed_point: None,
            stop: StopKind::default(),
            stop_clicks: 100,
            stop_duration_secs: 60,
            hotkey: Hotkey::default(),
        }
    }
}

impl AppSettings {
    pub fn to_engine_config(&self, caps: Capabilities) -> Result<EngineConfig, String> {
        if self.interval_ms < 1 {
            return Err("Interval must be at least 1 ms.".into());
        }
        let target = match self.target {
            TargetKind::Cursor => TargetMode::Cursor,
            TargetKind::FixedPoint if !caps.fixed_point => {
                return Err("Fixed Point is not available on this platform.".into());
            }
            TargetKind::FixedPoint => TargetMode::FixedPoint(
                self.fixed_point
                    .ok_or("Pick a Fixed Point before using Fixed Point mode.")?,
            ),
        };
        let stop = match self.stop {
            StopKind::UntilStopped => StopCondition::UntilStopped,
            StopKind::AfterClicks if self.stop_clicks < 1 => {
                return Err("Stop after N clicks needs N of at least 1.".into());
            }
            StopKind::AfterClicks => StopCondition::AfterClicks(self.stop_clicks),
            StopKind::AfterDuration if self.stop_duration_secs < 1 => {
                return Err("Stop after a duration needs at least 1 second.".into());
            }
            StopKind::AfterDuration => {
                StopCondition::AfterDuration(Duration::from_secs(self.stop_duration_secs))
            }
        };
        Ok(EngineConfig {
            action: ClickAction {
                button: self.button,
                kind: self.kind,
            },
            interval: Duration::from_millis(self.interval_ms),
            jitter: Duration::from_millis(self.jitter_ms),
            target,
            stop,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FULL: Capabilities = Capabilities::FULL;

    #[test]
    fn defaults_convert() {
        let c = AppSettings::default().to_engine_config(FULL).unwrap();
        assert_eq!(c, EngineConfig::default());
    }

    #[test]
    fn rejects_zero_interval() {
        let s = AppSettings {
            interval_ms: 0,
            ..Default::default()
        };
        assert!(s.to_engine_config(FULL).is_err());
    }

    #[test]
    fn fixed_point_needs_point_and_capability() {
        let mut s = AppSettings {
            target: TargetKind::FixedPoint,
            ..Default::default()
        };
        assert!(s.to_engine_config(FULL).is_err());
        s.fixed_point = Some(Point { x: 1.0, y: 2.0 });
        assert_eq!(
            s.to_engine_config(FULL).unwrap().target,
            TargetMode::FixedPoint(Point { x: 1.0, y: 2.0 })
        );
        let wayland = Capabilities {
            fixed_point: false,
            pointer_position: false,
        };
        assert!(s.to_engine_config(wayland).is_err());
    }

    #[test]
    fn stop_conditions_map_and_validate() {
        let s = AppSettings {
            stop: StopKind::AfterClicks,
            stop_clicks: 5,
            ..Default::default()
        };
        assert_eq!(
            s.to_engine_config(FULL).unwrap().stop,
            StopCondition::AfterClicks(5)
        );
        let s = AppSettings {
            stop: StopKind::AfterDuration,
            stop_duration_secs: 0,
            ..Default::default()
        };
        assert!(s.to_engine_config(FULL).is_err());
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"interval_ms": 7}"#).unwrap();
        assert_eq!(s.interval_ms, 7);
        assert_eq!(s.stop_clicks, 100);
    }
}
