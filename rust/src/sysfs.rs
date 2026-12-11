use std::{io::Read, process::{Command, Stdio}, thread, time::{Duration, Instant}};

pub const CPU0_GOV_PATH: &str = "/sys/devices/system/cpu/cpufreq/policy0/scaling_governor";
pub const CPU0_MAX_FREQ_PATH: &str = "/sys/devices/system/cpu/cpufreq/policy0/scaling_max_freq";
pub const CPU4_GOV_PATH: &str = "/sys/devices/system/cpu/cpufreq/policy4/scaling_governor";
pub const CPU4_MAX_FREQ_PATH: &str = "/sys/devices/system/cpu/cpufreq/policy4/scaling_max_freq";
pub const GPU_MAX_FREQ_PATH: &str = "/sys/kernel/gpu/gpu_max_clock";
pub const GPU_GOVERNOR_PATH: &str = "/sys/kernel/gpu/gpu_governor";
pub const GPU_BUSY_PATH: &str = "/sys/kernel/gpu/gpu_busy";

/// Execute an internally-built command through KernelSU's root binary.
/// Callers must validate user-controlled data before building a command.
pub fn run_root(command: &str) -> Option<String> {
    // Bound root execution so a blocked shell cannot hang watcher or overlay callbacks.
    let mut child = Command::new("su")
        .arg("-c")
        .arg(command)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    // Drain stdout concurrently while the shell is running. Waiting first and
    // reading afterwards can deadlock when a command (for example dumpsys) fills
    // the OS pipe buffer before it exits.
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < Duration::from_secs(8) => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return None;
            }
        }
    };

    let output = reader.join().ok()??;
    if !status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output).trim().to_owned())
}

pub fn root_available() -> bool {
    run_root("id -u")
        .map(|uid| uid.trim() == "0")
        .unwrap_or(false)
}

pub fn read_sysfs(path: &str) -> Option<String> {
    // Prefer direct reads for world-readable /proc and sysfs nodes. Only spawn a
    // privileged shell for OEM nodes whose permissions actually require root.
    if let Some(value) = std::fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    {
        return Some(value);
    }

    // Current call sites use only hard-coded sysfs paths from this module.
    run_root(&format!("cat '{path}'"))
}

pub fn write_sysfs(path: &str, value: &str) -> bool {
    // Values are constants selected by the profile engine, not user input.
    run_root(&format!("printf '%s\\n' '{value}' > '{path}'")).is_some()
}

pub fn write_sysfs_verified(path: &str, value: &str) -> bool {
    for attempt in 0..3 {
        if write_sysfs(path, value) {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(120));
            }
            if read_sysfs(path)
                .map(|actual| values_match(value, &actual))
                .unwrap_or(false)
            {
                return true;
            }
        }
        if attempt < 2 {
            thread::sleep(Duration::from_millis(150));
        }
    }
    false
}

pub fn values_match(target: &str, actual: &str) -> bool {
    match (target.trim().parse::<u64>(), actual.trim().parse::<u64>()) {
        (Ok(target), Ok(actual)) => target.abs_diff(actual) <= (target / 20).max(1),
        _ => actual.trim().eq_ignore_ascii_case(target.trim()),
    }
}

pub fn available_frequencies(scaling_max_freq_path: &str) -> Vec<u64> {
    let available_path = scaling_max_freq_path.replace(
        "scaling_max_freq",
        "scaling_available_frequencies",
    );
    read_sysfs(&available_path)
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|value| value.parse::<u64>().ok())
        .collect()
}

pub fn nearest_frequency(available: &[u64], target: u64) -> String {
    available
        .iter()
        .copied()
        .min_by_key(|frequency| frequency.abs_diff(target))
        .unwrap_or(target)
        .to_string()
}

pub fn parse_cpu_stat(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().find(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("cpu")
    })?;
    let values: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map(str::parse::<u64>)
        .collect::<Result<_, _>>()
        .ok()?;
    if values.len() < 4 {
        return None;
    }

    let idle = values[3].saturating_add(*values.get(4).unwrap_or(&0));
    let total = values.iter().copied().fold(0_u64, u64::saturating_add);
    Some((idle, total))
}

pub fn cpu_usage_between(first: (u64, u64), second: (u64, u64)) -> Option<i32> {
    let idle_delta = second.0.checked_sub(first.0)?;
    let total_delta = second.1.checked_sub(first.1)?;
    if total_delta == 0 || idle_delta > total_delta {
        return None;
    }
    let used = total_delta - idle_delta;
    Some(((used.saturating_mul(100) / total_delta) as i32).clamp(0, 100))
}

pub fn read_cpu_usage_percent() -> i32 {
    // /proc/stat is readable to ordinary apps on Android; avoid spawning a root
    // shell twice every sampling interval just to read public CPU counters.
    let first = match std::fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|stat| parse_cpu_stat(&stat))
    {
        Some(value) => value,
        None => return -1,
    };
    thread::sleep(Duration::from_millis(200));
    let second = match std::fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|stat| parse_cpu_stat(&stat))
    {
        Some(value) => value,
        None => return -1,
    };
    cpu_usage_between(first, second).unwrap_or(-1)
}

pub fn parse_percent(value: &str) -> Option<i32> {
    let digits: String = value
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(|character| character.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i32>().ok().map(|value| value.clamp(0, 100))
}

pub fn read_gpu_usage_percent() -> i32 {
    read_sysfs(GPU_BUSY_PATH)
        .and_then(|value| parse_percent(&value))
        .unwrap_or(-1)
}

pub fn turn_screen_off() -> bool {
    run_root("input keyevent 26").is_some()
}
