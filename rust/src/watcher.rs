//! Foreground-app policy used by the Android UsageStats compatibility service.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum ForegroundDecision {
    Ignore = 0,
    EnterGame = 1,
    LeaveGame = 2,
}

pub fn evaluate_foreground(
    active_package: &str,
    own_package: &str,
    current_game: Option<&str>,
    games: &[String],
    quick_apps: &[String],
) -> ForegroundDecision {
    if active_package.is_empty() {
        return ForegroundDecision::Ignore;
    }
    if active_package == own_package {
        return if current_game.is_some() {
            ForegroundDecision::LeaveGame
        } else {
            ForegroundDecision::Ignore
        };
    }

    let is_game = games.iter().any(|package| package == active_package);
    if is_game && current_game != Some(active_package) {
        return ForegroundDecision::EnterGame;
    }

    let is_quick_app = quick_apps.iter().any(|package| package == active_package);
    if !is_game && current_game.is_some() && !is_quick_app {
        return ForegroundDecision::LeaveGame;
    }

    ForegroundDecision::Ignore
}

use std::sync::{Mutex, OnceLock};

#[derive(Default)]
pub struct ForegroundTracker {
    current_game: Option<String>,
}

impl ForegroundTracker {
    pub fn current_game(&self) -> Option<&str> {
        self.current_game.as_deref()
    }

    pub fn evaluate(
        &mut self,
        active_package: &str,
        own_package: &str,
        games: &[String],
        quick_apps: &[String],
    ) -> ForegroundDecision {
        let decision = evaluate_foreground(
            active_package,
            own_package,
            self.current_game.as_deref(),
            games,
            quick_apps,
        );
        match decision {
            ForegroundDecision::EnterGame => {
                self.current_game = Some(active_package.to_owned());
            }
            ForegroundDecision::LeaveGame => {
                self.current_game = None;
            }
            ForegroundDecision::Ignore => {}
        }
        decision
    }

    pub fn reset(&mut self) {
        self.current_game = None;
    }
}

static TRACKER: OnceLock<Mutex<ForegroundTracker>> = OnceLock::new();

fn tracker() -> &'static Mutex<ForegroundTracker> {
    TRACKER.get_or_init(|| Mutex::new(ForegroundTracker::default()))
}

pub fn evaluate_and_update(
    active_package: &str,
    own_package: &str,
    games: &[String],
    quick_apps: &[String],
) -> ForegroundDecision {
    let mut state = match tracker().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };
    state.evaluate(active_package, own_package, games, quick_apps)
}

pub fn current_game_package() -> Option<String> {
    let state = match tracker().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };
    state.current_game.clone()
}

pub fn reset_current_game() {
    let mut state = match tracker().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };
    state.reset();
}

/// Overlay service side-effect selected by the Rust watcher policy.
/// 0 = no-op, 1 = start/update overlay, 2 = stop overlay.
pub fn overlay_service_action(
    foreground_decision: i32,
    has_active_game: bool,
    bubble_started: bool,
    has_overlay_permission: bool,
) -> i32 {
    if !has_active_game {
        return if bubble_started { 2 } else { 0 };
    }

    if has_overlay_permission && (foreground_decision == 1 || !bubble_started) {
        1
    } else {
        0
    }
}

/// Gate a queued performance-profile write against current watcher lifecycle state.
pub fn should_apply_game_profile(
    stopping: bool,
    profile_snapshot_ready: bool,
    has_active_game: bool,
) -> bool {
    !stopping && profile_snapshot_ready && has_active_game
}

/// Gate a queued baseline restore; do not restore while another game remains active.
pub fn should_restore_default(
    stopping: bool,
    profile_snapshot_ready: bool,
    has_active_game: bool,
) -> bool {
    !stopping && profile_snapshot_ready && !has_active_game
}

/// Android's CALL_STATE_RINGING value is 1. Keep the decision separate from
/// TelecomManager.endCall(), which remains an Android framework operation.
pub fn should_reject_call(call_state: i32, has_active_game: bool, blocking_enabled: bool) -> bool {
    call_state == 1 && has_active_game && blocking_enabled
}

