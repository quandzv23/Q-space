package com.quandzv23.gamespace

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.app.usage.UsageStatsManager
import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.provider.Settings
import android.telecom.TelecomManager
import android.telephony.PhoneStateListener
import android.telephony.TelephonyManager
import java.util.concurrent.Executors

/**
 * Foreground service chạy nền, poll app đang hiển thị mỗi giây qua
 * UsageStatsManager (cần quyền "Usage access" cấp thủ công 1 lần trong Cài đặt).
 * Khi app foreground nằm trong GameListStore -> bật profile hiệu năng + bubble.
 * Khi rời game -> khôi phục mặc định + tắt bubble.
 */
class GameWatcherService : Service() {

    private val handler = Handler(Looper.getMainLooper())
    private val currentGamePackage: String?
        get() = RustBridge.nativeCurrentGamePackage()

    private val profileInitLock = Any()
    private val profileExecutor = Executors.newSingleThreadExecutor { task ->
        Thread(task, "QspaceProfile")
    }
    @Volatile private var stopping = false
    @Volatile private var profileSnapshotReady = false

    // Tracks whether the Android overlay service was started in this watcher instance.
    private var bubbleStarted = false
    private var lastOverlayEnsureAtMs = 0L
    private var initialForegroundRecoveryPending = true
    private var lastForegroundRecoveryAtMs = 0L
    private var overlayStopReconciled = false
    private var usageAccessUnavailable = false
    private var callListenerRegistered = false

    @Suppress("DEPRECATION")
    private val phoneStateListener = object : PhoneStateListener() {
        @Suppress("DEPRECATION")
        override fun onCallStateChanged(state: Int, phoneNumber: String?) {
            if (RustBridge.nativeShouldRejectCall(
                state,
                currentGamePackage != null,
                SettingsStore.isCallBlockEnabled(this@GameWatcherService)
            )) {
                rejectIncomingCall()
            }
        }
    }

    private val pollRunnable = object : Runnable {
        override fun run() {
            checkForegroundApp()
            handler.postDelayed(this, 1000L)
        }
    }

    override fun onCreate() {
        super.onCreate()
        RustBridge.nativeResetForegroundState()
        startForeground(NOTIF_ID, buildNotification())

        // Run all root-backed profile operations on one queue. This prevents sysfs writes
        // from blocking the app's main thread or racing each other during rapid game switches.
        profileExecutor.execute {
            // Root/sysfs initialization must not prevent the Android watcher from starting.
            // Profile operations remain queued behind this retry loop until a valid baseline exists.
            while (!stopping && !profileSnapshotReady) {
                if (!PerfProfileManager.hasRootAccess()) {
                    // Do not repeatedly issue several privileged sysfs reads on unrooted
                    // devices. Recheck at a low frequency in case the user grants root later.
                    if (!stopping) Thread.sleep(10_000)
                    continue
                }
                synchronized(profileInitLock) {
                    if (!stopping && !profileSnapshotReady) {
                        val captured =
                            PerfProfileManager.captureCurrentAsDefault(this@GameWatcherService)
                        // A previous process may have died with a profile still applied.
                        // Do not enable automatic changes until the saved baseline is restored.
                        profileSnapshotReady =
                            captured && !stopping && PerfProfileManager.restoreDefault()
                    }
                }
                if (!stopping && !profileSnapshotReady) {
                    // Kernel nodes may be unavailable on this ROM; avoid a tight retry loop.
                    Thread.sleep(5_000)
                }
            }
        }

        // Foreground detection and call blocking use Android APIs, not root access.
        // Start them immediately even when the kernel baseline is not readable yet.
        handler.post(pollRunnable)
        registerCallListener()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        return START_STICKY
    }

    override fun onDestroy() {
        synchronized(profileInitLock) {
            stopping = true
        }

        unregisterCallListener()
        handler.removeCallbacks(pollRunnable)
        RustBridge.nativeResetForegroundState()
        hideBubble()

        // This task is queued after any in-flight apply/restore operation. It guarantees
        // the last sysfs action is a restore, then retires the snapshot only on success.
        profileExecutor.execute {
            val baselineReady = profileSnapshotReady ||
                PerfProfileManager.captureCurrentAsDefault(this@GameWatcherService)
            if (baselineReady && PerfProfileManager.restoreDefault()) {
                PerfProfileManager.clearDefaultSnapshot(this@GameWatcherService)
            }
        }
        profileExecutor.shutdown()
        super.onDestroy()
    }

