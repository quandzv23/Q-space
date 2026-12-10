//! Pure edge-panel gesture policy used by the Android overlay event adapter.

/// Gesture axes: 0 = undecided, 1 = vertical, 2 = horizontal.
pub fn classify_axis(dx: f32, dy: f32, current_axis: i32) -> i32 {
    if current_axis == 1 || current_axis == 2 {
        return current_axis;
    }
    if !dx.is_finite() || !dy.is_finite() {
        return 0;
    }

    // Ignore tiny finger jitter, then wait for one direction to clearly dominate.
    // This avoids locking a diagonal/noisy first movement into the wrong gesture axis.
    const TOUCH_SLOP_PX: f32 = 18.0;
    const AXIS_DOMINANCE: f32 = 1.2;
    let abs_dx = dx.abs();
    let abs_dy = dy.abs();
    if abs_dx.max(abs_dy) <= TOUCH_SLOP_PX {
        0
    } else if abs_dy > abs_dx * AXIS_DOMINANCE {
        1
    } else if abs_dx > abs_dy * AXIS_DOMINANCE {
        2
    } else {
        0
    }
}

/// Compute a tab Y coordinate while keeping the full touch target onscreen.
pub fn clamp_tab_y(start_y: i32, delta_y: f32, screen_height: i32, tab_height: i32) -> i32 {
    let max_y = (screen_height - tab_height).max(0);
    ((start_y as f32 + delta_y).trunc() as i32).clamp(0, max_y)
}

/// Clamp a saved edge-tab position expressed as a percentage from top to bottom.
pub fn clamp_tab_position_percent(percent: i32) -> i32 {
    percent.clamp(0, 100)
}

/// Convert a 0..100 vertical position into an on-screen Y coordinate.
pub fn tab_y_from_percent(percent: i32, screen_height: i32, tab_height: i32) -> i32 {
    let max_y = (screen_height - tab_height).max(0) as i64;
    ((max_y * clamp_tab_position_percent(percent) as i64 + 50) / 100) as i32
}

/// Convert an absolute Y coordinate into a persistent 0..100 position.
pub fn tab_position_percent_from_y(y: i32, screen_height: i32, tab_height: i32) -> i32 {
    let max_y = (screen_height - tab_height).max(0);
    if max_y == 0 {
        return 50;
    }
    let clamped_y = y.clamp(0, max_y) as i64;
    ((clamped_y * 100 + (max_y as i64 / 2)) / max_y as i64) as i32
}

/// Compute the panel X offset between its hidden and fully-open positions.
pub fn panel_drag_x(start_x: i32, delta_x: f32, panel_width: i32) -> i32 {
    let width = panel_width.max(0);
    ((start_x as f32 + delta_x).trunc() as i32).clamp(-width, 0)
}

/// Return action ids: 0 = tap/toggle, 1 = save vertical position,
/// 2 = open panel, 3 = close panel.
pub fn finish_gesture(axis: i32, start_x: i32, delta_x: f32, panel_width: i32) -> i32 {
    match axis {
        1 => 1,
        2 if panel_drag_x(start_x, delta_x, panel_width) > -(panel_width.max(0) / 2) => 2,
        2 => 3,
        _ => 0,
    }
}