/// Select the newest Android MOVE_TO_FOREGROUND event by its event timestamp.
/// UsageEvents is an Android source; selection policy is kept deterministic in Rust.
pub fn latest_foreground_package(packages: &[String], timestamps_ms: &[i64]) -> Option<String> {
    let count = packages.len().min(timestamps_ms.len());
    let mut latest: Option<(i64, usize)> = None;

    for index in 0..count {
        if packages[index].is_empty() {
            continue;
        }
        match latest {
            Some((timestamp, _)) if timestamps_ms[index] < timestamp => {}
            _ => latest = Some((timestamps_ms[index], index)),
        }
    }

    latest.map(|(_, index)| packages[index].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn latest_foreground_event_uses_timestamp_not_input_order() {
        let packages = list(&["com.old", "com.new", "com.middle"]);
        assert_eq!(
            latest_foreground_package(&packages, &[100, 300, 200]).as_deref(),
            Some("com.new")
        );
    }

    #[test]
    fn latest_foreground_event_uses_last_item_when_timestamps_tie() {
        let packages = list(&["com.first", "com.second"]);
        assert_eq!(
            latest_foreground_package(&packages, &[500, 500]).as_deref(),
            Some("com.second")
        );
    }

    #[test]
    fn latest_foreground_event_handles_empty_and_mismatched_inputs() {
        assert_eq!(latest_foreground_package(&[], &[]), None);
        let packages = list(&["com.valid", "com.ignored"]);
        assert_eq!(latest_foreground_package(&packages, &[10]), Some("com.valid".to_owned()));
        let empty_package = list(&["", "com.valid"]);
        assert_eq!(latest_foreground_package(&empty_package, &[100, 10]), Some("com.valid".to_owned()));
    }

    #[test]
    fn entering_a_selected_game_requests_performance_mode() {
        assert_eq!(
            evaluate_foreground("com.game.one", "com.qspace", None, &list(&["com.game.one"]), &[]),
            ForegroundDecision::EnterGame
        );
    }

    #[test]
    fn same_game_does_not_reapply_profile_every_poll() {
        assert_eq!(
            evaluate_foreground("com.game.one", "com.qspace", Some("com.game.one"), &list(&["com.game.one"]), &[]),
            ForegroundDecision::Ignore
        );
    }

    #[test]
    fn quick_apps_do_not_end_the_active_game_session() {
        assert_eq!(
            evaluate_foreground("com.chat.app", "com.qspace", Some("com.game.one"), &list(&["com.game.one"]), &list(&["com.chat.app"])),
            ForegroundDecision::Ignore
        );
    }

    #[test]
    fn leaving_game_for_another_app_requests_restore() {
        assert_eq!(
            evaluate_foreground("com.browser", "com.qspace", Some("com.game.one"), &list(&["com.game.one"]), &[]),
            ForegroundDecision::LeaveGame
        );
    }

    #[test]
    fn returning_to_qspace_ends_the_active_game_session() {
        assert_eq!(
            evaluate_foreground("com.qspace", "com.qspace", Some("com.game.one"), &list(&["com.game.one"]), &[]),
            ForegroundDecision::LeaveGame
        );
        assert_eq!(
            evaluate_foreground("com.qspace", "com.qspace", None, &list(&["com.game.one"]), &[]),
            ForegroundDecision::Ignore
        );
    }

    #[test]
    fn switching_to_another_selected_game_requests_entry() {
        assert_eq!(
            evaluate_foreground("com.game.two", "com.qspace", Some("com.game.one"), &list(&["com.game.one", "com.game.two"]), &[]),
            ForegroundDecision::EnterGame
        );
    }
    #[test]
    fn tracker_records_entered_game_and_clears_after_leaving() {
        let games = list(&["com.game.one"]);
        let mut tracker = ForegroundTracker::default();
        assert_eq!(
            tracker.evaluate("com.game.one", "com.qspace", &games, &[]),
            ForegroundDecision::EnterGame
        );
        assert_eq!(tracker.current_game(), Some("com.game.one"));
        assert_eq!(
            tracker.evaluate("com.browser", "com.qspace", &games, &[]),
            ForegroundDecision::LeaveGame
        );
        assert_eq!(tracker.current_game(), None);
    }

    #[test]
    fn tracker_updates_game_package_when_switching_games() {
        let games = list(&["com.game.one", "com.game.two"]);
        let mut tracker = ForegroundTracker::default();
        tracker.evaluate("com.game.one", "com.qspace", &games, &[]);
        assert_eq!(
            tracker.evaluate("com.game.two", "com.qspace", &games, &[]),
            ForegroundDecision::EnterGame
        );
        assert_eq!(tracker.current_game(), Some("com.game.two"));
    }

    #[test]
    fn overlay_service_is_started_only_for_an_active_game_with_permission() {
        assert_eq!(overlay_service_action(1, true, false, true), 1);
        assert_eq!(overlay_service_action(0, true, false, true), 1);
        assert_eq!(overlay_service_action(1, true, false, false), 0);
        assert_eq!(overlay_service_action(0, false, false, true), 0);
    }

    #[test]
    fn entering_another_game_refreshes_an_already_running_overlay() {
        assert_eq!(overlay_service_action(1, true, true, true), 1);
        assert_eq!(overlay_service_action(0, true, true, true), 0);
    }

    #[test]
    fn overlay_service_is_stopped_when_no_game_remains() {
        assert_eq!(overlay_service_action(2, false, true, true), 2);
        assert_eq!(overlay_service_action(0, false, true, false), 2);
        assert_eq!(overlay_service_action(0, false, false, true), 0);
    }

    #[test]
    fn profile_operations_obey_stopping_snapshot_and_game_state() {
        assert!(should_apply_game_profile(false, true, true));
        assert!(!should_apply_game_profile(true, true, true));
        assert!(!should_apply_game_profile(false, false, true));
        assert!(!should_apply_game_profile(false, true, false));

        assert!(should_restore_default(false, true, false));
        assert!(!should_restore_default(true, true, false));
        assert!(!should_restore_default(false, false, false));
        assert!(!should_restore_default(false, true, true));
    }

    #[test]
    fn call_block_policy_requires_ringing_active_game_and_setting() {
        assert!(should_reject_call(1, true, true));
        assert!(!should_reject_call(0, true, true));
        assert!(!should_reject_call(1, false, true));
        assert!(!should_reject_call(1, true, false));
    }

}
