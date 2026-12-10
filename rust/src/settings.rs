//! Rust-owned preference schema and serialized video history.

use std::sync::{Mutex, MutexGuard, OnceLock};
pub fn preference_file(store: i32) -> Option<&'static str> {
    match store {
        0 => Some("qspace_settings"),
        1 => Some("gamespace_prefs"),
        2 => Some("qspace_kernel_defaults"),
        3 => Some("qspace_resolution_profiles"),
        _ => None,
    }
}
pub fn preference_key(store: i32, key: i32, kind: i32) -> Option<&'static str> {
    match (store, key, kind) {
        (0,0,0)=>Some("touch_lock_enabled"), (0,1,0)=>Some("call_block_enabled"),
        (0,2,0)=>Some("wifi_optimize_enabled"), (0,3,0)=>Some("intro_played"),
        (0,4,0)=>Some("intro_video_enabled"), (0,5,0)=>Some("service_enabled"),
        (0,0,1)=>Some("edge_tab_y_position"), (0,1,1)=>Some("intro_video_rotation"),
        (0,2,1)=>Some("edge_tab_position_percent"),
        (0,0,2)=>Some("intro_video_uri"), (0,1,2)=>Some("intro_video_history"),
        (0,0,3)=>Some("quick_apps"), (1,0,3)=>Some("game_packages"),
        (2,0,2)=>Some("profile_defaults_snapshot"),
        (3,0,3)=>Some("game_resolution_profiles"),
        _=>None,
    }
}
pub fn parse_video_history(raw: &str) -> Vec<(String,i32)> {
    const SEP:&str="::ROT::";
    raw.lines().filter_map(|line| {
        let i=line.rfind(SEP)?;
        if i==0 { return None; }
        Some((line[..i].to_owned(),line[i+SEP.len()..].parse().unwrap_or(0)))
    }).collect()
}
pub fn encode_video_history(rows:&[(String,i32)]) -> String {
    rows.iter().map(|(u,r)|format!("{u}::ROT::{r}")).collect::<Vec<_>>().join("\n")
}
pub fn add_video_history(rows:&mut Vec<(String,i32)>, uri:String, rotation:i32) {
    rows.retain(|(u,_)|u!=&uri); rows.insert(0,(uri,rotation)); rows.truncate(6);
}
pub fn update_video_rotation(rows:&mut Vec<(String,i32)>, uri:String, rotation:i32) {
    if let Some(i)=rows.iter().position(|(u,_)|u==&uri) { rows[i].1=rotation; }
    else { rows.insert(0,(uri,rotation)); }
    rows.truncate(6);
}
/// Advance the manual rotation control through 0, 90, 180 and 270 degrees.
pub fn next_video_rotation(current: i32) -> i32 {
    (current + 90).rem_euclid(360)
}

static INTRO_PLAYBACK_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// Serialize the one-shot intro decision with resets from Activity/Service/Boot lifecycle callbacks.
pub fn lock_intro_playback() -> MutexGuard<'static, ()> {
    INTRO_PLAYBACK_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Return true only when the intro has not already been consumed for this session.
pub fn intro_playback_should_start(already_played: bool) -> bool {
    !already_played
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn legacy_schema_is_preserved() {
        assert_eq!(preference_file(0),Some("qspace_settings"));
        assert_eq!(preference_file(1),Some("gamespace_prefs"));
        assert_eq!(preference_file(2),Some("qspace_kernel_defaults"));
        assert_eq!(preference_file(3),Some("qspace_resolution_profiles"));
        assert_eq!(preference_key(3,0,3),Some("game_resolution_profiles"));
        assert_eq!(preference_key(2,0,2),Some("profile_defaults_snapshot"));
        assert_eq!(preference_key(0,0,0),Some("touch_lock_enabled"));
        assert_eq!(preference_key(0,2,1),Some("edge_tab_position_percent"));
        assert_eq!(preference_key(0,0,3),Some("quick_apps"));
        assert_eq!(preference_key(1,0,3),Some("game_packages"));
    }
    #[test] fn legacy_history_round_trips() {
        let raw="content://first::ROT::90\ncontent://second::ROT::270";
        let rows=parse_video_history(raw);
        assert_eq!(rows.len(),2); assert_eq!(rows[0].1,90);
        assert_eq!(encode_video_history(&rows),raw);
    }
    #[test] fn history_add_moves_to_front_and_caps_six() {
        let mut rows=(0..6).map(|i|(format!("uri-{i}"),i*90)).collect::<Vec<_>>();
        add_video_history(&mut rows,"uri-new".into(),180);
        assert_eq!(rows.len(),6); assert_eq!(rows[0],("uri-new".into(),180));
        assert!(!rows.iter().any(|(u,_)|u=="uri-5"));
    }
    #[test] fn rotation_update_preserves_existing_order() {
        let mut rows=vec![("a".into(),0),("b".into(),90)];
        update_video_rotation(&mut rows,"b".into(),270);
        assert_eq!(rows[1],("b".into(),270));
        update_video_rotation(&mut rows,"c".into(),180);
        assert_eq!(rows[0],("c".into(),180));
    }
    #[test] fn rotation_cycles_through_quarter_turns() {
        assert_eq!(next_video_rotation(0), 90);
        assert_eq!(next_video_rotation(90), 180);
        assert_eq!(next_video_rotation(180), 270);
        assert_eq!(next_video_rotation(270), 0);
    }
    #[test] fn intro_playback_is_consumed_once_per_session() {
        assert!(intro_playback_should_start(false));
        assert!(!intro_playback_should_start(true));
    }
}
