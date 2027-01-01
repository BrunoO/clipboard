//! Pure geometry for cursor-positioned window placement.
//!
//! Platform-agnostic and 100% safe: the platform layer (`src/platform/`) supplies the
//! cursor point and the monitor's visible (work-area) rect in a top-left-origin
//! coordinate space; this module only computes the target top-left origin for the
//! window. Coordinate-space conversion (e.g. the macOS bottom-left flip) and rounding
//! are the platform layer's responsibility.
//!
//! Spec: `docs/IMPLEMENTATION_PLAN_CURSOR_POSITIONED_WINDOW.md` §3.

/// Default gap between the cursor and the summoned window's top-left corner, in the
/// facade's screen units (points on macOS, pixels on Windows) — spec §10 decision 2.
pub(crate) const SUMMON_OFFSET: (f64, f64) = (12.0, 20.0);

/// Input for cursor placement, in a top-left-origin screen coordinate space
/// (points on macOS, physical pixels on Windows).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlacementInput {
    /// Cursor position on screen.
    pub(crate) cursor: (f64, f64),
    /// Current window size. Positive by contract (the app enforces a minimum).
    pub(crate) window_size: (f32, f32),
    /// Visible (work-area) rect of the target monitor: `(x, y, width, height)`.
    /// Negative origins are valid (secondary monitors left of / above the primary).
    pub(crate) monitor_visible_rect: (f64, f64, f64, f64),
    /// Gap between the cursor and the window's top-left corner.
    pub(crate) offset: (f64, f64),
}

