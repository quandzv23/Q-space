package com.quandzv23.gamespace

import android.content.Context

/** Thin JNI boundary for the Rust-owned app core and preference store. */
object RustBridge {
    init { System.loadLibrary("qspace_core") }

    external fun nativeProbeGameResolution(): String
    external fun nativeGetGameResolutionScale(context: Context, packageName: String): Int
    external fun nativeApplyGameResolution(context: Context, packageName: String, scalePercent: Int): String
    external fun nativeRestoreGameResolution(context: Context, packageName: String): String

    external fun nativeHasRoot(): Boolean
    external fun nativeCaptureCurrentAsDefault(context: Context): Boolean
    external fun nativeClearDefaultSnapshot(context: Context): Boolean
    external fun nativeApplyGameProfile(profile: Int): String
    external fun nativeRestoreDefault(): Boolean
    external fun nativeReadCpuUsagePercent(): Int
    external fun nativeReadGpuUsagePercent(): Int
    external fun nativeTurnScreenOff(): Boolean
    external fun nativeIsProcessAlive(packageName: String): Boolean
    external fun nativeClearBackgroundApps(context: Context, ownPackage: String, currentGamePackage: String?): Int
    external fun nativeLatestForegroundPackage(packages: Array<String>, timestampsMs: LongArray): String?
    external fun nativeEvaluateForegroundApp(context: Context, activePackage: String, ownPackage: String): Int
    external fun nativeCurrentGamePackage(): String?
    external fun nativeResetForegroundState()
    external fun nativeShouldRejectCall(callState: Int, hasActiveGame: Boolean, blockingEnabled: Boolean): Boolean
    external fun nativeDecideOverlayServiceAction(foregroundDecision: Int, hasActiveGame: Boolean, bubbleStarted: Boolean, hasOverlayPermission: Boolean): Int
    external fun nativeShouldApplyGameProfile(stopping: Boolean, profileSnapshotReady: Boolean, hasActiveGame: Boolean): Boolean
    external fun nativeShouldRestoreDefault(stopping: Boolean, profileSnapshotReady: Boolean, hasActiveGame: Boolean): Boolean

    external fun nativeReduceOverlayState(state: Int, action: Int, value: Int): Int
    external fun nativeToggleOverlayState(state: Int, action: Int): Int
    external fun nativeOverlayFlag(state: Int, flag: Int): Boolean

    external fun nativeCurrentProfile(): Int
    external fun nativeNextDndFilter(currentFilter: Int): Int
    external fun nativeDndFilterEnabled(currentFilter: Int): Boolean
    external fun nativeReducedAspectRatio(screenWidth: Int, screenHeight: Int): IntArray
    external fun nativeQuickAppLaunchBounds(screenWidth: Int, screenHeight: Int): IntArray
    external fun nativeComputeOverlayMetrics(screenWidth: Int, screenHeight: Int, density: Float): IntArray
    external fun nativeClassifyEdgeGesture(dx: Float, dy: Float, currentAxis: Int): Int
    external fun nativeClampEdgeTabY(startY: Int, deltaY: Float, screenHeight: Int, tabHeight: Int): Int
    external fun nativeClampTabPositionPercent(percent: Int): Int
    external fun nativeTabYFromPercent(percent: Int, screenHeight: Int, tabHeight: Int): Int
    external fun nativeTabPositionPercentFromY(y: Int, screenHeight: Int, tabHeight: Int): Int
    external fun nativeEdgePanelDragX(startX: Int, deltaX: Float, panelWidth: Int): Int
    external fun nativeResolveEdgeGesture(axis: Int, startX: Int, deltaX: Float, panelWidth: Int, panelWasOpen: Boolean, cancelled: Boolean): Int
    external fun nativeSetSelectedGame(packageName: String?)
    external fun nativeGetSelectedGame(): String?
    external fun nativeSortPackageNames(packages: Array<String>): Array<String>
    external fun nativeResolveAndSetGameSelection(preferredPackage: String?, launchableCandidates: Array<String>): String?
    external fun nativeFilterAppIndexes(packages: Array<String>, labels: Array<String>, query: String): IntArray
    external fun nativeGetGameMembership(context: Context, packages: Array<String>): BooleanArray
    external fun nativePartitionGameIndexes(context: Context, packages: Array<String>): IntArray?

    external fun nativeConsumeIntroPlayback(context: Context): Boolean
    external fun nativeGetBoolean(context: Context, storeId: Int, keyId: Int, defaultValue: Boolean): Boolean
    external fun nativePutBoolean(context: Context, storeId: Int, keyId: Int, value: Boolean): Boolean
    external fun nativeGetInt(context: Context, storeId: Int, keyId: Int, defaultValue: Int): Int
    external fun nativePutInt(context: Context, storeId: Int, keyId: Int, value: Int): Boolean
    external fun nativeGetString(context: Context, storeId: Int, keyId: Int): String?
    external fun nativePutString(context: Context, storeId: Int, keyId: Int, value: String?): Boolean
    external fun nativeGetStringSet(context: Context, storeId: Int, keyId: Int): Array<String>
    external fun nativeModifyStringSet(context: Context, storeId: Int, keyId: Int, value: String, add: Boolean): Boolean

    external fun nativeSelectIntroVideo(context: Context, uri: String): Boolean
    external fun nativeUseIntroVideoHistory(context: Context, uri: String, rotation: Int): Boolean
    external fun nativeRotateIntroVideo(context: Context): Int
    external fun nativeGetVideoHistory(context: Context): Array<String>
}
