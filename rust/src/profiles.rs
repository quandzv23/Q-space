use std::sync::{Mutex, MutexGuard, OnceLock};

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

// Serialize every root/sysfs profile transaction across all JNI callers.
// GameWatcherService and OverlayBubbleService may invoke the core from different threads.
static PROFILE_OPERATION_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock_profile_operation() -> MutexGuard<'static, ()> {
    PROFILE_OPERATION_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefaultsSnapshot {
    pub cpu_governor: String,
    pub cpu0_max_freq: String,
    pub cpu4_max_freq: String,
    pub gpu_max_freq: String,
    pub gpu_governor: String,
    pub gpu_governor_captured: bool,
}

impl DefaultsSnapshot {
    /// Stable line-based format for the five single-line sysfs values and capture flag.
    pub fn encode(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            self.cpu_governor,
            self.cpu0_max_freq,
            self.cpu4_max_freq,
            self.gpu_max_freq,
            self.gpu_governor,
            if self.gpu_governor_captured { "1" } else { "0" }
        )
    }

    pub fn decode(raw: &str) -> Option<Self> {
        let mut lines = raw.lines();
        let cpu_governor = lines.next()?.trim().to_owned();
        let cpu0_max_freq = lines.next()?.trim().to_owned();
        let cpu4_max_freq = lines.next()?.trim().to_owned();
        let gpu_max_freq = lines.next()?.trim().to_owned();
        let gpu_governor = lines.next()?.trim().to_owned();
        let gpu_governor_captured = match lines.next()?.trim() {
            "1" => true,
            "0" => false,
            _ => return None,
        };

        if lines.next().is_some()
            || cpu_governor.is_empty()
            || cpu0_max_freq.parse::<u64>().is_err()
            || cpu4_max_freq.parse::<u64>().is_err()
            || gpu_max_freq.parse::<u64>().is_err()
            || (gpu_governor_captured && gpu_governor.is_empty())
        {
            return None;
        }

        Some(Self {
            cpu_governor,
            cpu0_max_freq,
            cpu4_max_freq,
            gpu_max_freq,
            gpu_governor,
            gpu_governor_captured,
        })
    }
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

impl From<DefaultsSnapshot> for Defaults {
    fn from(snapshot: DefaultsSnapshot) -> Self {
        Self {
            cpu_governor: snapshot.cpu_governor,
            cpu0_max_freq: snapshot.cpu0_max_freq,
            cpu4_max_freq: snapshot.cpu4_max_freq,
            gpu_max_freq: snapshot.gpu_max_freq,
            gpu_governor: snapshot.gpu_governor,
            gpu_governor_captured: snapshot.gpu_governor_captured,
        }
    }
}

impl From<&Defaults> for DefaultsSnapshot {
    fn from(defaults: &Defaults) -> Self {
        Self {
            cpu_governor: defaults.cpu_governor.clone(),
            cpu0_max_freq: defaults.cpu0_max_freq.clone(),
            cpu4_max_freq: defaults.cpu4_max_freq.clone(),
            gpu_max_freq: defaults.gpu_max_freq.clone(),
            gpu_governor: defaults.gpu_governor.clone(),
            gpu_governor_captured: defaults.gpu_governor_captured,
        }
    }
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

pub fn capture_current_as_default() -> Option<DefaultsSnapshot> {
    let _operation = lock_profile_operation();
    let cpu_governor = read_sysfs(CPU4_GOV_PATH)?;
    let cpu0_max_freq = read_sysfs(CPU0_MAX_FREQ_PATH)?;
    let cpu4_max_freq = read_sysfs(CPU4_MAX_FREQ_PATH)?;
    let gpu_max_freq = read_sysfs(GPU_MAX_FREQ_PATH)?;

    if cpu_governor.is_empty()
        || cpu0_max_freq.parse::<u64>().is_err()
        || cpu4_max_freq.parse::<u64>().is_err()
        || gpu_max_freq.parse::<u64>().is_err()
    {
        return None;
    }

    let (gpu_governor, gpu_governor_captured) = match read_sysfs(GPU_GOVERNOR_PATH) {
        Some(governor) if !governor.is_empty() => (governor, true),
        _ => ("Default".to_owned(), false),
    };
    let snapshot = DefaultsSnapshot {
        cpu_governor,
        cpu0_max_freq,
        cpu4_max_freq,
        gpu_max_freq,
        gpu_governor,
        gpu_governor_captured,
    };

    store_default_snapshot(snapshot.clone());
    Some(snapshot)
}

fn store_default_snapshot(snapshot: DefaultsSnapshot) {
    let mut captured = match defaults().lock() {
        Ok(value) => value,
        Err(poisoned) => poisoned.into_inner(),
    };
    *captured = Defaults::from(snapshot);
}

/// Load the baseline captured before a previous service/process lifetime.
pub fn load_default_snapshot(snapshot: DefaultsSnapshot) {
    let _operation = lock_profile_operation();
    store_default_snapshot(snapshot);
}

pub fn apply_profile(profile: Profile) -> Vec<String> {
    let _operation = lock_profile_operation();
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
    let _operation = lock_profile_operation();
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


#[cfg(test)]
mod snapshot_tests {
    use super::*;

    fn sample() -> DefaultsSnapshot {
        DefaultsSnapshot {
            cpu_governor: "schedutil".to_owned(),
            cpu0_max_freq: "2002000".to_owned(),
            cpu4_max_freq: "2002000".to_owned(),
            gpu_max_freq: "1001000".to_owned(),
            gpu_governor: "Default".to_owned(),
            gpu_governor_captured: true,
        }
    }

    #[test]
    fn default_snapshot_round_trips() {
        let snapshot = sample();
        assert_eq!(DefaultsSnapshot::decode(&snapshot.encode()), Some(snapshot));
    }

    #[test]
    fn malformed_default_snapshot_is_rejected() {
        assert!(DefaultsSnapshot::decode("").is_none());
        assert!(DefaultsSnapshot::decode("schedutil\nnope\n2002000\n1001000\nDefault\n1").is_none());
        assert!(DefaultsSnapshot::decode("schedutil\n2002000\n2002000\n1001000\nDefault\nmaybe").is_none());
    }
}
