package com.quandzv23.gamespace

import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.app.NotificationManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.PixelFormat
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.util.DisplayMetrics
import android.view.Gravity
import android.view.LayoutInflater
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.TextView
import android.widget.Toast
import kotlin.concurrent.thread
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Thanh vuốt cạnh phải màn hình (edge tab) — vuốt vào trong để mở panel
 * hiệu năng/thông báo, giống thanh công cụ Xiaomi Game Turbo, thay cho
 * bong bóng nổi tròn trước đây.
 */
class OverlayBubbleService : Service() {

    private object OverlayUiFlag {
        const val PANEL_OPEN = 0
        const val DND = 1
        const val TOUCH_LOCK = 2
        const val CALL_BLOCK = 3
        const val WIFI_OPTIMIZATION = 4
        const val PANEL_TRANSITIONING = 5
    }

    private object OverlayUiAction {
        const val SET_DND = 2
        const val SET_TOUCH_LOCK = 3
        const val SET_CALL_BLOCK = 4
        const val SET_WIFI_OPTIMIZATION = 5
        const val BEGIN_PANEL_OPEN = 6
        const val COMPLETE_PANEL_OPEN = 7
        const val BEGIN_PANEL_CLOSE = 8
        const val COMPLETE_PANEL_CLOSE = 9
    }


    private lateinit var windowManager: WindowManager
    private var tabView: View? = null
    private var panelView: View? = null
    private var tabParams: WindowManager.LayoutParams? = null
    private var panelParams: WindowManager.LayoutParams? = null

    private var screenWidthPx = 0
    private var screenHeightPx = 0
    private var panelWidthPx = 0
    private var tabHeightPx = 0
    // Ở chế độ dọc, thanh vuốt cách mép trái màn hình 1 khoảng nhỏ thay vì dính sát mép
    // (game dọc thường có UI/nút bấm sát viền, dính mép dễ đụng/khó bấm hơn).
    private var portraitTabOffsetPx = 0

    // Giữ CPU/game chạy khi màn hình bị tắt qua nút "Tắt màn hình" — không có cái này
    // hệ thống sẽ cho cả process ngủ theo màn hình, auto-click/game sẽ đứng luôn.
    private var screenOffWakeLock: PowerManager.WakeLock? = null
    private var screenOnReceiver: BroadcastReceiver? = null
    private val wakeLockTimeoutHandler = Handler(Looper.getMainLooper())
    private val wakeLockTimeoutRunnable = Runnable { releaseScreenOffWakeLock() }
    // The overlay's UI state machine is Rust-owned; this Int is only its opaque JNI handle.
    private var overlayState: Int = 0
    private val isPanelOpen: Boolean
        get() = RustBridge.nativeOverlayFlag(overlayState, OverlayUiFlag.PANEL_OPEN)
    private val isPanelTransitioning: Boolean
        get() = RustBridge.nativeOverlayFlag(overlayState, OverlayUiFlag.PANEL_TRANSITIONING)
    private var panelAnimator: ValueAnimator? = null
    // The profile engine is the single source of truth; watcher and overlay share it.
    private val currentProfile: PerfProfileManager.Profile
        get() = when (RustBridge.nativeCurrentProfile()) {
            1 -> PerfProfileManager.Profile.PERFORMANCE
            2 -> PerfProfileManager.Profile.BATTERY_SAVER
            else -> PerfProfileManager.Profile.BALANCED
        }

    private fun setOverlayState(action: Int, value: Int) {
        overlayState = RustBridge.nativeReduceOverlayState(overlayState, action, value)
    }

    private fun setOverlayFlag(action: Int, enabled: Boolean) {
        setOverlayState(action, if (enabled) 1 else 0)
    }
    private var targetPackage: String? = null
    private var overlayInitialized = false
    private val watcherHeartbeatHandler = Handler(Looper.getMainLooper())
    private var lastWatcherHeartbeatAtMs = 0L
    private val watcherLeaseRunnable = Runnable {
        val elapsed = SystemClock.elapsedRealtime() - lastWatcherHeartbeatAtMs
        if (lastWatcherHeartbeatAtMs == 0L || elapsed >= WATCHER_HEARTBEAT_TIMEOUT_MS) {
            stopSelf()
        }
    }

    private fun renewWatcherLease() {
        lastWatcherHeartbeatAtMs = SystemClock.elapsedRealtime()
        watcherHeartbeatHandler.removeCallbacks(watcherLeaseRunnable)
        watcherHeartbeatHandler.postDelayed(watcherLeaseRunnable, WATCHER_HEARTBEAT_TIMEOUT_MS)
    }

    private var panelStatsHandler: Handler? = null
    @Volatile private var panelStatsRunning = false
    private val panelStatsReadInFlight = AtomicBoolean(false)


    // Khóa cảm ứng góc (chống chạm nhầm)
    private var touchLockTopLeft: View? = null
    private var touchLockTopRight: View? = null

    // Tối ưu WiFi — giữ radio ở chế độ độ trễ thấp, tránh tụt ping do tiết kiệm pin
    private var wifiLock: android.net.wifi.WifiManager.WifiLock? = null

    override fun onCreate() {
        super.onCreate()
        overlayState = 0
        setOverlayFlag(OverlayUiAction.SET_TOUCH_LOCK, SettingsStore.isTouchLockEnabled(this))
        setOverlayFlag(OverlayUiAction.SET_CALL_BLOCK, SettingsStore.isCallBlockEnabled(this))
        setOverlayFlag(OverlayUiAction.SET_WIFI_OPTIMIZATION, SettingsStore.isWifiOptimizeEnabled(this))
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
    }

