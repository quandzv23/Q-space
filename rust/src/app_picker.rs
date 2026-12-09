//! Search and ordering policy for the installed-app picker.

/// Return the original app indexes in label order, filtered by label or package name.
/// Labels and package names are supplied by Android's PackageManager compatibility layer.
pub fn filter_sorted_indexes(
    packages: &[String],
    labels: &[String],
    query: &str,
) -> Vec<i32> {
    let count = packages.len().min(labels.len());
    let normalized_query = query.trim().to_lowercase();
    let mut indexes: Vec<usize> = (0..count).collect();

    indexes.sort_by(|left, right| {
        labels[*left]
            .cmp(&labels[*right])
            .then_with(|| left.cmp(right))
    });

    indexes
        .into_iter()
        .filter(|index| {
            normalized_query.is_empty()
                || labels[*index].to_lowercase().contains(&normalized_query)
                || packages[*index].to_lowercase().contains(&normalized_query)
        })
        .map(|index| index as i32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn blank_search_returns_all_apps_sorted_by_label() {
        let packages = strings(&["pkg.z", "pkg.a", "pkg.m"]);
        let labels = strings(&["Zelda", "Alpha", "Mario"]);
        assert_eq!(
            filter_sorted_indexes(&packages, &labels, ""),
            vec![1, 2, 0]
        );
    }

    #[test]
    fn search_matches_labels_without_case_sensitivity() {
        let packages = strings(&["pkg.video", "pkg.game", "pkg.music"]);
        let labels = strings(&["Video Player", "Puzzle Game", "Music"]);
        assert_eq!(
            filter_sorted_indexes(&packages, &labels, "gAmE"),
            vec![1]
        );
    }

    #[test]
    fn search_also_matches_package_names() {
        let packages = strings(&["com.example.game", "com.example.reader"]);
        let labels = strings(&["Arcade", "Books"]);
        assert_eq!(
            filter_sorted_indexes(&packages, &labels, "EXAMPLE.GAME"),
            vec![0]
        );
    }

    #[test]
    fn mismatched_metadata_lengths_are_bounded_safely() {
        let packages = strings(&["pkg.a", "pkg.b"]);
        let labels = strings(&["Beta"]);
        assert_eq!(filter_sorted_indexes(&packages, &labels, ""), vec![0]);
    }
}


/// Match each installed package against the persisted game set.
pub fn game_membership(packages: &[String], games: &[String]) -> Vec<bool> {
    let game_set: std::collections::HashSet<&str> =
        games.iter().map(String::as_str).collect();
    packages
        .iter()
        .map(|package| game_set.contains(package.as_str()))
        .collect()
}

/// Pack filtered app indexes into two groups using the membership snapshot.
/// Layout: [added_count, added_indexes..., available_indexes...].
pub fn partition_game_indexes(membership: &[bool]) -> Vec<i32> {
    let added_count = membership.iter().filter(|included| **included).count();
    let mut result = Vec::with_capacity(membership.len() + 1);
    result.push(added_count as i32);

    for wanted in [true, false] {
        result.extend(
            membership
                .iter()
                .enumerate()
                .filter_map(|(index, included)| {
                    if *included == wanted { Some(index as i32) } else { None }
                }),
        );
    }
    result
}


#[cfg(test)]
mod membership_tests {
    use super::*;

    #[test]
    fn membership_is_returned_in_input_order() {
        let packages = vec![
            "pkg.reader".to_owned(),
            "pkg.game".to_owned(),
            "pkg.video".to_owned(),
        ];
        let games = vec!["pkg.game".to_owned(), "pkg.video".to_owned()];
        assert_eq!(game_membership(&packages, &games), vec![false, true, true]);
    }

    #[test]
    fn partition_packs_added_then_available_indexes_in_input_order() {
        assert_eq!(
            partition_game_indexes(&[false, true, true, false]),
            vec![2, 1, 2, 0, 3]
        );
    }

    #[test]
    fn partition_handles_empty_and_single_group_inputs() {
        assert_eq!(partition_game_indexes(&[]), vec![0]);
        assert_eq!(partition_game_indexes(&[true, true]), vec![2, 0, 1]);
        assert_eq!(partition_game_indexes(&[false, false]), vec![0, 0, 1]);
    }

    #[test]
    fn empty_game_set_marks_every_package_as_available() {
        let packages = vec!["pkg.a".to_owned(), "pkg.b".to_owned()];
        assert_eq!(game_membership(&packages, &[]), vec![false, false]);
    }
}


/// Sort package identifiers using the same deterministic ordering used by game lists.
pub fn sort_package_names(package_names: &[String]) -> Vec<String> {
    let mut sorted = package_names.to_vec();
    sorted.sort();
    sorted
}

/// Resolve the selected game consistently across add/remove/startup flows.
/// A still-valid current selection wins; otherwise prefer the just-added package;
/// finally choose the lexicographically first launchable candidate.
pub fn resolve_game_selection(
    current_selected: Option<&str>,
    preferred_package: Option<&str>,
    launchable_candidates: &[String],
) -> Option<String> {
    let contains = |candidate: &str| {
        !candidate.is_empty() && launchable_candidates.iter().any(|item| item == candidate)
    };

    if let Some(current) = current_selected {
        if contains(current) {
            return Some(current.to_owned());
        }
    }

    if let Some(preferred) = preferred_package {
        if contains(preferred) {
            return Some(preferred.to_owned());
        }
    }

    launchable_candidates
        .iter()
        .filter(|candidate| !candidate.is_empty())
        .min()
        .cloned()
}

#[cfg(test)]
mod package_order_tests {
    use super::{first_sorted_package, resolve_game_selection, sort_package_names};

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn package_names_sort_deterministically_without_dropping_entries() {
        let packages = strings(&["com.z.game", "com.a.game", "com.m.game"]);
        assert_eq!(
            sort_package_names(&packages),
            strings(&["com.a.game", "com.m.game", "com.z.game"])
        );
    }

    #[test]
    fn fallback_selection_is_independent_of_set_iteration_order() {
        let packages = strings(&["com.z.game", "com.m.game", "com.a.game"]);
        assert_eq!(first_sorted_package(&packages).as_deref(), Some("com.a.game"));
    }

    #[test]
    fn fallback_selection_returns_none_for_no_launchable_apps() {
        assert_eq!(first_sorted_package(&[]), None);
    }

    #[test]
    fn game_selection_keeps_current_package_when_still_launchable() {
        let candidates = strings(&["com.z.game", "com.a.game"]);
        assert_eq!(
            resolve_game_selection(Some("com.z.game"), Some("com.a.game"), &candidates).as_deref(),
            Some("com.z.game")
        );
    }

    #[test]
    fn game_selection_prefers_newly_added_package_when_current_is_invalid() {
        let candidates = strings(&["com.z.game", "com.new.game", "com.a.game"]);
        assert_eq!(
            resolve_game_selection(Some("com.removed.game"), Some("com.new.game"), &candidates).as_deref(),
            Some("com.new.game")
        );
    }

    #[test]
    fn game_selection_falls_back_to_deterministic_first_candidate() {
        let candidates = strings(&["com.z.game", "com.m.game", "com.a.game"]);
        assert_eq!(
            resolve_game_selection(None, None, &candidates).as_deref(),
            Some("com.a.game")
        );
    }

    #[test]
    fn game_selection_returns_none_when_no_candidate_is_launchable() {
        assert_eq!(resolve_game_selection(None, Some("com.added"), &[]), None);
        assert_eq!(resolve_game_selection(Some(""), None, &strings(&["", ""])), None);
    }
}
