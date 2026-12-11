use crate::sysfs::run_root;

const KEEP_ALIVE_PACKAGES: &[&str] = &[
    "com.google.android.youtube",
    "com.google.android.apps.youtube.music",
    "com.spotify.music",
    "com.vng.zingmp3",
    "com.nct.nhaccuatui",
    "com.soundcloud.android",
    "com.zing.mp3",
    "com.google.android.inputmethod.latin",
    "com.samsung.android.honeyboard",
    "com.touchtype.swiftkey",
    "com.sec.android.inputmethod",
];

pub fn is_valid_package_name(package: &str) -> bool {
    !package.is_empty()
        && package
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.')
        && package.contains('.')
        && !package.starts_with('.')
        && !package.ends_with('.')
}

pub fn is_process_alive(package: &str) -> bool {
    if !is_valid_package_name(package) {
        return false;
    }
    run_root(&format!("pidof '{package}'"))
        .map(|output| !output.trim().is_empty())
        .unwrap_or(false)
}

fn should_preserve_package(
    package: &str,
    own_package: &str,
    current_game_package: Option<&str>,
    current_ime_package: Option<&str>,
    quick_apps: &[String],
) -> bool {
    package == own_package
        || Some(package) == current_game_package
        || Some(package) == current_ime_package
        || KEEP_ALIVE_PACKAGES.contains(&package)
        || quick_apps.iter().any(|quick| quick == package)
}

pub fn clear_background_apps(
    own_package: &str,
    current_game_package: Option<&str>,
    quick_apps: &[String],
) -> i32 {
    if !is_valid_package_name(own_package) {
        return -1;
    }

    let package_output = match run_root("pm list packages -3") {
        Some(output) => output,
        None => return -1,
    };

    // Never force-stop the active keyboard; doing so can interrupt text input.
    let current_ime_package = run_root("settings get secure default_input_method")
        .and_then(|output| output.split('/').next().map(str::trim).map(str::to_owned))
        .filter(|package| is_valid_package_name(package));

    let packages: Vec<String> = package_output
        .lines()
        .filter_map(|line| line.trim().strip_prefix("package:"))
        .map(str::trim)
        .filter(|package| is_valid_package_name(package))
        .filter(|package| {
            !should_preserve_package(
                package,
                own_package,
                current_game_package,
                current_ime_package.as_deref(),
                quick_apps,
            )
        })
        .map(str::to_owned)
        .collect();

    let mut stopped = 0;
    for package in packages {
        if run_root(&format!("am force-stop '{package}'")).is_some() {
            stopped += 1;
        }
    }
    stopped
}


#[cfg(test)]
mod clear_ram_tests {
    use super::should_preserve_package;

    #[test]
    fn clear_ram_preserves_user_configured_quick_apps() {
        let quick_apps = vec!["com.example.chat".to_owned()];
        assert!(should_preserve_package(
            "com.example.chat", "com.qspace", Some("com.example.game"), None, &quick_apps
        ));
    }

    #[test]
    fn clear_ram_preserves_current_game_keyboard_and_qspace() {
        let quick_apps: Vec<String> = Vec::new();
        assert!(should_preserve_package(
            "com.qspace", "com.qspace", None, None, &quick_apps
        ));
        assert!(should_preserve_package(
            "com.example.game", "com.qspace", Some("com.example.game"), None, &quick_apps
        ));
        assert!(should_preserve_package(
            "com.example.ime", "com.qspace", None, Some("com.example.ime"), &quick_apps
        ));
    }

    #[test]
    fn clear_ram_preserves_known_media_apps() {
        let quick_apps: Vec<String> = Vec::new();
        assert!(should_preserve_package(
            "com.spotify.music", "com.qspace", None, None, &quick_apps
        ));
        assert!(!should_preserve_package(
            "com.example.unused", "com.qspace", None, None, &quick_apps
        ));
    }
}
