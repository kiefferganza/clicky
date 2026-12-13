//! Auto Click core: domain types and the ports the Click Run engine uses to
//! reach the OS. Contains no OS-specific code.

pub mod engine;
pub mod model;
pub mod ports;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use engine::*;
pub use model::*;
pub use ports::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hotkey_is_f6() {
        assert_eq!(Hotkey::default().key, Key::F(6));
        assert_eq!(Hotkey::default().modifiers, Modifiers::default());
    }

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
        };
        assert!(r.contains(Point { x: 0.0, y: 0.0 }));
        assert!(!r.contains(Point { x: 10.0, y: 5.0 }));
    }
}
