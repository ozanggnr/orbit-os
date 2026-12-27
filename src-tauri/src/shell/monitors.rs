//! Screen geometry in physical pixels. Only the primary monitor is supported for now (the project plan §1.5).

/// Size of the floating window, in logical pixels.
pub const FLOATING_SIZE: (f64, f64) = (1280.0, 800.0);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    /// This area grown by `margin` pixels on every side (never negative in size).
    pub fn inflated(self, margin: i32) -> Self {
        Self {
            x: self.x.saturating_sub(margin),
            y: self.y.saturating_sub(margin),
            width: self.width.saturating_add(margin.saturating_mul(2)).max(0),
            height: self.height.saturating_add(margin.saturating_mul(2)).max(0),
        }
    }

    pub fn contains(self, other: Self) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.x + self.width >= other.x + other.width
            && self.y + self.height >= other.y + other.height
    }

    /// An area of `size` logical pixels in the middle of this one, but never larger than it.
    pub fn centered(self, size: (f64, f64), scale_factor: f64) -> Self {
        let fit = |logical: f64, available: i32| {
            // Screen sizes are far below the limits of i32, and `as` saturates.
            ((logical * scale_factor).round() as i32).clamp(0, available.max(0))
        };
        let (width, height) = (fit(size.0, self.width), fit(size.1, self.height));
        Self {
            x: self.x + (self.width - width) / 2,
            y: self.y + (self.height - height) / 2,
            width,
            height,
        }
    }
}

/// Where a window goes after the monitors changed: unchanged (`None`) while its middle is still on
/// a monitor, otherwise the same size in the middle of `primary` (smaller if `primary` is). A
/// window that a removed monitor stranded would otherwise be on no screen at all.
pub fn rehome(window: Area, monitors: &[Area], primary: Area) -> Option<Area> {
    let middle = (
        window.x.saturating_add(window.width / 2),
        window.y.saturating_add(window.height / 2),
    );
    let is_on_a_monitor = monitors.iter().any(|monitor| {
        middle.0 >= monitor.x
            && middle.0 < monitor.x.saturating_add(monitor.width)
            && middle.1 >= monitor.y
            && middle.1 < monitor.y.saturating_add(monitor.height)
    });
    if is_on_a_monitor {
        return None;
    }
    let width = window.width.min(primary.width).max(0);
    let height = window.height.min(primary.height).max(0);
    Some(Area {
        x: primary.x + (primary.width - width) / 2,
        y: primary.y + (primary.height - height) / 2,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    #[test]
    fn an_area_contains_itself_and_smaller_ones_only() {
        let work_area = Area {
            height: 1032,
            ..SCREEN
        };
        assert!(SCREEN.contains(SCREEN));
        assert!(SCREEN.contains(work_area));
        assert!(!work_area.contains(SCREEN));
        assert!(!SCREEN.contains(Area { x: -1, ..SCREEN }));
        assert!(!Area::default().contains(SCREEN));
    }

    #[test]
    fn a_floating_window_is_centered_and_scaled() {
        let window = SCREEN.centered((1280.0, 800.0), 1.0);
        assert_eq!(
            window,
            Area {
                x: 320,
                y: 140,
                width: 1280,
                height: 800
            }
        );
        // 200% on the same screen: it has to fit.
        assert_eq!(SCREEN.centered((1280.0, 800.0), 2.0), SCREEN);
    }
}
