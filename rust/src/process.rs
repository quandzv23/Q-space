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

pub fn clear_background_apps(own_package: &str, current_game_package: Option<&str>) -> i32 {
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
        .filter(|package| *package != own_package)
        .filter(|package| Some(*package) != current_game_package)
        .filter(|package| Some(*package) != current_ime_package.as_deref())
        .filter(|package| !KEEP_ALIVE_PACKAGES.contains(package))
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