/// Resolve release/cancellation behavior from the complete gesture snapshot.
/// Result ids: 0 = toggle on normal tap, 1 = save vertical position,
/// 2 = open panel, 3 = close panel.
pub fn resolve_finish_action(
    axis: i32,
    start_x: i32,
    delta_x: f32,
    panel_width: i32,
    panel_was_open: bool,
    cancelled: bool,
) -> i32 {
    let action = finish_gesture(axis, start_x, delta_x, panel_width);
    if cancelled && action == 0 {
        if panel_was_open { 2 } else { 3 }
    } else {
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_axis_is_selected_once_when_threshold_is_crossed() {
        assert_eq!(classify_axis(0.0, 0.0, 0), 0);
        assert_eq!(classify_axis(18.0, 0.0, 0), 0);
        assert_eq!(classify_axis(19.0, 0.0, 0), 2);
        assert_eq!(classify_axis(24.0, 20.0, 0), 0);
        assert_eq!(classify_axis(25.0, 20.0, 0), 2);
        assert_eq!(classify_axis(20.0, 25.0, 0), 1);
        assert_eq!(classify_axis(100.0, 0.0, 1), 1);
        assert_eq!(classify_axis(f32::NAN, 30.0, 0), 0);
    }

    #[test]
    fn vertical_tab_drag_is_clamped_to_screen_bounds() {
        assert_eq!(clamp_tab_y(100, -500.0, 800, 190), 0);
        assert_eq!(clamp_tab_y(700, 500.0, 800, 190), 610);
        assert_eq!(clamp_tab_y(200, 20.9, 800, 190), 220);
    }

    #[test]
    fn tab_position_percent_round_trips_and_scales_with_screen_height() {
        assert_eq!(tab_y_from_percent(0, 2400, 190), 0);
        assert_eq!(tab_y_from_percent(50, 2400, 190), 1105);
        assert_eq!(tab_y_from_percent(100, 2400, 190), 2210);
        assert_eq!(tab_position_percent_from_y(1105, 2400, 190), 50);
        assert_eq!(tab_position_percent_from_y(-20, 2400, 190), 0);
        assert_eq!(tab_position_percent_from_y(9999, 2400, 190), 100);
        assert_eq!(tab_position_percent_from_y(100, 100, 190), 50);
        assert_eq!(clamp_tab_position_percent(-10), 0);
        assert_eq!(clamp_tab_position_percent(140), 100);
    }

    #[test]
    fn closed_panel_drag_starts_from_hidden_position() {
        assert_eq!(panel_drag_x(-272, 100.0, 272), -172);
        assert_eq!(panel_drag_x(-272, 1000.0, 272), 0);
        assert_eq!(panel_drag_x(-272, -10.0, 272), -272);
    }

    #[test]
    fn open_panel_drag_starts_from_current_open_position() {
        assert_eq!(panel_drag_x(0, -100.0, 272), -100);
        assert_eq!(panel_drag_x(0, -500.0, 272), -272);
        assert_eq!(panel_drag_x(0, 50.0, 272), 0);
    }

    #[test]
    fn cancelled_tap_restores_the_previous_panel_state_instead_of_toggling() {
        assert_eq!(resolve_finish_action(0, -272, 0.0, 272, false, true), 3);
        assert_eq!(resolve_finish_action(0, 0, 0.0, 272, true, true), 2);
        assert_eq!(resolve_finish_action(0, -272, 0.0, 272, false, false), 0);
    }

    #[test]
    fn cancelled_drag_keeps_the_same_release_policy_as_a_normal_drag() {
        assert_eq!(resolve_finish_action(2, -272, 150.0, 272, false, true), 2);
        assert_eq!(resolve_finish_action(2, 0, -200.0, 272, true, true), 3);
        assert_eq!(resolve_finish_action(1, -272, 0.0, 272, false, true), 1);
    }

    #[test]
    fn release_action_uses_final_panel_position_from_closed_or_open_state() {
        assert_eq!(finish_gesture(0, -272, 0.0, 272), 0);
        assert_eq!(finish_gesture(1, -272, 0.0, 272), 1);

        // Starting closed: move past the halfway point to open.
        assert_eq!(finish_gesture(2, -272, 137.0, 272), 2);
        assert_eq!(finish_gesture(2, -272, 136.0, 272), 3);

        // Starting open: a short left drag keeps the panel open; a larger one closes it.
        assert_eq!(finish_gesture(2, 0, -100.0, 272), 2);
        assert_eq!(finish_gesture(2, 0, -200.0, 272), 3);
    }
}
