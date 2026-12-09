use jni::{
    objects::{JObject, JString},
    sys::{jboolean, jint, jstring, JNI_FALSE, JNI_TRUE},
    JNIEnv,
};

use crate::{process, profiles, sysfs};

fn java_string(env: &mut JNIEnv<'_>, value: String) -> jstring {
    env.new_string(value)
        .map(|string| string.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read_java_string(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Option<String> {
    env.get_string(value).ok().map(|value| value.into())
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeHasRoot(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jboolean {
    if sysfs::root_available() { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeCaptureCurrentAsDefault(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) {
    profiles::capture_current_as_default();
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
pub extern "system" fn Java_com_quandzv23_gamespace_RustBridge_nativeClearBackgroundApps(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
    own_package: JString<'_>,
    current_game_package: JString<'_>,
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
    process::clear_background_apps(&own_package, current_game_package.as_deref())
}
