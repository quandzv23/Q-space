//! Process-local state for the selected game shown by the main screen.

use std::sync::{Mutex, OnceLock};

static SELECTED_GAME: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn selected_game_lock() -> &'static Mutex<Option<String>> {
    SELECTED_GAME.get_or_init(|| Mutex::new(None))
}

/// Set the currently selected package. Passing None clears the selection.
pub fn set_selected_game(package_name: Option<String>) {
    let mut selected = match selected_game_lock().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };
    *selected = package_name;
}

/// Resolve and commit a selection while holding the state lock for the entire transition.
pub fn resolve_and_set_game_selection(
    preferred_package: Option<&str>,
    launchable_candidates: &[String],
) -> Option<String> {
    let mut selected = match selected_game_lock().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };
    let resolved = crate::app_picker::resolve_game_selection(
        selected.as_deref(),
        preferred_package,
        launchable_candidates,
    );
    *selected = resolved.clone();
    resolved
}

/// Return a snapshot of the selected package.
pub fn selected_game() -> Option<String> {
    match selected_game_lock().lock() {
        Ok(value) => value.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_game_round_trips() {
        set_selected_game(Some("com.example.game".to_owned()));
        assert_eq!(selected_game().as_deref(), Some("com.example.game"));
    }

    #[test]
    fn selected_game_can_be_cleared() {
        set_selected_game(Some("com.example.game".to_owned()));
        set_selected_game(None);
        assert_eq!(selected_game(), None);
    }
}
