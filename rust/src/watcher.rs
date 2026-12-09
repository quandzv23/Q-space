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
}