/// Computes the target top-left origin for a window summoned at the cursor.
///
/// 1. If the window is larger than the monitor's work area on either axis, center
///    it inside the provided rect.
/// 2. Otherwise place the top-left corner at `cursor + offset`.
/// 3. Clamp so the whole window stays inside the rect; negative-origin monitors
///    clamp inside their own rect without wrapping to the primary.
///
/// Returns unrounded coordinates; the caller converts coordinate spaces and rounds.
#[must_use]
pub(crate) const fn compute_cursor_placement(input: PlacementInput) -> (f64, f64) {
    let (rect_x, rect_y, rect_w, rect_h) = input.monitor_visible_rect;
    let win_w = input.window_size.0 as f64;
    let win_h = input.window_size.1 as f64;

    // Window does not fit on this monitor: center it inside the work area.
    if win_w > rect_w || win_h > rect_h {
        return (
            rect_x + (rect_w - win_w) / 2.0,
            rect_y + (rect_h - win_h) / 2.0,
        );
    }

    let max_x = rect_x + rect_w - win_w;
    let max_y = rect_y + rect_h - win_h;
    let raw_x = input.cursor.0 + input.offset.0;
    let raw_y = input.cursor.1 + input.offset.1;
    let x = if raw_x < rect_x {
        rect_x
    } else if raw_x > max_x {
        max_x
    } else {
        raw_x
    };
    let y = if raw_y < rect_y {
        rect_y
    } else if raw_y > max_y {
        max_y
    } else {
        raw_y
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: (f64, f64, f64, f64) = (0.0, 0.0, 1920.0, 1080.0);
    const WIN: (f32, f32) = (660.0, 580.0);
    const OFFSET: (f64, f64) = (12.0, 20.0);

    fn place(cursor: (f64, f64), window: (f32, f32), rect: (f64, f64, f64, f64)) -> (f64, f64) {
        compute_cursor_placement(PlacementInput {
            cursor,
            window_size: window,
            monitor_visible_rect: rect,
            offset: OFFSET,
        })
    }

    #[test]
    fn cursor_with_room_places_window_at_cursor_plus_offset() {
        // 2560x1440 work area: slack is x <= 1900, y <= 860, so (1292, 740) fits.
        let (x, y) = place((1280.0, 720.0), WIN, (0.0, 0.0, 2560.0, 1440.0));
        assert_eq!(x, 1292.0);
        assert_eq!(y, 740.0);
    }

    #[test]
    fn zero_offset_places_top_left_exactly_at_cursor() {
        let (x, y) = compute_cursor_placement(PlacementInput {
            cursor: (500.0, 400.0),
            window_size: WIN,
            monitor_visible_rect: MONITOR,
            offset: (0.0, 0.0),
        });
        assert_eq!(x, 500.0);
        assert_eq!(y, 400.0);
    }

    #[test]
    fn cursor_near_bottom_right_corner_clamps_window_inside_monitor() {
        // Raw origin (1912, 1080) overflows; clamp to max (1260, 500).
        let (x, y) = place((1900.0, 1060.0), WIN, MONITOR);
        assert_eq!(x, 1260.0);
        assert_eq!(y, 500.0);
    }

    #[test]
    fn cursor_at_top_left_corner_keeps_offset_when_room() {
        let (x, y) = place((0.0, 0.0), WIN, MONITOR);
        assert_eq!(x, 12.0);
        assert_eq!(y, 20.0);
    }

    #[test]
    fn window_larger_than_monitor_on_both_axes_is_centered() {
        let (x, y) = place((100.0, 100.0), (2500.0, 1500.0), MONITOR);
        assert_eq!(x, -290.0);
        assert_eq!(y, -210.0);
    }

    #[test]
    fn window_wider_but_shorter_than_monitor_is_centered() {
        let (x, y) = place((960.0, 540.0), (2500.0, 400.0), MONITOR);
        assert_eq!(x, -290.0);
        assert_eq!(y, 340.0);
    }

    #[test]
    fn window_exactly_monitor_sized_fills_rect_with_zero_slack() {
        let (x, y) = place((500.0, 500.0), (1920.0, 1080.0), MONITOR);
        assert_eq!(x, 0.0);
        assert_eq!(y, 0.0);
    }

    #[test]
    fn negative_origin_monitor_left_of_primary_clamps_inside_without_wrapping() {
        // Secondary display left of the primary: work area (-1920, 0, 1920, 1080).
        let rect = (-1920.0, 0.0, 1920.0, 1080.0);
        let (x, y) = place((-2000.0, 400.0), WIN, rect);
        // Raw x (-1988) is left of the rect → clamp to the rect's left edge.
        assert_eq!(x, -1920.0);
        assert_eq!(y, 420.0);
        // Window stays fully inside the negative rect.
        assert!(x + f64::from(WIN.0) <= rect.0 + rect.2);
    }

    #[test]
    fn negative_origin_monitor_above_primary_clamps_inside_without_wrapping() {
        // Secondary display above the primary: work area (0, -1080, 1920, 1080).
        let rect = (0.0, -1080.0, 1920.0, 1080.0);
        let (x, y) = place((500.0, -1200.0), WIN, rect);
        // Raw y (-1180) sits above the rect → clamp to the rect's top edge.
        assert_eq!(x, 512.0);
        assert_eq!(y, -1080.0);
        // Window stays fully inside the negative rect.
        assert!(y + f64::from(WIN.1) <= rect.1 + rect.3);
    }

    #[test]
    fn menu_bar_offset_work_area_clamps_to_work_area_not_frame() {
        // Work area below a 25 pt menu bar: (0, 25, 1920, 1055).
        let rect = (0.0, 25.0, 1920.0, 1055.0);
        let (x, y) = place((960.0, 0.0), WIN, rect);
        // Raw y (20) sits above the work area → clamp to 25, never under the menu bar.
        assert_eq!(x, 972.0);
        assert_eq!(y, 25.0);
    }

    #[test]
    fn const_eval_smoke_test() {
        const PLACED: (f64, f64) = compute_cursor_placement(PlacementInput {
            cursor: (1280.0, 720.0),
            window_size: WIN,
            monitor_visible_rect: (0.0, 0.0, 2560.0, 1440.0),
            offset: OFFSET,
        });
        assert_eq!(PLACED, (1292.0, 740.0));
    }
}