    @Suppress("DEPRECATION")
    private fun refreshScreenMetrics(): Boolean {
        val dm = DisplayMetrics()
        // Real metrics keep the touch target inside the physical display even when a game
        // switches immersive/system-bar modes or rotates between portrait and landscape.
        windowManager.defaultDisplay.getRealMetrics(dm)
        val oldWidth = screenWidthPx
        val oldHeight = screenHeightPx
        val oldPanelWidth = panelWidthPx
        val oldTabHeight = tabHeightPx
        val oldOffset = portraitTabOffsetPx
        screenWidthPx = dm.widthPixels
        screenHeightPx = dm.heightPixels
        val metrics = RustBridge.nativeComputeOverlayMetrics(screenWidthPx, screenHeightPx, dm.density)
        panelWidthPx = metrics[0]
        tabHeightPx = metrics[1]
        portraitTabOffsetPx = metrics[2]
        return oldWidth != screenWidthPx || oldHeight != screenHeightPx ||
            oldPanelWidth != panelWidthPx || oldTabHeight != tabHeightPx || oldOffset != portraitTabOffsetPx
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val newPackage = intent?.getStringExtra("target_package")
        if (newPackage.isNullOrBlank() || !android.provider.Settings.canDrawOverlays(this)) {
            stopSelf(startId)
            return START_NOT_STICKY
        }

        val targetChanged = newPackage != targetPackage
        targetPackage = newPackage
        renewWatcherLease()

        // This service must only exist while the watcher confirms a selected game is active.
        // Do not attach windows from onCreate: Android must not resurrect a stale edge tab
        // from a sticky service with a null restart intent.
        val geometryChanged = refreshScreenMetrics()
        if (!overlayInitialized) {
            addEdgeTab()
            overlayInitialized = true
            if (SettingsStore.isTouchLockEnabled(this)) showTouchLock()
            if (SettingsStore.isWifiOptimizeEnabled(this)) enableWifiOptimization()
        }
        if (geometryChanged || targetChanged) resetTabToEdge()
        ensureTabAttached()
        return START_NOT_STICKY
    }

    /** Đưa thanh vuốt về đúng mép trái màn hình theo kích thước vừa đo lại, đóng panel nếu đang mở. */
    private fun resetTabToEdge() {
        if (isPanelOpen || isPanelTransitioning) snapPanelClosed()
        tabParams?.let {
            it.x = portraitTabOffsetPx
            val positionPercent = SettingsStore.getTabPositionPercent(this, screenHeightPx, tabHeightPx)
            it.y = RustBridge.nativeTabYFromPercent(positionPercent, screenHeightPx, tabHeightPx)
            tabView?.let { tv -> updateOverlayLayoutSafely(tv, it) }
        }
    }

    private fun ensureTabAttached() {
        if (tabView?.isAttachedToWindow == true) return
        tabView = null
        tabParams = null
        addEdgeTab()
    }

    private fun updateOverlayLayoutSafely(view: View, params: WindowManager.LayoutParams): Boolean {
        return try {
            windowManager.updateViewLayout(view, params)
            true
        } catch (e: Exception) {
            // Detach a stale window before dropping our reference; otherwise a failed
            // updateViewLayout could leave an orphan overlay that cannot be removed later.
            try {
                if (view.isAttachedToWindow) windowManager.removeView(view)
            } catch (_: Exception) { }
            if (view === tabView) {
                tabView = null
                tabParams = null
            } else if (view === panelView) {
                val activeAnimator = panelAnimator
                panelAnimator = null
                activeAnimator?.cancel()
                panelView = null
                panelParams = null
                stopPanelStatsPolling()
                setOverlayState(OverlayUiAction.COMPLETE_PANEL_CLOSE, 0)
            }
            false
        }
    }

    private fun addEdgeTab() {
        if (tabView?.isAttachedToWindow == true) return
        val view = LayoutInflater.from(this).inflate(R.layout.edge_tab, null)
        tabView = view

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            // The handle is intentionally anchored to the physical left edge; do not let
            // layout-direction changes move it to the opposite side unexpectedly.
            gravity = Gravity.TOP or Gravity.LEFT
            x = portraitTabOffsetPx
            y = RustBridge.nativeTabYFromPercent(
                SettingsStore.getTabPositionPercent(this@OverlayBubbleService, screenHeightPx, tabHeightPx),
                screenHeightPx,
                tabHeightPx
            )
        }
        tabParams = params

        var startTouchX = 0f
        var startTouchY = 0f
        var startTabY = 0
        var startPanelX = -panelWidthPx
        var panelWasOpenAtTouchDown = false
        var verticalDrag = false
        var horizontalDrag = false

        fun finishTouchGesture(dx: Float, dy: Float, cancelled: Boolean) {
            val axis = when {
                verticalDrag -> 1
                horizontalDrag -> 2
                else -> 0
            }
            // A long diagonal movement that never clearly selected an axis is not a tap.
            // Preserve the panel's previous state instead of accidentally toggling it.
            val ambiguousDrag = axis == 0 &&
                kotlin.math.hypot(dx.toDouble(), dy.toDouble()) > 18.0
            when (RustBridge.nativeResolveEdgeGesture(
                axis,
                startPanelX,
                dx,
                panelWidthPx,
                panelWasOpenAtTouchDown,
                cancelled || ambiguousDrag
            )) {
                1 -> {
                    tabParams?.let {
                        SettingsStore.setTabPositionFromY(
                            this@OverlayBubbleService, it.y, screenHeightPx, tabHeightPx
                        )
                    }
                    // ACTION_DOWN creates a hidden panel to prepare for a swipe.
                    if (!panelWasOpenAtTouchDown) snapPanelClosed()
                }
                2 -> snapPanelOpen()
                3 -> snapPanelClosed()
                else -> togglePanel()
            }
        }

