//! Pure Rust reducer for Q-space's overlay presentation state.
//!
//! Android owns window attachment, animations and framework APIs. Rust owns the
//! state transitions so they are deterministic and unit-testable.

const PANEL_OPEN: u32 = 1 << 0;
const DND_ON: u32 = 1 << 1;
const TOUCH_LOCK_ON: u32 = 1 << 2;
const CALL_BLOCK_ON: u32 = 1 << 3;
const WIFI_OPTIMIZATION_ON: u32 = 1 << 4;
const PANEL_TRANSITIONING: u32 = 1 << 5;

/// Action ids shared with the small Kotlin JNI adapter.
pub fn reduce_overlay_state(state: i32, action: i32, value: i32) -> i32 {
    let mut next = state as u32;
    let enabled = value != 0;

    match action {
        0 => next ^= PANEL_OPEN, // TogglePanel
        1 => set_flag(&mut next, PANEL_OPEN, enabled),
        2 => set_flag(&mut next, DND_ON, enabled),
        3 => set_flag(&mut next, TOUCH_LOCK_ON, enabled),
        4 => set_flag(&mut next, CALL_BLOCK_ON, enabled),
        5 => set_flag(&mut next, WIFI_OPTIMIZATION_ON, enabled),
        6 => {
            set_flag(&mut next, PANEL_OPEN, true);
            set_flag(&mut next, PANEL_TRANSITIONING, true);
        }
        7 => {
            set_flag(&mut next, PANEL_OPEN, true);
            set_flag(&mut next, PANEL_TRANSITIONING, false);
        }
        8 => {
            set_flag(&mut next, PANEL_OPEN, false);
            set_flag(&mut next, PANEL_TRANSITIONING, true);
        }
        9 => {
            set_flag(&mut next, PANEL_OPEN, false);
            set_flag(&mut next, PANEL_TRANSITIONING, false);
        }
        _ => {}
    }

    next as i32
}

fn set_flag(state: &mut u32, flag: u32, enabled: bool) {
    if enabled {
        *state |= flag;
    } else {
        *state &= !flag;
    }
}

/// Stable flag indexes exposed over JNI.
pub fn overlay_flag_enabled(state: i32, flag: i32) -> bool {
    let bit = match flag {
        0 => PANEL_OPEN,
        1 => DND_ON,
        2 => TOUCH_LOCK_ON,
        3 => CALL_BLOCK_ON,
        4 => WIFI_OPTIMIZATION_ON,
        5 => PANEL_TRANSITIONING,
        _ => return false,
    };
    (state as u32 & bit) != 0
}

/// Android NotificationManager interruption filters:
/// ALL = 1, PRIORITY = 2, NONE = 3, ALARMS = 4.
/// Q-space follows the existing behavior: ALL switches to NONE; any other
/// current filter switches back to ALL.
pub fn next_dnd_filter(current_filter: i32) -> i32 {
    if current_filter == 1 { 3 } else { 1 }
}

