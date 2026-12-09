package com.quandzv23.gamespace

/**
 * Minimal JNI boundary. All policy and device-facing root logic is implemented
 * in the Rust qspace-core library; this object only exposes Android-callable APIs.
 */
object RustBridge {
    init {
        System.loadLibrary("qspace_core")
    }

    external fun nativeHasRoot(): Boolean
    external fun nativeCaptureCurrentAsDefault()
    external fun nativeApplyGameProfile(profile: Int): String
    external fun nativeRestoreDefault(): Boolean
    external fun nativeReadCpuUsagePercent(): Int
    external fun nativeReadGpuUsagePercent(): Int
    external fun nativeTurnScreenOff(): Boolean
    external fun nativeIsProcessAlive(packageName: String): Boolean
    external fun nativeClearBackgroundApps(
        ownPackage: String,
        currentGamePackage: String?
    ): Int
}
