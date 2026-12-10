package com.quandzv23.gamespace

import android.content.Context

/**
 * Android lifecycle/API adapter only. Rust owns the keys, preference schema,
 * typed persistence operations and video-history transformation logic.
 * Original SharedPreferences file names and keys are retained for upgrade safety.
 */
object SettingsStore {
    private const val STORE = 0
    private const val TOUCH_LOCK = 0
    private const val CALL_BLOCK = 1
    private const val WIFI_OPT = 2
    private const val INTRO_PLAYED = 3
    private const val INTRO_VIDEO_ENABLED = 4
    private const val SERVICE_ENABLED = 5
    private const val TAB_Y = 0
    private const val TAB_POSITION_PERCENT = 2
    private const val INTRO_ROTATION = 1
    private const val INTRO_URI = 0
    private const val QUICK_APPS = 0

    fun isTouchLockEnabled(context: Context) = RustBridge.nativeGetBoolean(context, STORE, TOUCH_LOCK, false)
    fun setTouchLockEnabled(context: Context, enabled: Boolean) { RustBridge.nativePutBoolean(context, STORE, TOUCH_LOCK, enabled) }
    fun isCallBlockEnabled(context: Context) = RustBridge.nativeGetBoolean(context, STORE, CALL_BLOCK, false)
    fun setCallBlockEnabled(context: Context, enabled: Boolean) { RustBridge.nativePutBoolean(context, STORE, CALL_BLOCK, enabled) }
    fun isWifiOptimizeEnabled(context: Context) = RustBridge.nativeGetBoolean(context, STORE, WIFI_OPT, false)
    fun setWifiOptimizeEnabled(context: Context, enabled: Boolean) { RustBridge.nativePutBoolean(context, STORE, WIFI_OPT, enabled) }

    fun getTabPositionPercent(context: Context, screenHeight: Int, tabHeight: Int): Int {
        val stored = RustBridge.nativeGetInt(context, STORE, TAB_POSITION_PERCENT, -1)
        if (stored in 0..100) return RustBridge.nativeClampTabPositionPercent(stored)

        // Migrate the previous absolute-pixel setting once, preserving the user's old placement.
        val legacyY = RustBridge.nativeGetInt(context, STORE, TAB_Y, -1)
        val migrated = if (legacyY >= 0) {
            RustBridge.nativeTabPositionPercentFromY(legacyY, screenHeight, tabHeight)
        } else {
            50
        }
        setTabPositionPercent(context, migrated)
        return migrated
    }

    fun setTabPositionPercent(context: Context, percent: Int) {
        val normalized = RustBridge.nativeClampTabPositionPercent(percent)
        RustBridge.nativePutInt(context, STORE, TAB_POSITION_PERCENT, normalized)
    }

    fun setTabPositionFromY(context: Context, y: Int, screenHeight: Int, tabHeight: Int) {
        setTabPositionPercent(
            context,
            RustBridge.nativeTabPositionPercentFromY(y, screenHeight, tabHeight)
        )
    }

    fun getQuickApps(context: Context): Set<String> = RustBridge.nativeGetStringSet(context, STORE, QUICK_APPS).toSet()
    fun addQuickApp(context: Context, packageName: String) { RustBridge.nativeModifyStringSet(context, STORE, QUICK_APPS, packageName, true) }
    fun removeQuickApp(context: Context, packageName: String) { RustBridge.nativeModifyStringSet(context, STORE, QUICK_APPS, packageName, false) }

    fun getIntroVideoUri(context: Context): String? = RustBridge.nativeGetString(context, STORE, INTRO_URI)

    fun setIntroPlayed(context: Context, played: Boolean) { RustBridge.nativePutBoolean(context, STORE, INTRO_PLAYED, played) }

    fun getIntroVideoRotation(context: Context): Int = RustBridge.nativeGetInt(context, STORE, INTRO_ROTATION, 0)

    fun isIntroVideoEnabled(context: Context): Boolean = RustBridge.nativeGetBoolean(context, STORE, INTRO_VIDEO_ENABLED, true)
    fun setIntroVideoEnabled(context: Context, enabled: Boolean) { RustBridge.nativePutBoolean(context, STORE, INTRO_VIDEO_ENABLED, enabled) }

    fun getIntroVideoHistory(context: Context): List<Pair<String, Int>> =
        RustBridge.nativeGetVideoHistory(context).asList().chunked(2).mapNotNull { row ->
            val uri = row.getOrNull(0) ?: return@mapNotNull null
            uri to (row.getOrNull(1)?.toIntOrNull() ?: 0)
        }

    // Automatic game recognition is enabled by default on fresh installs; an explicit user opt-out is kept.
    fun isServiceEnabled(context: Context): Boolean = RustBridge.nativeGetBoolean(context, STORE, SERVICE_ENABLED, true)
    fun setServiceEnabled(context: Context, enabled: Boolean) { RustBridge.nativePutBoolean(context, STORE, SERVICE_ENABLED, enabled) }
}
