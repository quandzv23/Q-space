//! Per-package game render downscaling.
//!
//! Newer Android builds expose custom GameManager interventions. Android 12 has
//! per-package Compatibility Framework changes instead. Both backends snapshot
//! the pre-existing state and restore only the changes Q-space took ownership of.

use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::process::is_valid_package_name;
use crate::sysfs::{root_available, run_root};

static OPERATION_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub fn lock_resolution_operation() -> MutexGuard<'static, ()> {
    OPERATION_LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

const SCALES: &[u8] = &[30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90];
const COMPAT_DOWNSCALED: u64 = 168_419_799;
const COMPAT_DOWNSCALE_IDS: [(u8, u64); 13] = [
    (30, 189_970_040), (35, 189_969_749), (40, 189_970_038),
    (45, 189_969_782), (50, 176_926_741), (55, 189_970_036),
    (60, 176_926_771), (65, 189_969_744), (70, 176_926_829),
    (75, 189_969_779), (80, 176_926_753), (85, 189_969_734),
    (90, 182_811_243),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CompatState { Unset, Enabled, Disabled }

impl CompatState {
    fn encode(self) -> char {
        match self { Self::Unset => 'U', Self::Enabled => 'E', Self::Disabled => 'D' }
    }
    fn decode(value: char) -> Option<Self> {
        match value { 'U' => Some(Self::Unset), 'E' => Some(Self::Enabled), 'D' => Some(Self::Disabled), _ => None }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Backend { GameManager, CompatibilityFramework }

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedResolution {
    pub package: String,
    pub scale_percent: u8,
    /// GameManager's previous mode, or a versioned serialized compat-state snapshot.
    pub original_mode: String,
    pub applied_fingerprint: String,
}

impl SavedResolution {
    pub fn encode(&self) -> String {
        format!("{}|{}|{}|{}", self.package, self.scale_percent, self.original_mode, self.applied_fingerprint)
    }

    pub fn decode(raw: &str) -> Option<Self> {
        let mut parts = raw.splitn(4, '|');
        let package = parts.next()?.to_owned();
        let scale_percent = parts.next()?.parse::<u8>().ok()?;
        let original_mode = parts.next()?.to_owned();
        let applied_fingerprint = parts.next()?.to_owned();
        let valid_original = valid_mode(&original_mode) || decode_compat_snapshot(&original_mode).is_some();
        if !is_valid_package_name(&package) || !SCALES.contains(&scale_percent)
            || !valid_original || applied_fingerprint.is_empty() {
            return None;
        }
        Some(Self { package, scale_percent, original_mode, applied_fingerprint })
    }
}

pub fn scale_ratio(percent: u8) -> Option<&'static str> {
    match percent {
        30 => Some("0.3"), 35 => Some("0.35"), 40 => Some("0.4"),
        45 => Some("0.45"), 50 => Some("0.5"), 55 => Some("0.55"),
        60 => Some("0.6"), 65 => Some("0.65"), 70 => Some("0.7"),
        75 => Some("0.75"), 80 => Some("0.8"), 85 => Some("0.85"),
        90 => Some("0.9"), _ => None,
    }
}

fn valid_mode(mode: &str) -> bool {
    matches!(mode, "standard" | "performance" | "battery" | "custom")
}

fn run(command: &str) -> Result<String, String> {
    run_root(command).ok_or_else(|| format!("Root command failed: {command}"))
}

fn game_manager_available() -> bool {
    let Ok(help) = run("cmd game help") else { return false };
    let help = help.to_ascii_lowercase();
    help.contains("--downscale") && help.contains("list-configs")
        && help.contains("list-modes") && help.contains("reset") && help.contains("set")
}

fn compat_change_ids() -> [u64; 14] {
    let mut ids = [0_u64; 14];
    ids[0] = COMPAT_DOWNSCALED;
    for (index, (_, id)) in COMPAT_DOWNSCALE_IDS.iter().enumerate() {
        ids[index + 1] = *id;
    }
    ids
}

fn map_entry(line: &str, map_name: &str, package: &str) -> Option<String> {
    let marker = format!("{map_name}={{");
    let start = line.find(&marker)? + marker.len();
    let rest = &line[start..];
    let end = rest.find('}')?;
    rest[..end].split(", ").find_map(|entry| {
        let (name, value) = entry.split_once('=')?;
        (name.trim() == package).then(|| value.trim().to_owned())
    })
}

fn parse_bool_state(value: &str) -> Option<CompatState> {
    match value.trim() {
        "true" => Some(CompatState::Enabled),
        "false" => Some(CompatState::Disabled),
        _ => None,
    }
}

fn parse_compat_line(line: &str, package: &str) -> Result<CompatState, String> {
    let evaluated = map_entry(line, "packageOverrides", package)
        .map(|value| parse_bool_state(&value)
            .ok_or_else(|| "Compat packageOverrides có định dạng không nhận diện.".to_owned()))
        .transpose()?;
    let raw = map_entry(line, "rawOverrides", package);
    let raw_state = raw.as_deref()
        .map(|value| parse_bool_state(value).ok_or_else(|| {
            "Package có version-scoped compat override; không thể bảo toàn chính xác.".to_owned()
        }))
        .transpose()?;

    if let (Some(a), Some(b)) = (evaluated, raw_state) {
        if a != b { return Err("Compat raw/evaluated override không đồng nhất.".to_owned()); }
    }
    Ok(raw_state.or(evaluated).unwrap_or(CompatState::Unset))
}

fn read_compat_snapshot_from_dump(dump: &str, package: &str) -> Result<Vec<CompatState>, String> {
    let mut states = Vec::with_capacity(14);
    for change_id in compat_change_ids() {
        let marker = format!("ChangeId({change_id};");
        let line = dump.lines().find(|line| line.contains(&marker))
            .ok_or_else(|| format!("ROM không công bố Compatibility Change ID {change_id}."))?;
        states.push(parse_compat_line(line, package)?);
    }
    Ok(states)
}

fn filtered_compat_dump() -> Result<String, String> {
    // Limit output to the 14 required changes. Full platform_compat dumps can be
    // large on OEM builds and needlessly consume the bounded root-command channel.
    let ids = compat_change_ids()
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join("|");
    run(&format!(
        "dumpsys platform_compat | grep -E 'ChangeId\\(({ids});'"
    ))
}

fn read_compat_snapshot(package: &str) -> Result<Vec<CompatState>, String> {
    read_compat_snapshot_from_dump(&filtered_compat_dump()?, package)
}

fn encode_compat_snapshot(states: &[CompatState]) -> String {
    states.iter().map(|state| state.encode()).collect()
}

fn decode_compat_snapshot(encoded: &str) -> Option<Vec<CompatState>> {
    let value = encoded.strip_prefix("compat:v1:")?;
    if value.chars().count() != 14 { return None; }
    value.chars().map(CompatState::decode).collect()
}

fn compat_original_mode(states: &[CompatState]) -> String {
    format!("compat:v1:{}", encode_compat_snapshot(states))
}

fn compat_backend_available() -> bool {
    let Ok(help) = run("am help") else { return false };
    let help = help.to_ascii_lowercase();
    if !help.contains("compat") || !help.contains("enable") || !help.contains("reset") {
        return false;
    }
    match filtered_compat_dump() {
        Ok(dump) => read_compat_snapshot_from_dump(&dump, "org.qspace.capabilityprobe").is_ok(),
        Err(_) => false,
    }
}

fn detect_backend() -> Result<Backend, String> {
    if game_manager_available() { return Ok(Backend::GameManager); }
    if compat_backend_available() { return Ok(Backend::CompatibilityFramework); }
    Err("ROM không có GameManager downscale hoặc Compatibility Framework có thể kiểm tra/khôi phục an toàn. Q-space không thay đổi độ phân giải toàn hệ thống.".to_owned())
}

pub fn capability_status() -> String {
    if !root_available() { return "UNSUPPORTED: Chưa có quyền root.".to_owned(); }
    match detect_backend() {
        Ok(Backend::GameManager) => "SUPPORTED: Android GameManager custom downscale khả dụng (30–90%, bước 5%).".to_owned(),
        Ok(Backend::CompatibilityFramework) => "SUPPORTED: Android Compatibility Framework per-app downscale khả dụng (30–90%, bước 5%).".to_owned(),
        Err(error) => format!("UNSUPPORTED: {error}"),
    }
}

// GameManager backend for Android builds that expose custom game interventions.

fn game_manager_configs(package: &str) -> Result<String, String> {
    run(&format!("cmd game list-configs '{package}'"))
}

fn game_manager_mode(output: &str) -> Option<String> {
    let marker = "current mode:";
    let lower = output.to_ascii_lowercase();
    let start = lower.find(marker)? + marker.len();
    let mode = output[start..].trim_start().split([',', ' ', '\n', '\r']).next()?.to_ascii_lowercase();
    valid_mode(&mode).then_some(mode)
}

fn fingerprint(value: &str) -> String {
    // FNV-1a is used only to detect external edits; it is not an authentication primitive.
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in value.as_bytes() { hash ^= *byte as u64; hash = hash.wrapping_mul(0x100000001b3); }
    format!("{hash:016x}")
}

fn rollback_game_manager(package: &str, original_mode: &str, previous: Option<&SavedResolution>) {
    if let Some(saved) = previous {
        if let Some(ratio) = scale_ratio(saved.scale_percent) {
            let _ = run(&format!("cmd game set --downscale {ratio} '{package}'"));
            let _ = run(&format!("cmd game mode custom '{package}'"));
            return;
        }
    }
    let _ = run(&format!("cmd game reset '{package}'"));
    let _ = run(&format!("cmd game mode '{original_mode}' '{package}'"));
}

fn apply_game_manager(
    package: &str,
    percent: u8,
    previous: Option<&SavedResolution>,
) -> Result<SavedResolution, String> {
    if !game_manager_available() { return Err("GameManager custom downscale không khả dụng trên ROM này.".to_owned()); }
    let ratio = scale_ratio(percent).ok_or("Chọn tỷ lệ 30–90%, bước 5%.")?;
    let before = game_manager_configs(package)?;
    let original_mode = if let Some(saved) = previous {
        if !valid_mode(&saved.original_mode) || saved.package != package
            || fingerprint(&before) != saved.applied_fingerprint {
            return Err("Cấu hình GameManager đã thay đổi bên ngoài Q-space; từ chối ghi đè.".to_owned());
        }
        saved.original_mode.clone()
    } else {
        if !before.to_ascii_lowercase().contains("no interventions found") {
            return Err("Game đã có intervention từ ROM/người dùng; Q-space không ghi đè.".to_owned());
        }
        let modes = run(&format!("cmd game list-modes '{package}'"))?;
        game_manager_mode(&modes).ok_or("GameManager không nhận diện package này là game.")?
    };

    if let Err(error) = run(&format!("cmd game set --downscale {ratio} '{package}'"))
        .and_then(|_| run(&format!("cmd game mode custom '{package}'")).map(|_| ())) {
        rollback_game_manager(package, &original_mode, previous);
        return Err(error);
    }

    let after = match game_manager_configs(package) {
        Ok(config) if config.contains(ratio) => config,
        Ok(_) => {
            rollback_game_manager(package, &original_mode, previous);
            return Err("GameManager không xác nhận tỷ lệ downscale vừa đặt.".to_owned());
        }
        Err(error) => {
            rollback_game_manager(package, &original_mode, previous);
            return Err(format!("Không xác minh được cấu hình GameManager: {error}"));
        }
    };

    Ok(SavedResolution {
        package: package.to_owned(),
        scale_percent: percent,
        original_mode,
        applied_fingerprint: fingerprint(&after),
    })
}

fn restore_game_manager(saved: &SavedResolution) -> Result<(), String> {
    if !valid_mode(&saved.original_mode) || !game_manager_available() {
        return Err("Snapshot GameManager không hợp lệ hoặc backend không còn khả dụng.".to_owned());
    }
    let current = game_manager_configs(&saved.package)?;
    if fingerprint(&current) != saved.applied_fingerprint {
        return Err("GameManager đã bị thay đổi bên ngoài Q-space; từ chối khôi phục để tránh ghi đè.".to_owned());
    }
    run(&format!("cmd game reset '{}'", saved.package))?;
    run(&format!("cmd game mode '{}' '{}'", saved.original_mode, saved.package))?;
    let after = game_manager_configs(&saved.package)?;
    if !after.to_ascii_lowercase().contains("no interventions found") {
        return Err("GameManager chưa khôi phục về trạng thái ban đầu.".to_owned());
    }
    Ok(())
}

// Compatibility Framework backend for Android 12 and compatible vendor builds.

fn compat_help_supports_no_kill() -> bool {
    run("am help").map(|help| help.contains("--no-kill")).unwrap_or(false)
}

fn set_compat_state(package: &str, change_id: u64, state: CompatState, allow_no_kill: bool) -> Result<(), String> {
    let verb = match state {
        CompatState::Unset => "reset",
        CompatState::Enabled => "enable",
        CompatState::Disabled => "disable",
    };
    let no_kill = if allow_no_kill && state != CompatState::Unset { "--no-kill " } else { "" };
    run(&format!("am compat {verb} {no_kill}{change_id} '{package}'")).map(|_| ())
}

fn rollback_compat_changes(
    package: &str, before: &[CompatState], changed: &[usize], allow_no_kill: bool,
) -> Vec<String> {
    let ids = compat_change_ids();
    let mut failures = Vec::new();
    for index in changed.iter().rev() {
        if set_compat_state(package, ids[*index], before[*index], allow_no_kill).is_err() {
            failures.push(ids[*index]);
        }
    }
    if failures.is_empty() { Vec::new() } else { vec![format!("Rollback lỗi ở Compat Change ID: {failures:?}")] }
}

fn apply_compat_snapshot(package: &str, before: &[CompatState], target: &[CompatState]) -> Result<(), String> {
    if before.len() != 14 || target.len() != 14 {
        return Err("Compat snapshot có kích thước không hợp lệ.".to_owned());
    }
    let ids = compat_change_ids();
    let allow_no_kill = compat_help_supports_no_kill();
    let mut changed = Vec::new();

    for index in 0..14 {
        if before[index] == target[index] { continue; }
        if let Err(error) = set_compat_state(package, ids[index], target[index], allow_no_kill) {
            // A command can modify CompatConfig before returning a non-zero status.
            // Include the failing change ID in rollback as well as earlier changes.
            changed.push(index);
            let rollback = rollback_compat_changes(package, before, &changed, allow_no_kill);
            return Err(format!("{error} {}", rollback.join(" ")));
        }
        changed.push(index);
    }

    let observed = match read_compat_snapshot(package) {
        Ok(state) => state,
        Err(error) => {
            let rollback = rollback_compat_changes(package, before, &changed, allow_no_kill);
            return Err(format!("Không đọc lại được Compat state: {error}. {}", rollback.join(" ")));
        }
    };
    if observed != target {
        let rollback = rollback_compat_changes(package, before, &changed, allow_no_kill);
        return Err(format!("Compatibility Framework không áp dụng đúng snapshot. {}", rollback.join(" ")));
    }
    Ok(())
}

fn apply_compatibility_framework(
    package: &str,
    percent: u8,
    previous: Option<&SavedResolution>,
) -> Result<SavedResolution, String> {
    let target_index = COMPAT_DOWNSCALE_IDS.iter()
        .position(|(scale, _)| *scale == percent)
        .ok_or("Tỷ lệ downscale không hợp lệ.")? + 1;
    let before = read_compat_snapshot(package)?;

    let original = if let Some(saved) = previous {
        let Some(original) = decode_compat_snapshot(&saved.original_mode) else {
            return Err("Snapshot Compatibility Framework không hợp lệ.".to_owned());
        };
        if saved.package != package
            || fingerprint(&encode_compat_snapshot(&before)) != saved.applied_fingerprint {
            return Err("Compat state đã bị thay đổi bên ngoài Q-space; từ chối ghi đè.".to_owned());
        }
        original
    } else {
        before.clone()
    };

    let mut target = before.clone();
    target[0] = CompatState::Enabled;
    for index in 1..14 {
        if index == target_index {
            target[index] = CompatState::Enabled;
        } else if target[index] == CompatState::Enabled {
            target[index] = CompatState::Disabled;
        }
    }

    apply_compat_snapshot(package, &before, &target)?;
    Ok(SavedResolution {
        package: package.to_owned(),
        scale_percent: percent,
        original_mode: compat_original_mode(&original),
        applied_fingerprint: fingerprint(&encode_compat_snapshot(&target)),
    })
}

fn restore_compatibility_framework(saved: &SavedResolution) -> Result<(), String> {
    let original = decode_compat_snapshot(&saved.original_mode)
        .ok_or("Snapshot Compatibility Framework không hợp lệ.")?;
    let current = read_compat_snapshot(&saved.package)?;
    if fingerprint(&encode_compat_snapshot(&current)) != saved.applied_fingerprint {
        return Err("Compat state đã bị thay đổi bên ngoài Q-space; từ chối khôi phục để tránh ghi đè.".to_owned());
    }
    apply_compat_snapshot(&saved.package, &current, &original)
}

pub fn apply_game_resolution(package: &str, percent: u8, previous: Option<&SavedResolution>) -> Result<SavedResolution, String> {
    if !is_valid_package_name(package) { return Err("Package không hợp lệ.".to_owned()); }
    if scale_ratio(percent).is_none() { return Err("Chọn tỷ lệ 30–90%, bước 5%.".to_owned()); }
    if !root_available() { return Err("Không có quyền root.".to_owned()); }

    if let Some(saved) = previous {
        if saved.package != package { return Err("Snapshot Resolution không khớp package.".to_owned()); }
        if decode_compat_snapshot(&saved.original_mode).is_some() {
            return apply_compatibility_framework(package, percent, Some(saved));
        }
        return apply_game_manager(package, percent, Some(saved));
    }

    match detect_backend()? {
        Backend::GameManager => apply_game_manager(package, percent, None),
        Backend::CompatibilityFramework => apply_compatibility_framework(package, percent, None),
    }
}

pub fn restore_game_resolution(saved: &SavedResolution) -> Result<(), String> {
    if !is_valid_package_name(&saved.package) { return Err("Package không hợp lệ.".to_owned()); }
    if !root_available() { return Err("Không có quyền root.".to_owned()); }
    if decode_compat_snapshot(&saved.original_mode).is_some() {
        restore_compatibility_framework(saved)
    } else {
        restore_game_manager(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_scale_steps_are_whitelisted() {
        for scale in SCALES { assert!(scale_ratio(*scale).is_some()); }
        for scale in [0, 25, 31, 72, 95, 100] { assert!(scale_ratio(scale).is_none()); }
    }

    #[test]
    fn saved_game_manager_state_round_trips() {
        let saved = SavedResolution {
            package: "com.example.game".into(), scale_percent: 80,
            original_mode: "standard".into(), applied_fingerprint: "0123456789abcdef".into(),
        };
        assert_eq!(SavedResolution::decode(&saved.encode()), Some(saved));
    }

    #[test]
    fn compat_snapshot_round_trips_all_states() {
        let states = vec![
            CompatState::Unset, CompatState::Enabled, CompatState::Disabled, CompatState::Unset,
            CompatState::Disabled, CompatState::Enabled, CompatState::Unset, CompatState::Disabled,
            CompatState::Unset, CompatState::Enabled, CompatState::Disabled, CompatState::Unset,
            CompatState::Disabled, CompatState::Unset,
        ];
        let encoded = compat_original_mode(&states);
        assert_eq!(decode_compat_snapshot(&encoded), Some(states));
    }

    #[test]
    fn malformed_compat_snapshot_is_rejected() {
        assert!(decode_compat_snapshot("compat:v1:UED").is_none());
        assert!(decode_compat_snapshot("compat:v1:UUUUUUUUUUUUUX").is_none());
        assert!(SavedResolution::decode("com.example.game|80|compat:v1:UU|fingerprint").is_none());
    }

    #[test]
    fn compat_parser_reads_explicit_package_overrides() {
        let line = "ChangeId(168419799; name=DOWNSCALED; packageOverrides={com.example.game=true}; rawOverrides={com.example.game=true})";
        assert_eq!(parse_compat_line(line, "com.example.game"), Ok(CompatState::Enabled));
        let disabled = "ChangeId(168419799; name=DOWNSCALED; packageOverrides={com.example.game=false})";
        assert_eq!(parse_compat_line(disabled, "com.example.game"), Ok(CompatState::Disabled));
        assert_eq!(parse_compat_line("ChangeId(168419799; name=DOWNSCALED)", "com.example.game"), Ok(CompatState::Unset));
    }

    #[test]
    fn compat_parser_refuses_version_scoped_overrides() {
        let line = "ChangeId(168419799; name=DOWNSCALED; packageOverrides={com.example.game=true}; rawOverrides={com.example.game=[100,200,true]})";
        assert!(parse_compat_line(line, "com.example.game").is_err());
    }

    #[test]
    fn compat_parser_refuses_inconsistent_raw_and_evaluated_state() {
        let line = "ChangeId(168419799; name=DOWNSCALED; packageOverrides={com.example.game=true}; rawOverrides={com.example.game=false})";
        assert!(parse_compat_line(line, "com.example.game").is_err());
    }

    #[test]
    fn compat_dump_requires_all_android_12_changes() {
        let dump = format!(
            "ChangeId({COMPAT_DOWNSCALED}; name=DOWNSCALED)\n{}",
            COMPAT_DOWNSCALE_IDS.iter()
                .map(|(_, id)| format!("ChangeId({id}; name=DOWNSCALE)"))
                .collect::<Vec<_>>().join("\n")
        );
        assert_eq!(read_compat_snapshot_from_dump(&dump, "com.example.game").unwrap().len(), 14);
        assert!(read_compat_snapshot_from_dump("No compat overrides.", "com.example.game").is_err());
    }

    #[test]
    fn game_manager_mode_parser_accepts_only_supported_modes() {
        assert_eq!(
            game_manager_mode("com.example.game current mode: performance, available game modes: [standard, performance]"),
            Some("performance".into())
        );
        assert_eq!(game_manager_mode("com.example.game current mode: unsupported, available game modes: []"), None);
    }

    #[test]
    fn fingerprint_detects_external_state_changes() {
        assert_eq!(fingerprint("abc"), fingerprint("abc"));
        assert_ne!(fingerprint("scale=0.8"), fingerprint("scale=0.7"));
    }
}