        view.setOnTouchListener { _, event ->
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    startTouchX = event.rawX
                    startTouchY = event.rawY
                    startTabY = tabParams?.y ?: 260
                    verticalDrag = false
                    horizontalDrag = false
                    panelWasOpenAtTouchDown = isPanelOpen
                    if (!panelWasOpenAtTouchDown) ensurePanelAdded()
                    startPanelX = panelParams?.x ?: -panelWidthPx
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = event.rawX - startTouchX
                    val dy = event.rawY - startTouchY
                    val currentAxis = when {
                        verticalDrag -> 1
                        horizontalDrag -> 2
                        else -> 0
                    }
                    val nextAxis = RustBridge.nativeClassifyEdgeGesture(dx, dy, currentAxis)
                    verticalDrag = nextAxis == 1
                    horizontalDrag = nextAxis == 2
                    if (verticalDrag) {
                        // Rust calculates the bounded tab position; Android applies the window update.
                        tabParams?.let {
                            it.y = RustBridge.nativeClampEdgeTabY(startTabY, dy, screenHeightPx, tabHeightPx)
                            tabView?.let { tv -> updateOverlayLayoutSafely(tv, it) }
                        }
                    } else if (horizontalDrag) {
                        // Rust computes the constrained panel offset; Android updates the overlay window.
                        panelParams?.let {
                            it.x = RustBridge.nativeEdgePanelDragX(startPanelX, dx, panelWidthPx)
                            panelView?.let { pv -> updateOverlayLayoutSafely(pv, it) }
                        }
                    }
                    true
                }
                MotionEvent.ACTION_UP -> {
                    finishTouchGesture(
                        event.rawX - startTouchX,
                        event.rawY - startTouchY,
                        cancelled = false
                    )
                    true
                }
                MotionEvent.ACTION_CANCEL -> {
                    finishTouchGesture(
                        event.rawX - startTouchX,
                        event.rawY - startTouchY,
                        cancelled = true
                    )
                    true
                }
                else -> false
            }
        }

        try {
            windowManager.addView(view, params)
        } catch (e: Exception) {
            tabView = null
            tabParams = null
        }
    }

    private fun ensurePanelAdded(): Boolean {
        val existingPanel = panelView
        if (existingPanel?.isAttachedToWindow == true) {
            if (!panelStatsRunning) startPanelStatsPolling(existingPanel)
            return true
        }
        panelAnimator?.cancel()
        panelAnimator = null
        panelView = null
        panelParams = null
        val view = LayoutInflater.from(this).inflate(R.layout.sidebar_panel, null)
        val notificationManager = getSystemService(NotificationManager::class.java)
        val hasDndAccess = try {
            notificationManager.isNotificationPolicyAccessGranted
        } catch (_: Exception) {
            false
        }
        val currentFilter = if (hasDndAccess) {
            try {
                notificationManager.currentInterruptionFilter
            } catch (_: Exception) {
                NotificationManager.INTERRUPTION_FILTER_UNKNOWN
            }
        } else {
            NotificationManager.INTERRUPTION_FILTER_UNKNOWN
        }
        val initialDndOn = hasDndAccess && RustBridge.nativeDndFilterEnabled(currentFilter)
        setOverlayFlag(OverlayUiAction.SET_DND, initialDndOn)
        renderDndState(view.findViewById(R.id.dnd_state), initialDndOn)
        panelView = view

        val params = WindowManager.LayoutParams(
            panelWidthPx,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            x = -panelWidthPx
            y = 200
        }
        panelParams = params

        view.findViewById<View>(R.id.btn_close_panel).setOnClickListener { snapPanelClosed() }
        view.findViewById<View>(R.id.row_dnd).setOnClickListener { toggleDnd(view) }
        view.findViewById<View>(R.id.btn_balanced).setOnClickListener {
            applyProfile(PerfProfileManager.Profile.BALANCED, view)
        }
        view.findViewById<View>(R.id.btn_perf).setOnClickListener {
            applyProfile(PerfProfileManager.Profile.PERFORMANCE, view)
        }
        view.findViewById<View>(R.id.btn_battery).setOnClickListener {
            applyProfile(PerfProfileManager.Profile.BATTERY_SAVER, view)
        }

        setupToggleRow(
            view.findViewById(R.id.row_touchlock),
            view.findViewById(R.id.touchlock_state),
            OverlayUiAction.SET_TOUCH_LOCK,
            OverlayUiFlag.TOUCH_LOCK
        ) { enabled ->
            SettingsStore.setTouchLockEnabled(this, enabled)
            if (enabled) showTouchLock() else hideTouchLock()
        }

        setupToggleRow(
            view.findViewById(R.id.row_callblock),
            view.findViewById(R.id.callblock_state),
            OverlayUiAction.SET_CALL_BLOCK,
            OverlayUiFlag.CALL_BLOCK
        ) { enabled ->
            SettingsStore.setCallBlockEnabled(this, enabled)
        }

        setupToggleRow(
            view.findViewById(R.id.row_wifi),
            view.findViewById(R.id.wifi_state),
            OverlayUiAction.SET_WIFI_OPTIMIZATION,
            OverlayUiFlag.WIFI_OPTIMIZATION
        ) { enabled ->
            SettingsStore.setWifiOptimizeEnabled(this, enabled)
            if (enabled) enableWifiOptimization() else disableWifiOptimization()
        }

        val clearRamTile = view.findViewById<View>(R.id.row_clear_ram)
        val clearRamState = view.findViewById<TextView>(R.id.clear_ram_state)
        clearRamTile.setOnClickListener {
            clearRamState.text = "Đang dọn..."
            thread {
                val count = PerfProfileManager.clearBackgroundApps(this@OverlayBubbleService, packageName, targetPackage)
                Handler(Looper.getMainLooper()).post {
                    if (panelView !== view || !view.isAttachedToWindow) return@post
                    if (count >= 0) {
                        playTilePunch(clearRamTile)
                        clearRamState.text = "Đã dọn $count app"
                    } else {
                        playTileShake(clearRamTile)
                        clearRamState.text = "Lỗi — cần root"
                    }
                }
            }
        }

        val screenOffTile = view.findViewById<View>(R.id.row_screen_off)
        val screenOffState = view.findViewById<TextView>(R.id.screen_off_state)
        screenOffTile.setOnClickListener {
            screenOffState.text = "Đang tắt..."
            thread {
                // Giữ CPU chạy TRƯỚC khi tắt màn hình, không thì game/auto-click bị hệ
                // thống cho ngủ theo màn hình luôn — mất hết tác dụng.
                val wakeLockReady = acquireScreenOffWakeLock()
                val ok = wakeLockReady && PerfProfileManager.turnScreenOff()
                Handler(Looper.getMainLooper()).post {
                    if (panelView !== view || !view.isAttachedToWindow) {
                        if (!ok) releaseScreenOffWakeLock()
                        return@post
                    }
                    if (ok) {
                        playTilePunch(screenOffTile)
                        screenOffState.text = "Bấm nguồn để mở lại"
                        snapPanelClosed()
                    } else {
                        releaseScreenOffWakeLock()
                        playTileShake(screenOffTile)
                        screenOffState.text = "Lỗi — cần root"
                    }
                }
            }
        }

        // Áp dụng lại trạng thái tiện ích đã lưu mỗi lần panel/overlay được tạo lại
        if (SettingsStore.isTouchLockEnabled(this)) showTouchLock()
        if (SettingsStore.isWifiOptimizeEnabled(this)) enableWifiOptimization()

        updateProfileHighlight(view)
        populateMultitaskRow(view)
        try {
            windowManager.addView(view, params)
        } catch (e: Exception) {
            panelView = null
            panelParams = null
            return false
        }
        startPanelStatsPolling(view)
        return true
    }

    private fun togglePanel() {
        if (isPanelOpen) snapPanelClosed() else snapPanelOpen()
    }

    private fun snapPanelOpen() {
        if (isPanelOpen && !isPanelTransitioning) return
        if (!ensurePanelAdded()) {
            setOverlayState(OverlayUiAction.COMPLETE_PANEL_CLOSE, 0)
            return
        }
        setOverlayState(OverlayUiAction.BEGIN_PANEL_OPEN, 0)
        animatePanelX(0) {
            setOverlayState(OverlayUiAction.COMPLETE_PANEL_OPEN, 0)
        }
    }

    private fun snapPanelClosed() {
        val pv = panelView
        if (pv == null || !pv.isAttachedToWindow) {
            panelView = null
            panelParams = null
            stopPanelStatsPolling()
            setOverlayState(OverlayUiAction.COMPLETE_PANEL_CLOSE, 0)
            return
        }
        setOverlayState(OverlayUiAction.BEGIN_PANEL_CLOSE, 0)
        stopPanelStatsPolling()
        animatePanelX(-panelWidthPx) {
            setOverlayState(OverlayUiAction.COMPLETE_PANEL_CLOSE, 0)
            try { windowManager.removeView(pv) } catch (e: Exception) { }
            if (panelView === pv) {
                panelView = null
                panelParams = null
            }
        }
    }

    private fun animatePanelX(targetX: Int, onDone: () -> Unit) {
        val params = panelParams
        val pv = panelView?.takeIf { it.isAttachedToWindow }
        if (params == null || pv == null) {
            setOverlayState(OverlayUiAction.COMPLETE_PANEL_CLOSE, 0)
            return
        }

        // A new requested direction supersedes the previous animation. Clear the
        // reference before cancel so a cancelled animator cannot commit stale state.
        val previous = panelAnimator
        panelAnimator = null
        previous?.cancel()

        val startX = params.x
        val animator = ValueAnimator.ofInt(startX, targetX)
        panelAnimator = animator
        animator.duration = 220
        animator.addUpdateListener {
            val x = it.animatedValue as Int
            params.x = x
            if (!updateOverlayLayoutSafely(pv, params)) {
                // The panel was detached or the window token became invalid.
                // updateOverlayLayoutSafely already resets the state and animator reference.
                return@addUpdateListener
            }
            // Thanh vuốt KHÔNG di chuyển theo panel nữa — nó đứng yên tại vị trí nghỉ
            // (resetTabToEdge) trong suốt lúc mở/đóng, tránh bị "thụt" về sát mép.
        }
        animator.addListener(object : android.animation.AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: android.animation.Animator) {
                if (panelAnimator === animator) {
                    panelAnimator = null
                    onDone()
                }
            }
        })
        animator.start()
    }

    private fun renderDndState(stateLabel: TextView, enabled: Boolean) {
        stateLabel.text = if (enabled) "Bật" else "Tắt"
        stateLabel.setTextColor(
            if (enabled) resources.getColor(R.color.accent_amber, theme)
            else resources.getColor(R.color.text_secondary, theme)
        )
    }

    private fun toggleDnd(panel: View) {
        val nm = getSystemService(NotificationManager::class.java)
        val stateLabel = panel.findViewById<TextView>(R.id.dnd_state)
        if (!nm.isNotificationPolicyAccessGranted) {
            Toast.makeText(this, "Hãy cấp quyền Không làm phiền cho Q-space", Toast.LENGTH_SHORT).show()
            try {
                startActivity(
                    Intent(android.provider.Settings.ACTION_NOTIFICATION_POLICY_ACCESS_SETTINGS)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
            } catch (_: Exception) {
                Toast.makeText(this, "Không mở được trang cấp quyền Không làm phiền", Toast.LENGTH_LONG).show()
            }
            return
        }
        val newFilter = try {
            RustBridge.nativeNextDndFilter(nm.currentInterruptionFilter)
        } catch (_: Exception) {
            Toast.makeText(this, "Không đọc được trạng thái Không làm phiền", Toast.LENGTH_SHORT).show()
            return
        }
        try {
            nm.setInterruptionFilter(newFilter)
        } catch (_: SecurityException) {
            Toast.makeText(this, "Không thể đổi trạng thái Không làm phiền", Toast.LENGTH_SHORT).show()
            return
        }
        val isOn = RustBridge.nativeDndFilterEnabled(newFilter)
        setOverlayFlag(OverlayUiAction.SET_DND, isOn)
        renderDndState(stateLabel, isOn)
    }

    /** Chạy ghi sysfs ở thread nền (tránh treo UI), rồi phản hồi thật lên panel + Toast. */
    private fun applyProfile(profile: PerfProfileManager.Profile, panel: View) {
        val feedback = panel.findViewById<TextView>(R.id.feedback_text)
        val tappedTile = when (profile) {
            PerfProfileManager.Profile.BALANCED -> panel.findViewById<View>(R.id.btn_balanced)
            PerfProfileManager.Profile.PERFORMANCE -> panel.findViewById<View>(R.id.btn_perf)
            PerfProfileManager.Profile.BATTERY_SAVER -> panel.findViewById<View>(R.id.btn_battery)
        }
        feedback.alpha = 1f
        feedback.text = "Đang áp dụng..."
        thread {
            val failedNodes = PerfProfileManager.applyGameProfile(profile)
            Handler(Looper.getMainLooper()).post {
                if (panelView !== panel || !panel.isAttachedToWindow) return@post
                if (failedNodes.isEmpty()) {
                    updateProfileHighlight(panel)
                    playTilePunch(tappedTile)
                    feedback.text = "✓ Đã áp dụng lúc " + timeNow()
                    fadeInFeedback(feedback)
                } else {
                    playTileShake(tappedTile)
                    feedback.text = "✕ Không áp dụng được: " + failedNodes.joinToString(", ")
                    fadeInFeedback(feedback)
                }
            }
        }
    }

    /** Ô vừa chọn "nảy" lên nhẹ kèm loé sáng — phản hồi trực quan thay cho Toast chữ. */
    private fun playTilePunch(tile: View) {
        val scaleX = ObjectAnimator.ofFloat(tile, "scaleX", 1f, 1.14f, 1f)
        val scaleY = ObjectAnimator.ofFloat(tile, "scaleY", 1f, 1.14f, 1f)
        android.animation.AnimatorSet().apply {
            playTogether(scaleX, scaleY)
            duration = 320
            interpolator = android.view.animation.OvershootInterpolator(2.2f)
            start()
        }
    }

    /** Ghi sysfs thất bại: ô rung ngang báo lỗi trực quan. */
    private fun playTileShake(tile: View) {
        val shake = ObjectAnimator.ofFloat(tile, "translationX", 0f, -10f, 10f, -8f, 8f, -4f, 4f, 0f)
        shake.duration = 380
        shake.start()
    }

    private fun fadeInFeedback(feedback: TextView) {
        feedback.alpha = 0f
        feedback.animate().alpha(1f).setDuration(220).start()
    }

    private fun updateProfileHighlight(panel: View) {
        val tileBalanced = panel.findViewById<View>(R.id.btn_balanced)
        val tilePerf = panel.findViewById<View>(R.id.btn_perf)
        val tileBattery = panel.findViewById<View>(R.id.btn_battery)
        val checkBalanced = panel.findViewById<TextView>(R.id.check_balanced)
        val checkPerf = panel.findViewById<TextView>(R.id.check_perf)
        val checkBattery = panel.findViewById<TextView>(R.id.check_battery)

        checkBalanced.text = if (currentProfile == PerfProfileManager.Profile.BALANCED) "✓" else ""
        checkPerf.text = if (currentProfile == PerfProfileManager.Profile.PERFORMANCE) "✓" else ""
        checkBattery.text = if (currentProfile == PerfProfileManager.Profile.BATTERY_SAVER) "✓" else ""

        tileBalanced.setBackgroundResource(
            if (currentProfile == PerfProfileManager.Profile.BALANCED) R.drawable.tile_bg_active else R.drawable.tile_bg_inactive
        )
        tilePerf.setBackgroundResource(
            if (currentProfile == PerfProfileManager.Profile.PERFORMANCE) R.drawable.tile_bg_active else R.drawable.tile_bg_inactive
        )
        tileBattery.setBackgroundResource(
            if (currentProfile == PerfProfileManager.Profile.BATTERY_SAVER) R.drawable.tile_bg_active else R.drawable.tile_bg_inactive
        )
    }

    private fun profileLabel(profile: PerfProfileManager.Profile): String = when (profile) {
        PerfProfileManager.Profile.PERFORMANCE -> "Hiệu năng cao"
        PerfProfileManager.Profile.BATTERY_SAVER -> "Tiết kiệm pin"
        PerfProfileManager.Profile.BALANCED -> "Cân bằng"
    }

    private fun timeNow(): String {
        val cal = java.util.Calendar.getInstance()
        return String.format("%02d:%02d", cal.get(java.util.Calendar.HOUR_OF_DAY), cal.get(java.util.Calendar.MINUTE))
    }

    private fun setupToggleRow(
        row: View,
        stateLabel: TextView,
        action: Int,
        flag: Int,
        onToggle: (Boolean) -> Unit
    ) {
        fun render(enabled: Boolean) {
            stateLabel.text = if (enabled) "Bật" else "Tắt"
            stateLabel.setTextColor(
                if (enabled) resources.getColor(R.color.accent_amber, theme)
                else resources.getColor(R.color.text_secondary, theme)
            )
            row.setBackgroundResource(
                if (enabled) R.drawable.tile_bg_active else R.drawable.tile_bg_inactive
            )
        }

        // The Rust reducer owns the toggle state; this view only renders its snapshot.
        render(RustBridge.nativeOverlayFlag(overlayState, flag))
        row.setOnClickListener {
            overlayState = RustBridge.nativeToggleOverlayState(overlayState, action)
            val enabled = RustBridge.nativeOverlayFlag(overlayState, flag)
            render(enabled)
            onToggle(enabled)
        }
    }

    /** Cập nhật giờ/pin/CPU% mỗi 1.5 giây khi panel đang mở. */
    private fun startPanelStatsPolling(panel: View) {
        panelStatsRunning = true
        panelStatsHandler = Handler(Looper.getMainLooper())
        val cpuText = panel.findViewById<TextView>(R.id.cpu_usage_text)
        val gpuText = panel.findViewById<TextView>(R.id.gpu_usage_text)
        val ramText = panel.findViewById<TextView>(R.id.ram_free_text)
        val timeText = panel.findViewById<TextView>(R.id.header_time)
        val batteryText = panel.findViewById<TextView>(R.id.header_battery)

        val runnable = object : Runnable {
            override fun run() {
                if (!panelStatsRunning) return

                val cal = java.util.Calendar.getInstance()
                timeText.text = String.format(
                    "%02d:%02d", cal.get(java.util.Calendar.HOUR_OF_DAY), cal.get(java.util.Calendar.MINUTE)
                )
                try {
                    val bm = getSystemService(Context.BATTERY_SERVICE) as android.os.BatteryManager
                    val level = bm.getIntProperty(android.os.BatteryManager.BATTERY_PROPERTY_CAPACITY)
                    batteryText.text = "$level%"
                } catch (e: Exception) { }

                // RAM còn trống — đọc trực tiếp qua ActivityManager, không cần root, không
                // cần chạy nền vì đây là 1 lệnh hệ thống nhẹ (không phải đọc file /proc chậm).
                try {
                    val am = getSystemService(Context.ACTIVITY_SERVICE) as android.app.ActivityManager
                    val memInfo = android.app.ActivityManager.MemoryInfo()
                    am.getMemoryInfo(memInfo)
                    val freeGb = memInfo.availMem / 1024.0 / 1024.0 / 1024.0
                    ramText.text = String.format("%.1fGB", freeGb)
                } catch (e: Exception) {
                    ramText.text = "--"
                }

                if (panelStatsReadInFlight.compareAndSet(false, true)) {
                    thread {
                        try {
                            val cpuPercent = PerfProfileManager.readCpuUsagePercent()
                            val gpuPercent = PerfProfileManager.readGpuUsagePercent()
                            Handler(Looper.getMainLooper()).post {
                                if (panelStatsRunning) {
                                    cpuText.text = if (cpuPercent >= 0) "$cpuPercent%" else "--%"
                                    gpuText.text = if (gpuPercent >= 0) "$gpuPercent%" else "--%"
                                }
                            }
                        } finally {
                            panelStatsReadInFlight.set(false)
                        }
                    }
                }
                panelStatsHandler?.postDelayed(this, 1500)
            }
        }
        panelStatsHandler?.post(runnable)
    }

    private fun stopPanelStatsPolling() {
        panelStatsRunning = false
        panelStatsHandler?.removeCallbacksAndMessages(null)
        panelStatsHandler = null
    }

    /** Đọc % sử dụng CPU tổng thật qua /proc/stat — lấy 2 lần đọc cách nhau 200ms rồi tính
     *  delta (busy-time / total-time), đúng cách Linux/top tính %CPU thật, không phải số giả. */
    private fun showTouchLock() {
        if (touchLockTopLeft?.isAttachedToWindow == true &&
            touchLockTopRight?.isAttachedToWindow == true
        ) return
        hideTouchLock()
        val size = (90 * resources.displayMetrics.density + 0.5f).toInt()
        val blockingListener = View.OnTouchListener { _, _ -> true } // hấp thụ chạm, không làm gì

        val left = View(this).apply {
            setBackgroundColor(0x22FFB35C)
            setOnTouchListener(blockingListener)
        }
        val leftParams = WindowManager.LayoutParams(
            size, size,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply { gravity = Gravity.TOP or Gravity.START; x = 0; y = 0 }

        val right = View(this).apply {
            setBackgroundColor(0x22FFB35C)
            setOnTouchListener(blockingListener)
        }
        val rightParams = WindowManager.LayoutParams(
            size, size,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply { gravity = Gravity.TOP or Gravity.END; x = 0; y = 0 }

        var leftAttached = false
        try {
            windowManager.addView(left, leftParams)
            leftAttached = true
            windowManager.addView(right, rightParams)
            touchLockTopLeft = left
            touchLockTopRight = right
        } catch (_: Exception) {
            if (leftAttached) {
                try { windowManager.removeView(left) } catch (_: Exception) { }
            }
            try { windowManager.removeView(right) } catch (_: Exception) { }
            touchLockTopLeft = null
            touchLockTopRight = null
            Toast.makeText(this, "Không thể bật khóa cảm ứng trên ROM này", Toast.LENGTH_LONG).show()
        }
    }

    private fun hideTouchLock() {
        touchLockTopLeft?.let { try { windowManager.removeView(it) } catch (e: Exception) { } }
        touchLockTopRight?.let { try { windowManager.removeView(it) } catch (e: Exception) { } }
        touchLockTopLeft = null
        touchLockTopRight = null
    }

    /** Giữ WiFi radio ở chế độ độ trễ thấp (API chính thức Android dành cho game/VoIP),
     *  tránh việc chip WiFi tự vào chế độ tiết kiệm điện gây tăng ping/giật khi chơi online. */
    /** Dãy icon đa nhiệm nhanh trong panel — bấm để thử mở app dạng cửa sổ nhỏ nổi (freeform),
     *  máy/ROM không hỗ trợ freeform sẽ tự mở toàn màn hình như bình thường. */
    /** Dock nổi cột icon tròn dọc theo cạnh trái màn hình, kiểu Edge Panel — tách riêng khỏi
     *  panel, luôn hiện (kể cả khi đã đóng panel) khi tính năng Đa nhiệm đang bật. */
    /** Dãy icon đa nhiệm ngang NẰM TRONG panel — hiện/ẩn cùng lúc panel mở/đóng, không phải
     *  cửa sổ nổi riêng. Luôn có dấu "+" ở cuối để thêm app ngay cả khi đã có app khác. */
    private fun populateMultitaskRow(panel: View) {
        val container = panel.findViewById<android.widget.LinearLayout>(R.id.multitask_dock_container)
        container.removeAllViews()
        val pm = packageManager

        val quickApps = RustBridge.nativeSortPackageNames(SettingsStore.getQuickApps(this).toTypedArray())
        for (pkg in quickApps) {
            val iconView = LayoutInflater.from(this).inflate(R.layout.item_multitask_dock_icon, container, false)
            val icon = iconView.findViewById<android.widget.ImageView>(R.id.dock_app_icon)
            try {
                icon.setImageDrawable(pm.getApplicationIcon(pkg))
            } catch (e: Exception) { }
            icon.setOnClickListener {
                playTilePunch(iconView)
                launchQuickApp(pkg)
            }
            container.addView(iconView)
        }

        // Dấu "+" luôn có mặt ở cuối dòng — cho phép thêm app đa nhiệm ngay khi đang chơi,
        // không cần thoát ra màn hình chính Qspace.
        val addView = LayoutInflater.from(this).inflate(R.layout.item_multitask_dock_icon, container, false)
        val addIcon = addView.findViewById<android.widget.ImageView>(R.id.dock_app_icon)
        addIcon.setImageResource(android.R.drawable.ic_input_add)
        addIcon.setColorFilter(android.graphics.Color.parseColor("#0B0E1A"))
        addView.setOnClickListener {
            playTilePunch(addView)
            openAddQuickAppFlow()
        }
        container.addView(addView)
    }

    /** Mở màn hình chính Qspace thẳng tới bước chọn app để thêm vào đa nhiệm — vì hộp thoại chọn
     *  app cần cửa sổ Activity thật, không thể mở an toàn trực tiếp từ Service. */
    private fun openAddQuickAppFlow() {
        val intent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT
            putExtra("open_add_quick_app", true)
        }
        try {
            startActivity(intent)
        } catch (_: Exception) {
            Toast.makeText(this, "Không thể mở bộ chọn ứng dụng lúc này", Toast.LENGTH_SHORT).show()
        }
    }

    private fun launchQuickApp(pkg: String) {
        val launchIntent = packageManager.getLaunchIntentForPackage(pkg) ?: return
        try {
            val dm = DisplayMetrics()
            windowManager.defaultDisplay.getMetrics(dm)
            val boundsValues = RustBridge.nativeQuickAppLaunchBounds(dm.widthPixels, dm.heightPixels)
            if (boundsValues.size != 4) throw IllegalStateException("Invalid quick-app launch bounds")
            val bounds = android.graphics.Rect(
                boundsValues[0], boundsValues[1], boundsValues[2], boundsValues[3]
            )
            val options = android.app.ActivityOptions.makeBasic()
            options.launchBounds = bounds
            launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            startActivity(launchIntent, options.toBundle())
        } catch (_: Exception) {
            try {
                launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                startActivity(launchIntent)
            } catch (_: Exception) {
                Toast.makeText(this, "Không thể mở ứng dụng này ở chế độ đa nhiệm", Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun enableWifiOptimization() {
        if (wifiLock != null) return
        val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as android.net.wifi.WifiManager

        var lastError = ""
        fun tryAcquire(mode: Int): Boolean {
            return try {
                val lock = wm.createWifiLock(mode, "qspace:wifi_optimize")
                lock.setReferenceCounted(false)
                lock.acquire()
                wifiLock = lock
                true
            } catch (e: Exception) {
                lastError = "${e.javaClass.simpleName} - ${e.message}"
                false
            }
        }

        val preferredMode = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.Q) {
            android.net.wifi.WifiManager.WIFI_MODE_FULL_LOW_LATENCY
        } else {
            android.net.wifi.WifiManager.WIFI_MODE_FULL_HIGH_PERF
        }

        if (tryAcquire(preferredMode)) return

        // Máy/ROM từ chối chế độ low-latency — thử lại bằng chế độ cũ hơn, tương thích rộng hơn
        if (preferredMode != android.net.wifi.WifiManager.WIFI_MODE_FULL_HIGH_PERF &&
            tryAcquire(android.net.wifi.WifiManager.WIFI_MODE_FULL_HIGH_PERF)
        ) {
            Toast.makeText(this, "Dùng chế độ WiFi tương thích (máy không hỗ trợ low-latency)", Toast.LENGTH_LONG).show()
            return
        }

        Toast.makeText(this, "WiFi lỗi: $lastError", Toast.LENGTH_LONG).show()
    }

    private fun disableWifiOptimization() {
        wifiLock?.let { if (it.isHeld) it.release() }
        wifiLock = null
    }

    /**
     * Giữ CPU chạy (PARTIAL_WAKE_LOCK — không giữ màn hình sáng, đúng ý cần) trước khi
     * tắt màn hình thật qua root, để game/auto-click vẫn tiếp tục xử lý ở chế độ nền
     * dù màn hình đã tắt. Tự đăng ký lắng nghe ACTION_SCREEN_ON để nhả wake lock ngay
     * khi người dùng bấm nguồn mở màn hình lại — tránh giữ mãi làm hao pin ngược.
     */
    @Synchronized
    private fun acquireScreenOffWakeLock(): Boolean {
        if (screenOffWakeLock?.isHeld == true) return true
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        val lock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Qspace:ScreenOffPlay")
        lock.setReferenceCounted(false)

        try {
            lock.acquire(WAKE_LOCK_TIMEOUT_MS)
            if (screenOnReceiver == null) {
                val receiver = object : BroadcastReceiver() {
                    override fun onReceive(context: Context?, intent: Intent?) {
                        if (intent?.action == Intent.ACTION_SCREEN_ON) releaseScreenOffWakeLock()
                    }
                }
                if (android.os.Build.VERSION.SDK_INT >= 33) {
                    registerReceiver(receiver, IntentFilter(Intent.ACTION_SCREEN_ON), Context.RECEIVER_NOT_EXPORTED)
                } else {
                    @Suppress("DEPRECATION")
                    registerReceiver(receiver, IntentFilter(Intent.ACTION_SCREEN_ON))
                }
                screenOnReceiver = receiver
            }
            screenOffWakeLock = lock
            wakeLockTimeoutHandler.removeCallbacks(wakeLockTimeoutRunnable)
            wakeLockTimeoutHandler.postDelayed(wakeLockTimeoutRunnable, WAKE_LOCK_TIMEOUT_MS)
            true
        } catch (_: Exception) {
            if (lock.isHeld) lock.release()
            Toast.makeText(this, "Không thể giữ CPU khi tắt màn hình", Toast.LENGTH_LONG).show()
            false
        }
    }

    @Synchronized
    private fun releaseScreenOffWakeLock() {
        wakeLockTimeoutHandler.removeCallbacks(wakeLockTimeoutRunnable)
        screenOffWakeLock?.let { if (it.isHeld) it.release() }
        screenOffWakeLock = null
        screenOnReceiver?.let {
            try { unregisterReceiver(it) } catch (_: Exception) { }
        }
        screenOnReceiver = null
    }

    override fun onDestroy() {
        watcherHeartbeatHandler.removeCallbacks(watcherLeaseRunnable)
        wakeLockTimeoutHandler.removeCallbacks(wakeLockTimeoutRunnable)
        lastWatcherHeartbeatAtMs = 0L
        overlayInitialized = false
        stopPanelStatsPolling()
        val activeAnimator = panelAnimator
        panelAnimator = null
        activeAnimator?.cancel()
        hideTouchLock()
        disableWifiOptimization()
        releaseScreenOffWakeLock()
        tabView?.let { try { windowManager.removeView(it) } catch (e: Exception) { } }
        panelView?.let { try { windowManager.removeView(it) } catch (e: Exception) { } }
        tabView = null
        panelView = null
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
    companion object {
        // Watcher refreshes the active overlay every 5 seconds; 20 seconds allows
        // ordinary scheduling delays while ensuring an orphan cannot stay on screen.
        private const val WATCHER_HEARTBEAT_TIMEOUT_MS = 20_000L
        private const val WAKE_LOCK_TIMEOUT_MS = 10 * 60 * 1000L
    }
}
