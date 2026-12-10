//! Q-space native core.
//!
//! Android framework objects stay in the compatibility layer. Device policy,
//! performance profiles, sysfs reads/writes and process-management logic live
//! here so they can be tested independently from Android UI code.

mod jni_api;
mod process;
mod profiles;
mod sysfs;
mod settings;
mod watcher;
mod ui;
mod game_state;
mod app_picker;
mod gesture;
mod layout;
mod resolution;

#[cfg(test)]
mod tests {
    use crate::{process::is_valid_package_name, profiles::Profile, sysfs};

    #[test]
    fn parses_cpu_stat_and_computes_usage() {
        let first = sysfs::parse_cpu_stat("cpu  100 20 30 400 50 0 0 0 0 0").unwrap();
        let second = sysfs::parse_cpu_stat("cpu  150 25 45 430 60 0 0 0 0 0").unwrap();
        assert_eq!(first, (450, 600));
        assert_eq!(second, (490, 710));
        assert_eq!(sysfs::cpu_usage_between(first, second), Some(63));
    }

    #[test]
    fn cpu_stat_rejects_invalid_or_short_rows() {
        assert_eq!(sysfs::parse_cpu_stat("intr 123"), None);
        assert_eq!(sysfs::parse_cpu_stat("cpu 1 2"), None);
        assert_eq!(sysfs::parse_cpu_stat("cpu 1 2 3 4"), Some((4, 10)));
    }

    #[test]
    fn gpu_busy_parser_accepts_kernel_variants() {
        assert_eq!(sysfs::parse_percent("12"), Some(12));
        assert_eq!(sysfs::parse_percent("12 %"), Some(12));
        assert_eq!(sysfs::parse_percent("busy: 107"), Some(100));
        assert_eq!(sysfs::parse_percent("unknown"), None);
    }

    #[test]
    fn frequency_selection_uses_nearest_available_step() {
        assert_eq!(sysfs::nearest_frequency(&[130_000, 1_600_000, 2_210_000], 2_190_000), "2210000");
        assert_eq!(sysfs::nearest_frequency(&[], 2_210_000), "2210000");
    }

    #[test]
    fn numeric_sysfs_values_allow_five_percent_rounding() {
        assert!(sysfs::values_match("1196000", "1160000"));
        assert!(!sysfs::values_match("1196000", "1000000"));
        assert!(sysfs::values_match("Static", "static"));
    }

    #[test]
    fn profile_values_are_stable_for_jni() {
        assert_eq!(Profile::from_jint(0), Some(Profile::Balanced));
        assert_eq!(Profile::from_jint(1), Some(Profile::Performance));
        assert_eq!(Profile::from_jint(2), Some(Profile::BatterySaver));
        assert_eq!(Profile::from_jint(3), None);
    }

    #[test]
    fn package_names_are_safe_to_pass_to_root_shell() {
        assert!(is_valid_package_name("com.example.game"));
        assert!(is_valid_package_name("com.samsung.android.game"));
        assert!(!is_valid_package_name("com.example;reboot"));
        assert!(!is_valid_package_name("com.example/game"));
        assert!(!is_valid_package_name(""));
    }
}
