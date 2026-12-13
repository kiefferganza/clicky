use autoclick_core::Rect;
use autoclick_input::Platform;

/// The window's outer rect in the coordinate space the platform's backend
/// uses for the pointer, or `None` where the pointer position is unknowable.
///
/// macOS (and the stub, which mimics it) use global logical points, so
/// Tauri's physical values are divided by the scale factor. Windows and X11
/// use physical pixels. Wayland cannot report the pointer at all.
pub fn window_bounds(
    platform: Platform,
    position: (i32, i32),
    size: (u32, u32),
    scale_factor: f64,
) -> Option<Rect> {
    let divisor = match platform {
        Platform::MacOs | Platform::Stub => scale_factor.max(f64::EPSILON),
        Platform::Windows | Platform::X11 => 1.0,
        Platform::Wayland => return None,
    };
    Some(Rect {
        x: f64::from(position.0) / divisor,
        y: f64::from(position.1) / divisor,
        width: f64::from(size.0) / divisor,
        height: f64::from(size.1) / divisor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_divides_by_scale_factor() {
        let r = window_bounds(Platform::MacOs, (200, -100), (840, 1120), 2.0).unwrap();
        assert_eq!((r.x, r.y, r.width, r.height), (100.0, -50.0, 420.0, 560.0));
    }

    #[test]
    fn windows_and_x11_keep_physical_pixels() {
        for p in [Platform::Windows, Platform::X11] {
            let r = window_bounds(p, (-300, 40), (525, 700), 1.25).unwrap();
            assert_eq!((r.x, r.y, r.width, r.height), (-300.0, 40.0, 525.0, 700.0));
        }
    }

    #[test]
    fn wayland_has_no_bounds() {
        assert!(window_bounds(Platform::Wayland, (0, 0), (10, 10), 1.0).is_none());
    }
}
