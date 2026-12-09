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
    if active_package.is_empty() || active_package == own_package {
        return ForegroundDecision::Ignore;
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

/// Android's CALL_STATE_RINGING value is 1. Keep the decision separate from
/// TelecomManager.endCall(), which remains an Android framework operation.
pub fn should_reject_call(call_state: i32, has_active_game: bool, blocking_enabled: bool) -> bool {
    call_state == 1 && has_active_game && blocking_enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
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
    fn qspace_itself_does_not_end_game_session() {
        assert_eq!(
            evaluate_foreground("com.qspace", "com.qspace", Some("com.game.one"), &list(&["com.game.one"]), &[]),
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
    fn call_block_policy_requires_ringing_active_game_and_setting() {
        assert!(should_reject_call(1, true, true));
        assert!(!should_reject_call(0, true, true));
        assert!(!should_reject_call(1, false, true));
        assert!(!should_reject_call(1, true, false));
    }

}
