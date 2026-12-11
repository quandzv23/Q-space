#!/system/bin/sh

QSPACE_PACKAGE="com.quandzv23.gamespace"
QSPACE_LOG="/data/adb/qspace-permission-helper.log"

qspace_log() {
    mkdir -p /data/adb 2>/dev/null
    printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S' 2>/dev/null)" "$*" >> "$QSPACE_LOG"
}

qspace_is_installed() {
    pm path "$QSPACE_PACKAGE" 2>/dev/null | grep -q '^package:'
}

qspace_appop_set() {
    _qspace_op="$1"

    if command -v cmd >/dev/null 2>&1; then
        if cmd appops set "$QSPACE_PACKAGE" "$_qspace_op" allow >/dev/null 2>&1; then
            return 0
        fi
    fi

    if command -v appops >/dev/null 2>&1; then
        if appops set "$QSPACE_PACKAGE" "$_qspace_op" allow >/dev/null 2>&1; then
            return 0
        fi
    fi

    return 1
}

qspace_appop_allowed() {
    _qspace_op="$1"
    _qspace_state=""

    if command -v cmd >/dev/null 2>&1; then
        _qspace_state="$(cmd appops get "$QSPACE_PACKAGE" "$_qspace_op" 2>/dev/null)"
    fi
    if [ -z "$_qspace_state" ] && command -v appops >/dev/null 2>&1; then
        _qspace_state="$(appops get "$QSPACE_PACKAGE" "$_qspace_op" 2>/dev/null)"
    fi

    printf '%s\n' "$_qspace_state" | grep -Eiq 'allow([;[:space:]]|$)'
}

qspace_ensure_appop() {
    _qspace_op="$1"
    _qspace_label="$2"

    if ! qspace_appop_set "$_qspace_op"; then
        qspace_log "ERROR: could not set app-op $_qspace_op"
        return 1
    fi

    if ! qspace_appop_allowed "$_qspace_op"; then
        qspace_log "ERROR: app-op $_qspace_op was set but could not be verified"
        return 1
    fi

    qspace_log "OK: $_qspace_label ($_qspace_op) granted"
    return 0
}

qspace_ensure_permission() {
    _qspace_permission="$1"
    _qspace_output="$(pm grant "$QSPACE_PACKAGE" "$_qspace_permission" 2>&1)"
    _qspace_result=$?
    _qspace_state="$(pm check-permission "$_qspace_permission" "$QSPACE_PACKAGE" 2>/dev/null)"

    if [ "$_qspace_state" = "granted" ]; then
        qspace_log "OK: $_qspace_permission granted and verified"
        return 0
    fi

    if [ "$_qspace_result" -eq 0 ]; then
        qspace_log "ERROR: pm grant returned success but check-permission did not confirm $_qspace_permission"
    else
        qspace_log "ERROR: could not grant $_qspace_permission: $_qspace_output"
    fi
    return 1
}

qspace_apply_permissions() {
    if ! qspace_is_installed; then
        qspace_log "Q-space is not installed yet; waiting for package $QSPACE_PACKAGE"
        return 1
    fi

    qspace_log "Applying required special access for $QSPACE_PACKAGE"
    _qspace_failed=0

    qspace_ensure_appop "GET_USAGE_STATS" "Usage Access" || _qspace_failed=1
    qspace_ensure_appop "SYSTEM_ALERT_WINDOW" "Display over other apps" || _qspace_failed=1
    qspace_ensure_permission "android.permission.WRITE_SECURE_SETTINGS" || _qspace_failed=1

    if [ "$_qspace_failed" -eq 0 ]; then
        qspace_log "Completed: Q-space special access is ready"
        return 0
    fi

    qspace_log "Completed with errors: inspect $QSPACE_LOG"
    return 1
}