/// True for Android's active quiet modes: PRIORITY, NONE or ALARMS.
/// ALL and UNKNOWN are treated as not enabled.
pub fn dnd_filter_enabled(current_filter: i32) -> bool {
    matches!(current_filter, 2 | 3 | 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_open_state_is_toggleable_and_settable() {
        let open = reduce_overlay_state(0, 0, 0);
        assert!(overlay_flag_enabled(open, 0));
        let closed = reduce_overlay_state(open, 1, 0);
        assert!(!overlay_flag_enabled(closed, 0));
        let reopened = reduce_overlay_state(closed, 1, 1);
        assert!(overlay_flag_enabled(reopened, 0));
    }

    #[test]
    fn panel_transition_tracks_desired_visibility_before_animation_finishes() {
        let opening = reduce_overlay_state(0, 6, 0);
        assert!(overlay_flag_enabled(opening, 0));
        assert!(overlay_flag_enabled(opening, 5));

        let open = reduce_overlay_state(opening, 7, 0);
        assert!(overlay_flag_enabled(open, 0));
        assert!(!overlay_flag_enabled(open, 5));

        let closing = reduce_overlay_state(open, 8, 0);
        assert!(!overlay_flag_enabled(closing, 0));
        assert!(overlay_flag_enabled(closing, 5));

        let closed = reduce_overlay_state(closing, 9, 0);
        assert!(!overlay_flag_enabled(closed, 0));
        assert!(!overlay_flag_enabled(closed, 5));
    }

    #[test]
    fn panel_can_reverse_direction_while_an_animation_is_in_flight() {
        let opening = reduce_overlay_state(0, 6, 0);
        let closing = reduce_overlay_state(opening, 8, 0);
        assert!(!overlay_flag_enabled(closing, 0));
        assert!(overlay_flag_enabled(closing, 5));

        let reopening = reduce_overlay_state(closing, 6, 0);
        assert!(overlay_flag_enabled(reopening, 0));
        assert!(overlay_flag_enabled(reopening, 5));
    }

    #[test]
    fn overlay_feature_flags_do_not_overwrite_each_other() {
        let state = reduce_overlay_state(0, 3, 1);
        let state = reduce_overlay_state(state, 4, 1);
        let state = reduce_overlay_state(state, 5, 1);
        assert!(overlay_flag_enabled(state, 2));
        assert!(overlay_flag_enabled(state, 3));
        assert!(overlay_flag_enabled(state, 4));
        assert!(!overlay_flag_enabled(state, 1));
    }

    #[test]
    fn feature_flags_can_be_disabled_independently() {
        let state = reduce_overlay_state(0, 2, 1);
        let state = reduce_overlay_state(state, 3, 1);
        let state = reduce_overlay_state(state, 2, 0);
        assert!(!overlay_flag_enabled(state, 1));
        assert!(overlay_flag_enabled(state, 2));
    }

    #[test]
    fn unknown_actions_and_profile_action_are_safe_noops() {
        assert_eq!(reduce_overlay_state(17, 99, 1), 17);
        // Profile state belongs to profiles.rs, not the overlay feature bitset.
        assert_eq!(reduce_overlay_state(17, 10, 2), 17);
        assert!(!overlay_flag_enabled(17, 99));
    }

    #[test]
    fn dnd_filter_toggles_between_all_and_none() {
        assert_eq!(next_dnd_filter(1), 3);
        assert_eq!(next_dnd_filter(3), 1);
        assert_eq!(next_dnd_filter(2), 1);
        assert_eq!(next_dnd_filter(4), 1);
    }
    #[test]
    fn dnd_status_recognizes_each_active_quiet_mode() {
        assert!(!dnd_filter_enabled(0));
        assert!(!dnd_filter_enabled(1));
        assert!(dnd_filter_enabled(2));
        assert!(dnd_filter_enabled(3));
        assert!(dnd_filter_enabled(4));
        assert!(!dnd_filter_enabled(5));
    }
}


/// Toggle one overlay feature using Rust-owned state as the source of truth.
/// Supported action ids are shared with the JNI compatibility layer (2 through 5).
pub fn toggle_overlay_feature(state: i32, action: i32) -> i32 {
    let flag = match action {
        2 => DND_ON,
        3 => TOUCH_LOCK_ON,
        4 => CALL_BLOCK_ON,
        5 => WIFI_OPTIMIZATION_ON,
        _ => return state,
    };
    let currently_enabled = (state as u32 & flag) != 0;
    reduce_overlay_state(state, action, if currently_enabled { 0 } else { 1 })
}

#[cfg(test)]
mod toggle_tests {
    use super::{overlay_flag_enabled, reduce_overlay_state, toggle_overlay_feature};

    #[test]
    fn toggle_updates_only_the_requested_feature() {
        let initial = reduce_overlay_state(0, 3, 1);
        let next = toggle_overlay_feature(initial, 5);
        assert!(overlay_flag_enabled(next, 2));
        assert!(overlay_flag_enabled(next, 4));
        assert!(!overlay_flag_enabled(next, 3));
        assert!(overlay_flag_enabled(next, 0) == false);
    }

    #[test]
    fn toggle_can_enable_then_disable_each_feature() {
        for (action, flag) in [(2, 1), (3, 2), (4, 3), (5, 4)] {
            let enabled = toggle_overlay_feature(0, action);
            assert!(overlay_flag_enabled(enabled, flag));
            let disabled = toggle_overlay_feature(enabled, action);
            assert!(!overlay_flag_enabled(disabled, flag));
        }
    }

    #[test]
    fn invalid_toggle_action_is_a_safe_noop() {
        assert_eq!(toggle_overlay_feature(19, 99), 19);
    }
}
