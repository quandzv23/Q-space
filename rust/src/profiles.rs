use std::sync::{Mutex, OnceLock};

use crate::sysfs::{
    available_frequencies, nearest_frequency, read_sysfs, write_sysfs_verified, CPU0_GOV_PATH,
    CPU0_MAX_FREQ_PATH, CPU4_GOV_PATH, CPU4_MAX_FREQ_PATH, GPU_GOVERNOR_PATH,
    GPU_MAX_FREQ_PATH,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Profile {
    Balanced,
    Performance,
    BatterySaver,
}

impl Profile {
    pub fn from_jint(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Balanced),
            1 => Some(Self::Performance),
            2 => Some(Self::BatterySaver),
            _ => None,
        }
    }
}

static ACTIVE_PROFILE: OnceLock<Mutex<Profile>> = OnceLock::new();

fn active_profile() -> &'static Mutex<Profile> {
    ACTIVE_PROFILE.get_or_init(|| Mutex::new(Profile::Balanced))
}

fn set_active_profile(profile: Profile) {
    let mut active = match active_profile().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };
    *active = profile;
}

/// Profile that the sysfs engine most recently applied successfully.
pub fn current_profile_index() -> i32 {
    let active = match active_profile().lock() {
        Ok(value) => *value,
        Err(poisoned) => *poisoned.into_inner(),
    };
    active as i32
}

#[derive(Clone, Debug)]
struct Defaults {
    cpu_governor: String,
    cpu0_max_freq: String,
    cpu4_max_freq: String,
    gpu_max_freq: String,
    gpu_governor: String,
    gpu_governor_captured: bool,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            cpu_governor: "schedutil".to_owned(),
            cpu0_max_freq: "2002000".to_owned(),
            cpu4_max_freq: "2002000".to_owned(),
            gpu_max_freq: "1001000".to_owned(),
            gpu_governor: "Default".to_owned(),
            gpu_governor_captured: false,
        }
    }
}

static DEFAULTS: OnceLock<Mutex<Defaults>> = OnceLock::new();

fn defaults() -> &'static Mutex<Defaults> {
    DEFAULTS.get_or_init(|| Mutex::new(Defaults::default()))
}

pub fn capture_current_as_default() {
    let mut captured = match defaults().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };

    captured.cpu_governor = read_sysfs(CPU4_GOV_PATH).unwrap_or(captured.cpu_governor.clone());
    captured.cpu0_max_freq =
        read_sysfs(CPU0_MAX_FREQ_PATH).unwrap_or(captured.cpu0_max_freq.clone());
    captured.cpu4_max_freq =
        read_sysfs(CPU4_MAX_FREQ_PATH).unwrap_or(captured.cpu4_max_freq.clone());
    captured.gpu_max_freq =
        read_sysfs(GPU_MAX_FREQ_PATH).unwrap_or(captured.gpu_max_freq.clone());

    if let Some(governor) = read_sysfs(GPU_GOVERNOR_PATH) {
        captured.gpu_governor = governor;
        captured.gpu_governor_captured = true;
    }
}

pub fn apply_profile(profile: Profile) -> Vec<String> {
    let default = match defaults().lock() {
        Ok(value) => value.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    let cpu0_frequencies = available_frequencies(CPU0_MAX_FREQ_PATH);
    let cpu4_frequencies = available_frequencies(CPU4_MAX_FREQ_PATH);
    let mut failed = Vec::new();

    let mut check = |label: &str, ok: bool| {
        if !ok {
            failed.push(label.to_owned());
        }
    };

    match profile {
        Profile::Performance => {
            check("CPU nhỏ - governor", write_sysfs_verified(CPU0_GOV_PATH, "performance"));
            check("CPU lớn - governor", write_sysfs_verified(CPU4_GOV_PATH, "performance"));
            check(
                "CPU nhỏ - tần số",
                write_sysfs_verified(
                    CPU0_MAX_FREQ_PATH,
                    &nearest_frequency(&cpu0_frequencies, 2_210_000),
                ),
            );
            check(
                "CPU lớn - tần số",
                write_sysfs_verified(
                    CPU4_MAX_FREQ_PATH,
                    &nearest_frequency(&cpu4_frequencies, 2_210_000),
                ),
            );
            check("GPU - governor", write_sysfs_verified(GPU_GOVERNOR_PATH, "Static"));
            check("GPU - tần số", write_sysfs_verified(GPU_MAX_FREQ_PATH, "1196000"));
        }
        Profile::Balanced => {
            check("CPU nhỏ - governor", write_sysfs_verified(CPU0_GOV_PATH, "schedutil"));
            check("CPU lớn - governor", write_sysfs_verified(CPU4_GOV_PATH, "schedutil"));
            check(
                "CPU nhỏ - tần số",
                write_sysfs_verified(CPU0_MAX_FREQ_PATH, &default.cpu0_max_freq),
            );
            check(
                "CPU lớn - tần số",
                write_sysfs_verified(
                    CPU4_MAX_FREQ_PATH,
                    &nearest_frequency(&cpu4_frequencies, 2_106_000),
                ),
            );
            if default.gpu_governor_captured {
                check(
                    "GPU - governor",
                    write_sysfs_verified(GPU_GOVERNOR_PATH, &default.gpu_governor),
                );
            }
            check("GPU - tần số", write_sysfs_verified(GPU_MAX_FREQ_PATH, "1001000"));
        }
        Profile::BatterySaver => {
            check("CPU nhỏ - governor", write_sysfs_verified(CPU0_GOV_PATH, "powersave"));
            check("CPU lớn - governor", write_sysfs_verified(CPU4_GOV_PATH, "powersave"));
            check(
                "CPU nhỏ - tần số",
                write_sysfs_verified(CPU0_MAX_FREQ_PATH, &default.cpu0_max_freq),
            );
            check(
                "CPU lớn - tần số",
                write_sysfs_verified(CPU4_MAX_FREQ_PATH, &default.cpu4_max_freq),
            );
            if default.gpu_governor_captured {
                check(
                    "GPU - governor",
                    write_sysfs_verified(GPU_GOVERNOR_PATH, &default.gpu_governor),
                );
            }
            check(
                "GPU - tần số",
                write_sysfs_verified(GPU_MAX_FREQ_PATH, &default.gpu_max_freq),
            );
        }
    }

    if failed.is_empty() {
        set_active_profile(profile);
    }
    failed
}

pub fn restore_defaults() -> bool {
    let default = match defaults().lock() {
        Ok(value) => value.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    let mut results = vec![
        write_sysfs_verified(CPU0_GOV_PATH, &default.cpu_governor),
        write_sysfs_verified(CPU4_GOV_PATH, &default.cpu_governor),
        write_sysfs_verified(CPU0_MAX_FREQ_PATH, &default.cpu0_max_freq),
        write_sysfs_verified(CPU4_MAX_FREQ_PATH, &default.cpu4_max_freq),
        write_sysfs_verified(GPU_MAX_FREQ_PATH, &default.gpu_max_freq),
    ];

    if default.gpu_governor_captured {
        results.push(write_sysfs_verified(
            GPU_GOVERNOR_PATH,
            &default.gpu_governor,
        ));
    }
    let restored = results.into_iter().all(|result| result);
    if restored {
        set_active_profile(Profile::Balanced);
    }
    restored
}
