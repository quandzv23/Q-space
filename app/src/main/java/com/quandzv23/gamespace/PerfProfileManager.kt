package com.quandzv23.gamespace

/**
 * Compatibility facade used by the existing Android services and screens.
 *
 * Performance policy, sysfs access, root commands, frequency selection and
 * read-back verification are implemented in Rust (rust/src). This Kotlin
 * facade is intentionally thin and will be removed as its Android call sites
 * migrate to Rust-backed services.
 */
object PerfProfileManager {
    enum class Profile { BALANCED, PERFORMANCE, BATTERY_SAVER }

    fun clearBackgroundApps(context: android.content.Context, ownPackage: String, currentGamePackage: String?): Int =
        RustBridge.nativeClearBackgroundApps(context, ownPackage, currentGamePackage)

    fun readCpuUsagePercent(): Int =
        RustBridge.nativeReadCpuUsagePercent()

    fun readGpuUsagePercent(): Int =
        RustBridge.nativeReadGpuUsagePercent()

    fun hasRootAccess(): Boolean =
        RustBridge.nativeHasRoot()

    fun isProcessAlive(pkg: String): Boolean =
        RustBridge.nativeIsProcessAlive(pkg)

    fun captureCurrentAsDefault(context: android.content.Context): Boolean =
        RustBridge.nativeCaptureCurrentAsDefault(context)

    fun clearDefaultSnapshot(context: android.content.Context): Boolean =
        RustBridge.nativeClearDefaultSnapshot(context)

    fun applyGameProfile(profile: Profile): List<String> {
        val result = RustBridge.nativeApplyGameProfile(profile.ordinal)
        return result.lineSequence().filter { it.isNotBlank() }.toList()
    }

    fun restoreDefault(): Boolean =
        RustBridge.nativeRestoreDefault()

    fun turnScreenOff(): Boolean =
        RustBridge.nativeTurnScreenOff()
}