    /**
     * Gọi khi người dùng vuốt app khỏi Recents. Service (và cả process) vẫn tiếp tục
     * sống để theo dõi game (đúng mục đích của nó) — KHÔNG dừng service ở đây.
     * Nhưng vì cờ "đã phát video mở app" trước đây gắn theo process (static), nên
     * process sống sót qua lần vuốt Recents khiến video không phát lại được nữa,
     * phải Force Stop mới reset — đây chính là bug người dùng gặp.
     * Sửa: reset cờ này (lưu trong SharedPreferences) ngay tại đây, để lần mở app
     * tiếp theo (dù process cũ có còn sống hay không) đều phát lại video mở app.
     */
    override fun onTaskRemoved(rootIntent: Intent?) {
        SettingsStore.setIntroPlayed(this, false)
        super.onTaskRemoved(rootIntent)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun checkForegroundApp() {
        if (!callListenerRegistered) registerCallListener()
        val usm = getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager
        val end = System.currentTimeMillis()
        // Keep a wider event window so a service restart during an active game can
        // recover the most recent foreground package instead of waiting for another switch.
        // After a service/process restart, the game may already have been in the foreground
        // for longer than the old 10-second window. Recover that session from recent history
        // once; subsequent polls stay small and cheap.
        val elapsedNow = SystemClock.elapsedRealtime()
        val shouldRecoverForeground = initialForegroundRecoveryPending &&
            (lastForegroundRecoveryAtMs == 0L || elapsedNow - lastForegroundRecoveryAtMs >= 30_000L)
        if (shouldRecoverForeground) lastForegroundRecoveryAtMs = elapsedNow
        val recoveryWindow = if (shouldRecoverForeground) 24L * 60L * 60L * 1000L else 10_000L
        val begin = end - recoveryWindow
        val events = try {
            usm.queryEvents(begin, end)
        } catch (e: SecurityException) {
            handleUsageAccessLost()
            return
        }
        usageAccessUnavailable = false
        val foregroundPackages = ArrayList<String>()
        val foregroundTimestamps = ArrayList<Long>()

        fun appendForegroundEvents(source: android.app.usage.UsageEvents) {
            val event = android.app.usage.UsageEvents.Event()
            while (source.hasNextEvent()) {
                source.getNextEvent(event)
                if (event.eventType == android.app.usage.UsageEvents.Event.MOVE_TO_FOREGROUND) {
                    val eventPackage = event.packageName
                    if (!eventPackage.isNullOrEmpty()) {
                        foregroundPackages.add(eventPackage)
                        foregroundTimestamps.add(event.timeStamp)
                    }
                }
            }
        }
        appendForegroundEvents(events)

        // If the 10-second window contains no transitions while a game is still marked
        // active, periodically rebuild the last foreground package from longer history.
        // This recovers a missed HOME/launcher transition instead of leaving the overlay
        // attached indefinitely after the selected app has already been exited.
        if (foregroundPackages.isEmpty() &&
            currentGamePackage != null &&
            elapsedNow - lastForegroundRecoveryAtMs >= 30_000L
        ) {
            lastForegroundRecoveryAtMs = elapsedNow
            val recoveryEvents = try {
                usm.queryEvents(end - 24L * 60L * 60L * 1000L, end)
            } catch (e: SecurityException) {
                handleUsageAccessLost()
                return
            }
            appendForegroundEvents(recoveryEvents)
        }
        if (foregroundPackages.isNotEmpty()) initialForegroundRecoveryPending = false
        val lastPackage = RustBridge.nativeLatestForegroundPackage(
            foregroundPackages.toTypedArray(),
            foregroundTimestamps.map { it }.toLongArray()
        )
        // Route Q-space itself through Rust too: returning from a game to this
        // Activity must produce LeaveGame and stop the edge overlay, not be ignored.
        val decision = if (lastPackage == null) {
            0
        } else {
            RustBridge.nativeEvaluateForegroundApp(this, lastPackage, packageName)
        }

        when (decision) {
            1 -> profileExecutor.execute {
                if (RustBridge.nativeShouldApplyGameProfile(
                        stopping,
                        profileSnapshotReady,
                        currentGamePackage != null
                    )
                ) {
                    PerfProfileManager.applyGameProfile(PerfProfileManager.Profile.PERFORMANCE)
                }
            }
            2 -> profileExecutor.execute {
                if (RustBridge.nativeShouldRestoreDefault(
                        stopping,
                        profileSnapshotReady,
                        currentGamePackage != null
                    )
                ) {
                    PerfProfileManager.restoreDefault()
                }
            }
        }
        syncOverlayService(decision)
    }

    private fun hasOverlayPermission(): Boolean =
        Settings.canDrawOverlays(this)

    private fun syncOverlayService(foregroundDecision: Int) {
        val hasActiveGame = currentGamePackage != null
        val overlayPermission = hasOverlayPermission()

        // Reconcile once even when bubbleStarted was reset by a watcher process restart.
        // This removes an overlay left behind by an older service instance.
        if (!hasActiveGame || !overlayPermission) {
            if (!overlayStopReconciled || bubbleStarted || foregroundDecision == 2) {
                hideBubble()
            }
            overlayStopReconciled = true
            return
        }
        overlayStopReconciled = false

        val now = SystemClock.elapsedRealtime()
        // The watcher periodically renews the overlay service lease. If Android kills it,
        // the existing 5-second reconciliation starts it again.
        val overlayRecentlyEnsured = bubbleStarted &&
            now - lastOverlayEnsureAtMs < OVERLAY_RECONCILE_INTERVAL_MS
        when (RustBridge.nativeDecideOverlayServiceAction(
            foregroundDecision,
            hasActiveGame,
            overlayRecentlyEnsured,
            overlayPermission
        )) {
            1 -> showBubble()
            2 -> hideBubble()
        }
    }

    private fun handleUsageAccessLost() {
        if (usageAccessUnavailable) return
        usageAccessUnavailable = true
        initialForegroundRecoveryPending = true
        lastForegroundRecoveryAtMs = 0L
        RustBridge.nativeResetForegroundState()
        // onDestroy queues a baseline restore behind any in-flight profile write.
        // Stop instead of polling a protected API once per second without permission.
        hideBubble()
        overlayStopReconciled = true
        stopSelf()
    }

    private fun showBubble() {
        if (!hasOverlayPermission()) {
            bubbleStarted = false
            return
        }
        val activePackage = currentGamePackage ?: return
        val intent = Intent(this, OverlayBubbleService::class.java)
            .putExtra("target_package", activePackage)
        try {
            startService(intent)
            bubbleStarted = true
            lastOverlayEnsureAtMs = SystemClock.elapsedRealtime()
        } catch (e: Exception) {
            // A transient background-service restriction must not crash the watcher;
            // the next reconciliation cycle retries while the selected game stays active.
            bubbleStarted = false
            lastOverlayEnsureAtMs = 0L
        }
    }

    private fun hideBubble() {
        stopService(Intent(this, OverlayBubbleService::class.java))
        bubbleStarted = false
        lastOverlayEnsureAtMs = 0L
    }

    @Suppress("DEPRECATION")
    private fun registerCallListener() {
        val hasPhoneStatePermission =
            androidx.core.content.ContextCompat.checkSelfPermission(
                this,
                android.Manifest.permission.READ_PHONE_STATE
            ) == android.content.pm.PackageManager.PERMISSION_GRANTED
        if (!hasPhoneStatePermission) {
            if (callListenerRegistered) unregisterCallListener()
            return
        }
        if (callListenerRegistered) return
        try {
            val tm = getSystemService(Context.TELEPHONY_SERVICE) as TelephonyManager
            tm.listen(phoneStateListener, PhoneStateListener.LISTEN_CALL_STATE)
            callListenerRegistered = true
        } catch (e: SecurityException) {
            callListenerRegistered = false
            // Permission may be granted while this service is running; the next poll retries.
        }
    }

    @Suppress("DEPRECATION")
    private fun unregisterCallListener() {
        if (!callListenerRegistered) return
        try {
            val tm = getSystemService(Context.TELEPHONY_SERVICE) as TelephonyManager
            tm.listen(phoneStateListener, PhoneStateListener.LISTEN_NONE)
        } catch (e: Exception) {
        } finally {
            callListenerRegistered = false
        }
    }

    private fun rejectIncomingCall() {
        try {
            val telecomManager = getSystemService(Context.TELECOM_SERVICE) as TelecomManager
            telecomManager.endCall()
        } catch (e: SecurityException) {
            // Chưa cấp quyền ANSWER_PHONE_CALLS
        }
    }

    private fun buildNotification(): Notification {
        val channelId = "gamespace_watcher"
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(channelId) == null) {
            nm.createNotificationChannel(
                NotificationChannel(channelId, "Qspace", NotificationManager.IMPORTANCE_MIN)
            )
        }
        return Notification.Builder(this, channelId)
            .setContentTitle("Qspace đang theo dõi")
            .setSmallIcon(android.R.drawable.ic_menu_manage)
            .setOngoing(true)
            .build()
    }

    companion object {
        private const val NOTIF_ID = 42
        private const val OVERLAY_RECONCILE_INTERVAL_MS = 5_000L
    }
}
