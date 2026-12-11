use jni::{
    objects::{JLongArray, JObject, JObjectArray, JString, JValue},
    sys::{jboolean, jbooleanArray, jfloat, jint, jintArray, jlong, jobjectArray, jstring, JNI_FALSE, JNI_TRUE},
    JNIEnv,
};

use crate::{app_picker, game_state, gesture, layout, process, profiles, resolution, sysfs, ui};

fn java_string(env: &mut JNIEnv<'_>, value: String) -> jstring {
    env.new_string(value)
        .map(|string| string.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read_java_string(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Option<String> {
    env.get_string(value).ok().map(|value| value.into())
}

fn read_java_long_array<'local>(
    env: &mut JNIEnv<'local>,
    values: &JLongArray<'local>,
) -> Option<Vec<i64>> {
    let length = env.get_array_length(values).ok()?;
    let mut result = vec![0 as jlong; length as usize];
    env.get_long_array_region(values, 0, &mut result).ok()?;
    Some(result.into_iter().map(|value| value as i64).collect())
}

fn read_java_string_array<'local>(
    env: &mut JNIEnv<'local>,
    values: &JObjectArray<'local>,
) -> Option<Vec<String>> {
    let length = env.get_array_length(values).ok()?;
    let mut result = Vec::with_capacity(length as usize);
    for index in 0..length {
        let item = env.get_object_array_element(values, index).ok()?;
        if item.is_null() {
            return None;
        }
        let item = JString::from(item);
        result.push(read_java_string(env, &item)?);
    }
    Some(result)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeHasRoot(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jboolean {
    if sysfs::root_available() { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeCaptureCurrentAsDefault<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
) -> jboolean {
    let saved = read_pref_string(&mut env, &context, 2, 0)
        .and_then(|raw| profiles::DefaultsSnapshot::decode(&raw));

    if let Some(snapshot) = saved {
        profiles::load_default_snapshot(snapshot);
        return JNI_TRUE;
    }

    let Some(snapshot) = profiles::capture_current_as_default() else {
        return JNI_FALSE;
    };
    if write_pref_string_sync(&mut env, &context, 2, 0, &snapshot.encode()) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeClearDefaultSnapshot<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
) -> jboolean {
    if write_pref_string_sync(&mut env, &context, 2, 0, "") {
        profiles::clear_default_snapshot();
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeApplyGameProfile(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
    profile: jint,
) -> jstring {
    let result = match profiles::Profile::from_jint(profile) {
        Some(profile) => profiles::apply_profile(profile).join("\n"),
        None => "Profile không hợp lệ".to_owned(),
    };
    java_string(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeRestoreDefault(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jboolean {
    if profiles::restore_defaults() { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeReadCpuUsagePercent(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jint {
    sysfs::read_cpu_usage_percent()
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeReadGpuUsagePercent(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jint {
    sysfs::read_gpu_usage_percent()
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeTurnScreenOff(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jboolean {
    if sysfs::turn_screen_off() { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeIsProcessAlive(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
    package: JString<'_>,
) -> jboolean {
    let alive = read_java_string(&mut env, &package)
        .map(|package| process::is_process_alive(&package))
        .unwrap_or(false);
    if alive { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeClearBackgroundApps<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    own_package: JString<'local>,
    current_game_package: JString<'local>,
) -> jint {
    let own_package = match read_java_string(&mut env, &own_package) {
        Some(value) => value,
        None => return -1,
    };
    let current_game_package = if current_game_package.is_null() {
        None
    } else {
        read_java_string(&mut env, &current_game_package)
    };
    let quick_apps = read_pref_set(&mut env, &context, 0, 0).unwrap_or_default();
    process::clear_background_apps(&own_package, current_game_package.as_deref(), &quick_apps)
}


fn get_preferences<'local>(env: &mut JNIEnv<'local>, context: &JObject<'local>, store_id: jint) -> Option<JObject<'local>> {
    let name = env.new_string(crate::settings::preference_file(store_id)?).ok()?;
    env.call_method(context, "getSharedPreferences", "(Ljava/lang/String;I)Landroid/content/SharedPreferences;",
        &[JValue::Object(name.as_ref()), JValue::Int(0)]).ok()?.l().ok()
}
fn get_pref_key<'local>(env: &mut JNIEnv<'local>, store_id: jint, key_id: jint, kind: i32) -> Option<JString<'local>> {
    env.new_string(crate::settings::preference_key(store_id,key_id,kind)?).ok()
}
fn get_editor<'local>(env: &mut JNIEnv<'local>, prefs: &JObject<'local>) -> Option<JObject<'local>> {
    env.call_method(prefs,"edit","()Landroid/content/SharedPreferences$Editor;",&[]).ok()?.l().ok()
}
fn read_pref_string<'local>(env:&mut JNIEnv<'local>, context:&JObject<'local>, store:jint, key_id:jint) -> Option<String> {
    let prefs=get_preferences(env,context,store)?;
    let key=get_pref_key(env,store,key_id,2)?;
    let null=JObject::null();
    let value=env.call_method(&prefs,"getString","(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(key.as_ref()),JValue::Object(&null)]).ok()?.l().ok()?;
    if value.is_null() { return None; }
    read_java_string(env,&JString::from(value))
}
fn write_pref_string<'local>(env:&mut JNIEnv<'local>, context:&JObject<'local>, store:jint, key_id:jint, text:&str) -> bool {
    let Some(prefs)=get_preferences(env,context,store) else{return false};
    let Some(key)=get_pref_key(env,store,key_id,2) else{return false};
    let Ok(value)=env.new_string(text) else{return false};
    let Some(editor)=get_editor(env,&prefs) else{return false};
    if env.call_method(&editor,"putString","(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(key.as_ref()),JValue::Object(value.as_ref())]).is_err(){return false}
    env.call_method(&editor,"commit","()Z",&[])
        .ok()
        .and_then(|result| result.z().ok())
        .unwrap_or(false)
}

/// Persist the kernel baseline synchronously. Unlike UI preferences, this value
/// must reach disk before profile changes can be applied and survive process death.
fn write_pref_string_sync<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject<'local>,
    store: jint,
    key_id: jint,
    text: &str,
) -> bool {
    let Some(prefs) = get_preferences(env, context, store) else { return false };
    let Some(key) = get_pref_key(env, store, key_id, 2) else { return false };
    let Ok(value) = env.new_string(text) else { return false };
    let Some(editor) = get_editor(env, &prefs) else { return false };

    if env.call_method(
        &editor,
        "putString",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(key.as_ref()), JValue::Object(value.as_ref())],
    ).is_err() {
        return false;
    }

    env.call_method(&editor, "commit", "()Z", &[])
        .ok()
        .and_then(|value| value.z().ok())
        .unwrap_or(false)
}

fn read_pref_int<'local>(
    env: &mut JNIEnv<'local>,
    context: &JObject<'local>,
    store: jint,
    key_id: jint,
    default: jint,
) -> Option<jint> {
    let prefs = get_preferences(env, context, store)?;
    let key = get_pref_key(env, store, key_id, 1)?;
    env.call_method(
        &prefs,
        "getInt",
        "(Ljava/lang/String;I)I",
        &[JValue::Object(key.as_ref()), JValue::Int(default)],
    )
    .ok()?
    .i()
    .ok()
}

fn read_pref_set<'local>(env:&mut JNIEnv<'local>, context:&JObject<'local>, store:jint, key_id:jint) -> Option<Vec<String>> {
    let prefs=get_preferences(env,context,store)?;
    let key=get_pref_key(env,store,key_id,3)?;
    let null=JObject::null();
    let set=env.call_method(&prefs,"getStringSet","(Ljava/lang/String;Ljava/util/Set;)Ljava/util/Set;",
        &[JValue::Object(key.as_ref()),JValue::Object(&null)]).ok()?.l().ok()?;
    if set.is_null(){return Some(Vec::new())}
    let iter=env.call_method(&set,"iterator","()Ljava/util/Iterator;",&[]).ok()?.l().ok()?;
    let mut values=Vec::new();
    loop {
        if !env.call_method(&iter,"hasNext","()Z",&[]).ok()?.z().ok()? {break}
        let item=env.call_method(&iter,"next","()Ljava/lang/Object;",&[]).ok()?.l().ok()?;
        if item.is_null(){continue}
        if let Some(value)=read_java_string(env,&JString::from(item)){values.push(value)}
    }
    values.sort(); values.dedup(); Some(values)
}
fn write_pref_set<'local>(env:&mut JNIEnv<'local>, context:&JObject<'local>, store:jint, key_id:jint, values:&[String]) -> bool {
    let Some(prefs)=get_preferences(env,context,store) else{return false};
    let Some(key)=get_pref_key(env,store,key_id,3) else{return false};
    let Ok(set)=env.new_object("java/util/HashSet","()V",&[]) else{return false};
    for text in values {
        let Ok(item)=env.new_string(text) else{return false};
        if env.call_method(&set,"add","(Ljava/lang/Object;)Z",&[JValue::Object(item.as_ref())]).is_err(){return false}
    }
    let Some(editor)=get_editor(env,&prefs) else{return false};
    if env.call_method(&editor,"putStringSet","(Ljava/lang/String;Ljava/util/Set;)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(key.as_ref()),JValue::Object(&set)]).is_err(){return false}
    env.call_method(&editor,"apply","()V",&[]).is_ok()
}
fn make_string_array<'local>(env:&mut JNIEnv<'local>, values:&[String]) -> Option<JObjectArray<'local>> {
    let array=env.new_object_array(values.len() as jint,"java/lang/String",JObject::null()).ok()?;
    for (i,text) in values.iter().enumerate() {
        let item=env.new_string(text).ok()?;
        env.set_object_array_element(&array,i as jint,item).ok()?;
    }
    Some(array)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeConsumeIntroPlayback<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
) -> jboolean {
    // Hold the same lock used by nativePutBoolean for intro_played resets so two
    // Activity instances cannot both consume the one-shot intro concurrently.
    let _intro_guard = crate::settings::lock_intro_playback();
    let Some(prefs) = get_preferences(&mut env, &context, 0) else { return JNI_TRUE };
    let Some(key) = get_pref_key(&mut env, 0, 3, 0) else { return JNI_TRUE };
    let already_played = env.call_method(
        &prefs,
        "getBoolean",
        "(Ljava/lang/String;Z)Z",
        &[JValue::Object(key.as_ref()), JValue::Bool(JNI_FALSE)],
    ).ok().and_then(|value| value.z().ok()).unwrap_or(false);

    if !crate::settings::intro_playback_should_start(already_played) {
        return JNI_FALSE;
    }

    if let Some(editor) = get_editor(&mut env, &prefs) {
        let write_ok = env.call_method(
            &editor,
            "putBoolean",
            "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
            &[JValue::Object(key.as_ref()), JValue::Bool(JNI_TRUE)],
        ).is_ok();
        if write_ok {
            let _ = env.call_method(&editor, "apply", "()V", &[]);
        }
    }
    JNI_TRUE
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetBoolean<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint, default:jboolean)->jboolean {
    let Some(prefs)=get_preferences(&mut env,&context,store) else{return default};
    let Some(key)=get_pref_key(&mut env,store,key_id,0) else{return default};
    env.call_method(&prefs,"getBoolean","(Ljava/lang/String;Z)Z",&[JValue::Object(key.as_ref()),JValue::Bool(default)])
        .ok().and_then(|v|v.z().ok()).map(|v|if v{JNI_TRUE}else{JNI_FALSE}).unwrap_or(default)
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativePutBoolean<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint, value:jboolean)->jboolean {
    let _intro_guard = if store == 0 && key_id == 3 {
        Some(crate::settings::lock_intro_playback())
    } else {
        None
    };
    let Some(prefs)=get_preferences(&mut env,&context,store) else{return JNI_FALSE};
    let Some(key)=get_pref_key(&mut env,store,key_id,0) else{return JNI_FALSE};
    let Some(editor)=get_editor(&mut env,&prefs) else{return JNI_FALSE};
    if env.call_method(&editor,"putBoolean","(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(key.as_ref()),JValue::Bool(value)]).is_err(){return JNI_FALSE}
    if env.call_method(&editor,"apply","()V",&[]).is_ok(){JNI_TRUE}else{JNI_FALSE}
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetInt<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint, default:jint)->jint {
    let Some(prefs)=get_preferences(&mut env,&context,store) else{return default};
    let Some(key)=get_pref_key(&mut env,store,key_id,1) else{return default};
    env.call_method(&prefs,"getInt","(Ljava/lang/String;I)I",&[JValue::Object(key.as_ref()),JValue::Int(default)])
        .ok().and_then(|v|v.i().ok()).unwrap_or(default)
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativePutInt<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint, value:jint)->jboolean {
    let Some(prefs)=get_preferences(&mut env,&context,store) else{return JNI_FALSE};
    let Some(key)=get_pref_key(&mut env,store,key_id,1) else{return JNI_FALSE};
    let Some(editor)=get_editor(&mut env,&prefs) else{return JNI_FALSE};
    if env.call_method(&editor,"putInt","(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(key.as_ref()),JValue::Int(value)]).is_err(){return JNI_FALSE}
    if env.call_method(&editor,"apply","()V",&[]).is_ok(){JNI_TRUE}else{JNI_FALSE}
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetString<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint)->jstring {
    let Some(prefs)=get_preferences(&mut env,&context,store) else{return std::ptr::null_mut()};
    let Some(key)=get_pref_key(&mut env,store,key_id,2) else{return std::ptr::null_mut()};
    let null=JObject::null();
    env.call_method(&prefs,"getString","(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
        &[JValue::Object(key.as_ref()),JValue::Object(&null)]).ok().and_then(|v|v.l().ok())
        .map(|v|v.into_raw() as jstring).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativePutString<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint, value:JString<'_>)->jboolean {
    let Some(prefs)=get_preferences(&mut env,&context,store) else{return JNI_FALSE};
    let Some(key)=get_pref_key(&mut env,store,key_id,2) else{return JNI_FALSE};
    let Some(editor)=get_editor(&mut env,&prefs) else{return JNI_FALSE};
    if env.call_method(&editor,"putString","(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(key.as_ref()),JValue::Object(value.as_ref())]).is_err(){return JNI_FALSE}
    if env.call_method(&editor,"apply","()V",&[]).is_ok(){JNI_TRUE}else{JNI_FALSE}
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetStringSet<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint)->jobjectArray {
    let values=read_pref_set(&mut env,&context,store,key_id).unwrap_or_default();
    make_string_array(&mut env,&values).map(|v|v.into_raw()).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeModifyStringSet<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>, store:jint, key_id:jint, value:JString<'_>, add:jboolean)->jboolean {
    let Some(value)=read_java_string(&mut env,&value) else{return JNI_FALSE};
    let Some(mut values)=read_pref_set(&mut env,&context,store,key_id) else{return JNI_FALSE};
    if add==JNI_TRUE {if !values.iter().any(|v|v==&value){values.push(value)}} else {values.retain(|v|v!=&value)}
    if write_pref_set(&mut env,&context,store,key_id,&values){JNI_TRUE}else{JNI_FALSE}
}
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetVideoHistory<'local>(mut env:JNIEnv<'local>, _this:JObject<'local>, context:JObject<'local>)->jobjectArray {
    let raw=read_pref_string(&mut env,&context,0,1).unwrap_or_default();
    let mut values=Vec::new();
    for (uri,rotation) in crate::settings::parse_video_history(&raw){values.push(uri);values.push(rotation.to_string())}
    make_string_array(&mut env,&values).map(|v|v.into_raw()).unwrap_or(std::ptr::null_mut())
}


#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeLatestForegroundPackage<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    packages: JObjectArray<'local>,
    timestamps_ms: JLongArray<'local>,
) -> jstring {
    let packages = match read_java_string_array(&mut env, &packages) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };
    let timestamps = match read_java_long_array(&mut env, &timestamps_ms) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };
    match crate::watcher::latest_foreground_package(&packages, &timestamps) {
        Some(package) => java_string(&mut env, package),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeEvaluateForegroundApp<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    active_package: JString<'local>,
    own_package: JString<'local>,
) -> jint {
    let Some(active_package) = read_java_string(&mut env, &active_package) else { return 0 };
    let Some(own_package) = read_java_string(&mut env, &own_package) else { return 0 };
    let games = read_pref_set(&mut env, &context, 1, 0).unwrap_or_default();
    let quick_apps = read_pref_set(&mut env, &context, 0, 0).unwrap_or_default();
    crate::watcher::evaluate_and_update(
        &active_package,
        &own_package,
        &games,
        &quick_apps,
    ) as jint
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeCurrentGamePackage(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jstring {
    match crate::watcher::current_game_package() {
        Some(package) => java_string(&mut env, package),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeResetForegroundState(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) {
    crate::watcher::reset_current_game();
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeDecideOverlayServiceAction(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    foreground_decision: jint,
    has_active_game: jboolean,
    bubble_started: jboolean,
    has_overlay_permission: jboolean,
) -> jint {
    crate::watcher::overlay_service_action(
        foreground_decision,
        has_active_game == JNI_TRUE,
        bubble_started == JNI_TRUE,
        has_overlay_permission == JNI_TRUE,
    )
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeShouldApplyGameProfile(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    stopping: jboolean,
    profile_snapshot_ready: jboolean,
    has_active_game: jboolean,
) -> jboolean {
    if crate::watcher::should_apply_game_profile(
        stopping == JNI_TRUE,
        profile_snapshot_ready == JNI_TRUE,
        has_active_game == JNI_TRUE,
    ) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeShouldRestoreDefault(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    stopping: jboolean,
    profile_snapshot_ready: jboolean,
    has_active_game: jboolean,
) -> jboolean {
    if crate::watcher::should_restore_default(
        stopping == JNI_TRUE,
        profile_snapshot_ready == JNI_TRUE,
        has_active_game == JNI_TRUE,
    ) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeShouldRejectCall(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    call_state: jint,
    has_active_game: jboolean,
    blocking_enabled: jboolean,
) -> jboolean {
    if crate::watcher::should_reject_call(
        call_state,
        has_active_game == JNI_TRUE,
        blocking_enabled == JNI_TRUE,
    ) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}


#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeReduceOverlayState(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    state: jint,
    action: jint,
    value: jint,
) -> jint {
    ui::reduce_overlay_state(state, action, value)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeToggleOverlayState(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    state: jint,
    action: jint,
) -> jint {
    ui::toggle_overlay_feature(state, action)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeOverlayFlag(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    state: jint,
    flag: jint,
) -> jboolean {
    if ui::overlay_flag_enabled(state, flag) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeCurrentProfile(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jint {
    profiles::current_profile_index()
}


#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeSetSelectedGame(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
    package_name: JString<'_>,
) {
    let package_name = if package_name.is_null() {
        None
    } else {
        read_java_string(&mut env, &package_name)
    };
    game_state::set_selected_game(package_name);
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetSelectedGame(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jstring {
    match game_state::selected_game() {
        Some(package_name) => java_string(&mut env, package_name),
        None => std::ptr::null_mut(),
    }
}


#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeResolveAndSetGameSelection<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    preferred_package: JString<'local>,
    launchable_candidates: JObjectArray<'local>,
) -> jstring {
    let preferred = if preferred_package.is_null() {
        None
    } else {
        read_java_string(&mut env, &preferred_package)
    };
    let candidates = match read_java_string_array(&mut env, &launchable_candidates) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };

    let resolved = game_state::resolve_and_set_game_selection(
        preferred.as_deref(),
        &candidates,
    );

    match resolved {
        Some(package) => java_string(&mut env, package),
        None => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeSortPackageNames<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    packages: JObjectArray<'local>,
) -> jobjectArray {
    let packages = match read_java_string_array(&mut env, &packages) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };
    let sorted = app_picker::sort_package_names(&packages);
    make_string_array(&mut env, &sorted)
        .map(|array| array.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeFilterAppIndexes<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    packages: JObjectArray<'local>,
    labels: JObjectArray<'local>,
    query: JString<'local>,
) -> jintArray {
    let packages = match read_java_string_array(&mut env, &packages) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };
    let labels = match read_java_string_array(&mut env, &labels) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };
    let query = match read_java_string(&mut env, &query) {
        Some(value) => value,
        None => return std::ptr::null_mut(),
    };
    let indexes = app_picker::filter_sorted_indexes(&packages, &labels, &query);
    let array = match env.new_int_array(indexes.len() as jint) {
        Ok(value) => value,
        Err(_) => return std::ptr::null_mut(),
    };
    let values: Vec<jint> = indexes;
    if env.set_int_array_region(&array, 0, &values).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}


#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetGameMembership<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    packages: JObjectArray<'local>,
) -> jbooleanArray {
    let packages = match read_java_string_array(&mut env, &packages) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };
    let games = read_pref_set(&mut env, &context, 1, 0).unwrap_or_default();
    let membership = app_picker::game_membership(&packages, &games);
    let array = match env.new_boolean_array(membership.len() as jint) {
        Ok(value) => value,
        Err(_) => return std::ptr::null_mut(),
    };
    let values: Vec<jboolean> = membership
        .into_iter()
        .map(|included| if included { JNI_TRUE } else { JNI_FALSE })
        .collect();
    if env.set_boolean_array_region(&array, 0, &values).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}


/// Partition the filtered package list into added and available indexes in Rust.
/// The packed result layout is [added_count, added_indexes..., available_indexes...].
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativePartitionGameIndexes<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    packages: JObjectArray<'local>,
) -> jintArray {
    let packages = match read_java_string_array(&mut env, &packages) {
        Some(values) => values,
        None => return std::ptr::null_mut(),
    };
    let games = read_pref_set(&mut env, &context, 1, 0).unwrap_or_default();
    let membership = app_picker::game_membership(&packages, &games);
    let packed = app_picker::partition_game_indexes(&membership);
    let array = match env.new_int_array(packed.len() as jint) {
        Ok(value) => value,
        Err(_) => return std::ptr::null_mut(),
    };
    if env.set_int_array_region(&array, 0, &packed).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}

/// Save a newly selected video and update URI, rotation, enabled state and history
/// through a single SharedPreferences editor.
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeSelectIntroVideo<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    uri: JString<'local>,
) -> jboolean {
    let Some(uri) = read_java_string(&mut env, &uri) else { return JNI_FALSE };
    let mut rows = read_pref_string(&mut env, &context, 0, 1)
        .map(|raw| crate::settings::parse_video_history(&raw))
        .unwrap_or_default();
    crate::settings::add_video_history(&mut rows, uri.clone(), 0);
    let history = crate::settings::encode_video_history(&rows);

    let Some(prefs) = get_preferences(&mut env, &context, 0) else { return JNI_FALSE };
    let Some(editor) = get_editor(&mut env, &prefs) else { return JNI_FALSE };
    let Some(uri_key) = get_pref_key(&mut env, 0, 0, 2) else { return JNI_FALSE };
    let Some(rotation_key) = get_pref_key(&mut env, 0, 1, 1) else { return JNI_FALSE };
    let Some(enabled_key) = get_pref_key(&mut env, 0, 4, 0) else { return JNI_FALSE };
    let Some(history_key) = get_pref_key(&mut env, 0, 1, 2) else { return JNI_FALSE };
    let Ok(uri_value) = env.new_string(&uri) else { return JNI_FALSE };
    let Ok(history_value) = env.new_string(&history) else { return JNI_FALSE };

    if env.call_method(
        &editor,
        "putString",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(uri_key.as_ref()), JValue::Object(uri_value.as_ref())],
    ).is_err() {
        return JNI_FALSE;
    }
    if env.call_method(
        &editor,
        "putInt",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(rotation_key.as_ref()), JValue::Int(0)],
    ).is_err() {
        return JNI_FALSE;
    }
    if env.call_method(
        &editor,
        "putBoolean",
        "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(enabled_key.as_ref()), JValue::Bool(JNI_TRUE)],
    ).is_err() {
        return JNI_FALSE;
    }
    if env.call_method(
        &editor,
        "putString",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(history_key.as_ref()), JValue::Object(history_value.as_ref())],
    ).is_err() {
        return JNI_FALSE;
    }
    if env.call_method(&editor, "apply", "()V", &[]).is_ok() { JNI_TRUE } else { JNI_FALSE }
}

/// Activate an existing video history item without changing history order.
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeUseIntroVideoHistory<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    uri: JString<'local>,
    rotation: jint,
) -> jboolean {
    let Some(uri) = read_java_string(&mut env, &uri) else { return JNI_FALSE };
    let Some(prefs) = get_preferences(&mut env, &context, 0) else { return JNI_FALSE };
    let Some(editor) = get_editor(&mut env, &prefs) else { return JNI_FALSE };
    let Some(uri_key) = get_pref_key(&mut env, 0, 0, 2) else { return JNI_FALSE };
    let Some(rotation_key) = get_pref_key(&mut env, 0, 1, 1) else { return JNI_FALSE };
    let Some(enabled_key) = get_pref_key(&mut env, 0, 4, 0) else { return JNI_FALSE };
    let Ok(uri_value) = env.new_string(&uri) else { return JNI_FALSE };

    if env.call_method(
        &editor,
        "putString",
        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(uri_key.as_ref()), JValue::Object(uri_value.as_ref())],
    ).is_err() {
        return JNI_FALSE;
    }
    if env.call_method(
        &editor,
        "putInt",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(rotation_key.as_ref()), JValue::Int(rotation)],
    ).is_err() {
        return JNI_FALSE;
    }
    if env.call_method(
        &editor,
        "putBoolean",
        "(Ljava/lang/String;Z)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(enabled_key.as_ref()), JValue::Bool(JNI_TRUE)],
    ).is_err() {
        return JNI_FALSE;
    }
    if env.call_method(&editor, "apply", "()V", &[]).is_ok() { JNI_TRUE } else { JNI_FALSE }
}

/// Rotate the current video and update its corresponding history entry in one editor.
#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeRotateIntroVideo<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
) -> jint {
    let current = read_pref_int(&mut env, &context, 0, 1, 0).unwrap_or(0);
    let next = crate::settings::next_video_rotation(current);

    let history_update = if let Some(uri) = read_pref_string(&mut env, &context, 0, 0) {
        let raw = read_pref_string(&mut env, &context, 0, 1).unwrap_or_default();
        let mut rows = crate::settings::parse_video_history(&raw);
        crate::settings::update_video_rotation(&mut rows, uri, next);
        Some(crate::settings::encode_video_history(&rows))
    } else {
        None
    };

    let Some(prefs) = get_preferences(&mut env, &context, 0) else { return -1 };
    let Some(editor) = get_editor(&mut env, &prefs) else { return -1 };
    let Some(rotation_key) = get_pref_key(&mut env, 0, 1, 1) else { return -1 };
    if env.call_method(
        &editor,
        "putInt",
        "(Ljava/lang/String;I)Landroid/content/SharedPreferences$Editor;",
        &[JValue::Object(rotation_key.as_ref()), JValue::Int(next)],
    ).is_err() {
        return -1;
    }

    if let Some(history) = history_update {
        let Some(history_key) = get_pref_key(&mut env, 0, 1, 2) else { return -1 };
        let Ok(history_value) = env.new_string(&history) else { return -1 };
        if env.call_method(
            &editor,
            "putString",
            "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;",
            &[JValue::Object(history_key.as_ref()), JValue::Object(history_value.as_ref())],
        ).is_err() {
            return -1;
        }
    }

    if env.call_method(&editor, "apply", "()V", &[]).is_ok() { next } else { -1 }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeClassifyEdgeGesture(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    dx: jfloat,
    dy: jfloat,
    current_axis: jint,
) -> jint {
    gesture::classify_axis(dx, dy, current_axis)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeClampEdgeTabY(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    start_y: jint,
    delta_y: jfloat,
    screen_height: jint,
    tab_height: jint,
) -> jint {
    gesture::clamp_tab_y(start_y, delta_y, screen_height, tab_height)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeClampTabPositionPercent(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    percent: jint,
) -> jint {
    gesture::clamp_tab_position_percent(percent)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeTabYFromPercent(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    percent: jint,
    screen_height: jint,
    tab_height: jint,
) -> jint {
    gesture::tab_y_from_percent(percent, screen_height, tab_height)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeTabPositionPercentFromY(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    y: jint,
    screen_height: jint,
    tab_height: jint,
) -> jint {
    gesture::tab_position_percent_from_y(y, screen_height, tab_height)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeEdgePanelDragX(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    start_x: jint,
    delta_x: jfloat,
    panel_width: jint,
) -> jint {
    gesture::panel_drag_x(start_x, delta_x, panel_width)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeResolveEdgeGesture(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    axis: jint,
    start_x: jint,
    delta_x: jfloat,
    panel_width: jint,
    panel_was_open: jboolean,
    cancelled: jboolean,
) -> jint {
    gesture::resolve_finish_action(
        axis,
        start_x,
        delta_x,
        panel_width,
        panel_was_open == JNI_TRUE,
        cancelled == JNI_TRUE,
    )
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeNextDndFilter(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    current_filter: jint,
) -> jint {
    ui::next_dnd_filter(current_filter)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeDndFilterEnabled(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
    current_filter: jint,
) -> jboolean {
    if ui::dnd_filter_enabled(current_filter) { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeReducedAspectRatio(
    env: JNIEnv<'_>,
    _this: JObject<'_>,
    screen_width: jint,
    screen_height: jint,
) -> jintArray {
    let ratio = layout::reduced_aspect_ratio(screen_width, screen_height);
    let array = match env.new_int_array(ratio.len() as jint) {
        Ok(value) => value,
        Err(_) => return std::ptr::null_mut(),
    };
    if env.set_int_array_region(&array, 0, &ratio).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeQuickAppLaunchBounds(
    env: JNIEnv<'_>,
    _this: JObject<'_>,
    screen_width: jint,
    screen_height: jint,
) -> jintArray {
    let bounds = layout::quick_app_launch_bounds(screen_width, screen_height);
    let array = match env.new_int_array(bounds.len() as jint) {
        Ok(value) => value,
        Err(_) => return std::ptr::null_mut(),
    };
    if env.set_int_array_region(&array, 0, &bounds).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeComputeOverlayMetrics(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
    screen_width: jint,
    screen_height: jint,
    density: jfloat,
) -> jintArray {
    let metrics = layout::overlay_metrics(screen_width, screen_height, density);
    let array = match env.new_int_array(metrics.len() as jint) {
        Ok(value) => value,
        Err(_) => return std::ptr::null_mut(),
    };
    if env.set_int_array_region(&array, 0, &metrics).is_err() {
        return std::ptr::null_mut();
    }
    array.into_raw()
}


#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeProbeGameResolution(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jstring {
    java_string(&mut env, resolution::capability_status())
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeGetGameResolutionScale<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    package: JString<'local>,
) -> jint {
    let Some(package) = read_java_string(&mut env, &package) else { return 0 };
    read_pref_set(&mut env, &context, 3, 0)
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| resolution::SavedResolution::decode(entry))
        .find(|saved| saved.package == package)
        .map(|saved| saved.scale_percent as jint)
        .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeApplyGameResolution<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    package: JString<'local>,
    scale_percent: jint,
) -> jstring {
    let _operation = resolution::lock_resolution_operation();
    let Some(package) = read_java_string(&mut env, &package) else {
        return java_string(&mut env, "ERROR: Package không hợp lệ.".to_owned());
    };
    if !(0..=255).contains(&scale_percent) {
        return java_string(&mut env, "ERROR: Tỷ lệ không hợp lệ.".to_owned());
    }

    let mut entries = match read_pref_set(&mut env, &context, 3, 0) {
        Some(values) => values,
        None => return java_string(&mut env, "ERROR: Không đọc được cấu hình Resolution.".to_owned()),
    };
    let previous = entries
        .iter()
        .filter_map(|entry| resolution::SavedResolution::decode(entry))
        .find(|saved| saved.package == package);

    let saved = match resolution::apply_game_resolution(&package, scale_percent as u8, previous.as_ref()) {
        Ok(saved) => saved,
        Err(error) => return java_string(&mut env, format!("ERROR: {error}")),
    };

    entries.retain(|entry| {
        resolution::SavedResolution::decode(entry)
            .map(|current| current.package != package)
            .unwrap_or(true)
    });
    entries.push(saved.encode());

    if !write_pref_set(&mut env, &context, 3, 0, &entries) {
        let rollback = if let Some(previous) = previous.as_ref() {
            resolution::apply_game_resolution(&package, previous.scale_percent, Some(&saved)).map(|_| ())
        } else {
            resolution::restore_game_resolution(&saved)
        };
        let detail = if rollback.is_err() {
            " Rollback không thành công; cần kiểm tra cấu hình GameManager."
        } else {
            ""
        };
        return java_string(&mut env, format!("ERROR: Không lưu được cấu hình Resolution.{detail}"));
    }

    java_string(
        &mut env,
        format!("OK: Đã đặt render scale {}% cho {}. Thoát hoàn toàn và mở lại game.", saved.scale_percent, saved.package),
    )
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeRestoreGameResolution<'local>(
    mut env: JNIEnv<'local>,
    _this: JObject<'local>,
    context: JObject<'local>,
    package: JString<'local>,
) -> jstring {
    let _operation = resolution::lock_resolution_operation();
    let Some(package) = read_java_string(&mut env, &package) else {
        return java_string(&mut env, "ERROR: Package không hợp lệ.".to_owned());
    };
    let mut entries = match read_pref_set(&mut env, &context, 3, 0) {
        Some(values) => values,
        None => return java_string(&mut env, "ERROR: Không đọc được cấu hình Resolution.".to_owned()),
    };
    let saved = entries
        .iter()
        .filter_map(|entry| resolution::SavedResolution::decode(entry))
        .find(|saved| saved.package == package);
    let Some(saved) = saved else {
        return java_string(&mut env, "ERROR: Game chưa có cấu hình Resolution của Q-space.".to_owned());
    };

    if let Err(error) = resolution::restore_game_resolution(&saved) {
        return java_string(&mut env, format!("ERROR: {error}"));
    }
    entries.retain(|entry| {
        resolution::SavedResolution::decode(entry)
            .map(|current| current.package != package)
            .unwrap_or(true)
    });
    if !write_pref_set(&mut env, &context, 3, 0, &entries) {
        return java_string(&mut env, "ERROR: GameManager đã khôi phục nhưng không xóa được bản ghi Q-space.".to_owned());
    }
    java_string(&mut env, "OK: Đã khôi phục cấu hình GameManager ban đầu.".to_owned())
}
