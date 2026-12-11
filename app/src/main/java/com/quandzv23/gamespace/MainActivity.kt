package com.quandzv23.gamespace

import android.animation.AnimatorSet
import android.animation.ObjectAnimator
import android.app.AppOpsManager
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.provider.Settings
import android.view.animation.DecelerateInterpolator
import android.widget.ImageView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.widget.SwitchCompat
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.PlayerView
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import kotlin.concurrent.thread
import java.util.concurrent.atomic.AtomicBoolean

class MainActivity : AppCompatActivity() {

    private lateinit var adapter: GameAdapter
    private val topStatsReadInFlight = AtomicBoolean(false)
    // 1 = waiting for Usage Access settings, 2 = waiting for overlay settings.
    private var pendingPermissionStep = 0
    private val selectedGame: String?
        get() = RustBridge.nativeGetSelectedGame()
    private var introPlayer: ExoPlayer? = null
    private val introHandler = Handler(Looper.getMainLooper())
    private var introRevealRunnable: Runnable? = null
    // View của dialog "Cài đặt" đang mở (null nếu đang đóng) — các hàm xử lý video/root/
    // đa nhiệm cần tìm view CON BÊN TRONG dialog này thay vì tìm trên Activity gốc, vì
    // những view đó (nút đổi video, trạng thái root...) giờ chỉ tồn tại trong dialog.
    private var settingsMenuView: android.view.View? = null

    // Chọn video mở app bằng Photo Picker gốc của Android (lưới thumbnail đẹp, không
    // cần xin quyền đọc bộ nhớ) thay vì trình duyệt file cũ. Vẫn xin persistable
    // permission như trước để phát lại được video ở những lần mở app sau, kể cả sau
    // khi khởi động lại máy — Photo Picker hỗ trợ y hệt cơ chế này.
    private val pickIntroVideoLauncher =
        registerForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
            if (uri == null) return@registerForActivityResult
            try {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION
                )
            } catch (e: SecurityException) {
                // Một số provider không hỗ trợ persistable permission — vẫn lưu URI,
                // video có thể không phát lại được sau khi khởi động lại máy.
            }
            if (!RustBridge.nativeSelectIntroVideo(this, uri.toString())) {
                Toast.makeText(this, "Không lưu được video mở app", Toast.LENGTH_SHORT).show()
                return@registerForActivityResult
            }
            val menuView = settingsMenuView
            val rotateBtn = menuView?.findViewById<TextView>(R.id.btn_rotate_intro_video)
            rotateBtn?.text = "Xoay video này: 0°"
            syncIntroVideoCard(menuView)
            if (menuView != null && rotateBtn != null) {
                refreshVideoThumbRow(menuView.findViewById(R.id.video_thumb_row), rotateBtn)
            }
            Toast.makeText(this, "Đã đổi video mở app", Toast.LENGTH_SHORT).show()
        }

    private val statsHandler = Handler(Looper.getMainLooper())
    private var statsRunning = false
    private val statsRunnable = object : Runnable {
        override fun run() {
            refreshTopStats()
            if (statsRunning) statsHandler.postDelayed(this, 2000)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)
        // Preserve the previous Activity lifecycle semantics: selection starts empty.
        RustBridge.nativeSetSelectedGame(null)

        if (RustBridge.nativeConsumeIntroPlayback(this)) {
            playEntranceAnimation()
        } else {
            // Rust has already consumed the one-shot intro for this app session.
            findViewById<android.view.View>(R.id.open_anim_overlay).visibility = android.view.View.GONE
        }
        ensurePermissions()

        val listView = findViewById<RecyclerView>(R.id.game_list)
        listView.layoutManager = LinearLayoutManager(this)
        val games = sortedGamePackages()
        adapter = GameAdapter(
            this, packageManager, games,
            onRemove = { pkg -> removeGame(pkg) },
            onSelect = { pkg -> selectGame(pkg) }
        )
        listView.adapter = adapter
        val initialSelection = resolveLaunchableGame(null, games)
        if (initialSelection != null) renderSelectedGame(initialSelection) else renderNoGameSelection()

        findViewById<TextView>(R.id.btn_add_game).setOnClickListener {
            showGameManagerDialog()
        }

        findViewById<TextView>(R.id.btn_start_game).setOnClickListener {
            val pkg = selectedGame
            if (pkg == null) {
                Toast.makeText(this, "Chưa chọn game nào", Toast.LENGTH_SHORT).show()
            } else {
                val launchIntent = packageManager.getLaunchIntentForPackage(pkg)
                if (launchIntent != null) startActivity(launchIntent)
                else Toast.makeText(this, "Không mở được app này", Toast.LENGTH_SHORT).show()
            }
        }

        findViewById<TextView>(R.id.btn_game_resolution).setOnClickListener {
            val pkg = selectedGame
            if (pkg == null) Toast.makeText(this, "Hãy chọn game trước", Toast.LENGTH_SHORT).show()
            else showGameResolutionDialog(pkg)
        }

        findViewById<TextView>(R.id.btn_open_settings_menu).setOnClickListener {
            showSettingsMenu(openQuickAppPickerAfter = false)
        }

        // Được mở từ shortcut/widget bên ngoài để thêm nhanh 1 app đa nhiệm -> mở luôn
        // menu cài đặt (nơi giờ chứa mục Đa nhiệm nhanh) rồi bật sẵn bộ chọn app.
        handleQuickAppPickerIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleQuickAppPickerIntent(intent)
    }

    private fun handleQuickAppPickerIntent(intent: Intent?) {
        if (intent?.getBooleanExtra("open_add_quick_app", false) == true) {
            intent.removeExtra("open_add_quick_app")
            showSettingsMenu(openQuickAppPickerAfter = true)
        }
    }

    override fun onResume() {
        super.onResume()
        when (pendingPermissionStep) {
            1 -> {
                pendingPermissionStep = 0
                if (hasUsageAccess()) ensurePermissions()
            }
            2 -> {
                pendingPermissionStep = 0
                // Finish the permission flow after returning from overlay settings:
                // this requests optional phone permissions only after the required
                // Usage Access and overlay access have both been granted.
                if (hasUsageAccess() && Settings.canDrawOverlays(this)) ensurePermissions()
            }
        }
        ensureGameWatcherRunning()
        statsRunning = true
        statsHandler.post(statsRunnable)
    }

    /** Start foreground recognition automatically; the switch remains an explicit opt-out. */
    private fun ensureGameWatcherRunning() {
        if (!SettingsStore.isServiceEnabled(this)) return
        if (!hasUsageAccess() || !Settings.canDrawOverlays(this)) return
        try {
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                startForegroundService(Intent(this, GameWatcherService::class.java))
            } else {
                startService(Intent(this, GameWatcherService::class.java))
            }
        } catch (_: Exception) {
            Toast.makeText(this, "Không thể khởi động nhận diện game. Kiểm tra quyền nền của Q-space.", Toast.LENGTH_LONG).show()
        }
    }

    /**
     * Menu "Cài đặt" gộp mọi tính năng ngoài phần chọn/chơi game (theo dõi nền, video
     * mở app, trạng thái root, đa nhiệm nhanh) — mở qua nút ⋮ ở góc trên, để màn hình
     * chính chỉ còn thuần danh sách game + khung showcase.
     */
    private fun showSettingsMenu(openQuickAppPickerAfter: Boolean) {
        val menuView = layoutInflater.inflate(R.layout.settings_menu, null)
        settingsMenuView = menuView

        val dialog = androidx.appcompat.app.AlertDialog.Builder(this)
            .setView(menuView)
            .setOnDismissListener { settingsMenuView = null }
            .create()
        dialog.window?.setBackgroundDrawableResource(android.R.color.transparent)

        // Theo dõi nền
        val switch = menuView.findViewById<SwitchCompat>(R.id.switch_service)
        switch.isChecked = SettingsStore.isServiceEnabled(this)
        switch.setOnCheckedChangeListener { _, isChecked ->
            SettingsStore.setServiceEnabled(this, isChecked)
            if (isChecked) {
                if (!hasUsageAccess() || !Settings.canDrawOverlays(this)) {
                    Toast.makeText(this, "Cần cấp Usage Access và quyền hiển thị trên ứng dụng khác để tự nhận game.", Toast.LENGTH_LONG).show()
                    ensurePermissions()
                } else {
                    ensureGameWatcherRunning()
                    Toast.makeText(this, "Q-space sẽ tự nhận game đã thêm và ẩn thanh khi thoát game.", Toast.LENGTH_SHORT).show()
                }
            } else {
                stopService(Intent(this, GameWatcherService::class.java))
            }
        }

        menuView.findViewById<TextView>(R.id.btn_edge_tab_position).setOnClickListener {
            showEdgeTabPositionDialog()
        }

        // Video mở app
        menuView.findViewById<android.view.View>(R.id.btn_change_intro_video).setOnClickListener {
            pickIntroVideoLauncher.launch(
                PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly)
            )
        }

        val rotateBtn = menuView.findViewById<TextView>(R.id.btn_rotate_intro_video)
        val thumbRow = menuView.findViewById<android.widget.LinearLayout>(R.id.video_thumb_row)
        rotateBtn.text = "Xoay video này: ${SettingsStore.getIntroVideoRotation(this)}°"
        rotateBtn.setOnClickListener {
            // Rust advances the quarter-turn state and updates the selected history entry.
            val next = RustBridge.nativeRotateIntroVideo(this)
            if (next !in 0..270 || next % 90 != 0) {
                Toast.makeText(this, "Không lưu được góc xoay video", Toast.LENGTH_SHORT).show()
                return@setOnClickListener
            }
            rotateBtn.text = "Xoay video này: $next°"
            refreshVideoThumbRow(thumbRow, rotateBtn)
            Toast.makeText(this, "Vuốt app khỏi Recents rồi mở lại để xem thử", Toast.LENGTH_SHORT).show()
        }

        syncIntroVideoCard(menuView)
        refreshVideoThumbRow(thumbRow, rotateBtn)

        // Tỉ lệ khuyến nghị để crop video trước khi thêm — tính TRỰC TIẾP từ kích
        // thước màn hình thật lúc chạy (không hardcode số của riêng máy nào), nên đúng
        // với mọi máy cài app này, không chỉ A21s.
        val dmHint = resources.displayMetrics
        val w = dmHint.widthPixels
        val h = dmHint.heightPixels
        val reducedRatio = RustBridge.nativeReducedAspectRatio(w, h)
        val ratioText = if (reducedRatio.size >= 2 && reducedRatio[0] > 0 && reducedRatio[1] > 0) {
            "${reducedRatio[0]}:${reducedRatio[1]}"
        } else {
            "không xác định"
        }
        menuView.findViewById<TextView>(R.id.intro_video_ratio_hint).text =
            "Tỉ lệ khuyến nghị để không viền/không cắt: ${w}×${h} ($ratioText)"

        // Trạng thái root
        val rootIcon = menuView.findViewById<TextView>(R.id.root_status_icon)
        val rootTitle = menuView.findViewById<TextView>(R.id.root_status_title)
        scanRootAccess(rootIcon, rootTitle)
        menuView.findViewById<TextView>(R.id.root_status_action).setOnClickListener {
            scanRootAccess(rootIcon, rootTitle)
        }

        // Đa nhiệm nhanh
        val quickAppsRow = menuView.findViewById<android.widget.LinearLayout>(R.id.quick_apps_row)
        refreshQuickApps(quickAppsRow)
        menuView.findViewById<TextView>(R.id.btn_add_quick_app).setOnClickListener {
            showInstalledAppsPicker { pkg ->
                SettingsStore.addQuickApp(this, pkg)
                refreshQuickApps(quickAppsRow)
            }
        }

        dialog.show()

        if (openQuickAppPickerAfter) {
            showInstalledAppsPicker { pkg ->
                SettingsStore.addQuickApp(this, pkg)
                refreshQuickApps(quickAppsRow)
            }
        }
    }

    private fun showEdgeTabPositionDialog() {
        fun dp(value: Int): Int =
            (value * resources.displayMetrics.density + 0.5f).toInt()

        val displayMetrics = android.util.DisplayMetrics()
        @Suppress("DEPRECATION")
        windowManager.defaultDisplay.getRealMetrics(displayMetrics)
        val isLandscape = displayMetrics.widthPixels > displayMetrics.heightPixels
        val overlayMetrics = RustBridge.nativeComputeOverlayMetrics(
            displayMetrics.widthPixels,
            displayMetrics.heightPixels,
            displayMetrics.density
        )
        val initial = SettingsStore.getTabPositionPercent(
            this,
            displayMetrics.heightPixels,
            overlayMetrics.getOrElse(1) { 0 }
        )
        val selectedPercent = intArrayOf(initial)

        // The preview is scaled down in landscape so the dialog stays inside the
        // shorter height of the phone while retaining the real screen proportions.
        val previewScreenHeightDp = if (isLandscape) 186 else 244
        val previewScreenWidthDp =
            (previewScreenHeightDp * 136f / 244f + 0.5f).toInt()
        val previewTabHeightDp =
            (previewScreenHeightDp * 56f / 244f + 0.5f).toInt()
        val previewTabWidthDp =
            (previewScreenWidthDp * 20f / 136f + 0.5f).toInt()

        val root = android.widget.LinearLayout(this).apply {
            orientation = if (isLandscape) {
                android.widget.LinearLayout.HORIZONTAL
            } else {
                android.widget.LinearLayout.VERTICAL
            }
            setPadding(dp(12), dp(8), dp(12), dp(8))
        }
        val instruction = TextView(this).apply {
            text = "Kéo thanh màu vàng đến vị trí bạn muốn."
            setTextColor(resources.getColor(R.color.text_primary, theme))
            textSize = 14f
        }
        val positionLabel = TextView(this).apply {
            text = "Vị trí đã lưu"
            setTextColor(resources.getColor(R.color.accent_amber, theme))
            textSize = 12f
            setPadding(0, dp(6), 0, dp(2))
        }
        val hint = TextView(this).apply {
            text = "Bản xem trước màn hình dọc. Vị trí tự co giãn theo chiều cao khi xoay ngang. Trong game, bạn cũng có thể kéo thanh thật lên hoặc xuống."
            setTextColor(resources.getColor(R.color.text_secondary, theme))
            textSize = 11f
            setPadding(0, dp(8), 0, 0)
        }
        val infoColumn = android.widget.LinearLayout(this).apply {
            orientation = android.widget.LinearLayout.VERTICAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            addView(instruction)
            addView(positionLabel)
            addView(hint)
        }

        val previewArea = android.widget.FrameLayout(this).apply {
            clipChildren = false
            clipToPadding = false
        }
        val previewScreen = android.widget.FrameLayout(this).apply {
            background = android.graphics.drawable.GradientDrawable().apply {
                setColor(android.graphics.Color.parseColor("#101526"))
                cornerRadius = dp(18).toFloat()
                setStroke(dp(2), resources.getColor(R.color.accent_amber, theme))
            }
            clipToOutline = true
        }
        previewArea.addView(
            previewScreen,
            android.widget.FrameLayout.LayoutParams(
                dp(previewScreenWidthDp),
                dp(previewScreenHeightDp),
                android.view.Gravity.CENTER
            )
        )

        val screenHeader = TextView(this).apply {
            text = "GAME  •  PREVIEW"
            gravity = android.view.Gravity.CENTER
            textSize = 9f
            setTextColor(android.graphics.Color.parseColor("#AEB8CC"))
            setBackgroundColor(android.graphics.Color.parseColor("#1B2438"))
        }
        previewScreen.addView(
            screenHeader,
            android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                dp(30),
                android.view.Gravity.TOP
            )
        )
        val screenContent = TextView(this).apply {
            text = "MÀN HÌNH GAME"
            gravity = android.view.Gravity.CENTER
            textSize = 12f
            setTextColor(android.graphics.Color.parseColor("#46516A"))
        }
        previewScreen.addView(
            screenContent,
            android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT
            )
        )
        val navIndicator = android.view.View(this).apply {
            background = android.graphics.drawable.GradientDrawable().apply {
                setColor(android.graphics.Color.parseColor("#8D96A8"))
                cornerRadius = dp(3).toFloat()
            }
        }
        previewScreen.addView(
            navIndicator,
            android.widget.FrameLayout.LayoutParams(
                dp(34),
                dp(3),
                android.view.Gravity.BOTTOM or android.view.Gravity.CENTER_HORIZONTAL
            ).apply {
                bottomMargin = dp(7)
            }
        )

        val tabPreview = android.widget.LinearLayout(this).apply {
            orientation = android.widget.LinearLayout.VERTICAL
            gravity = android.view.Gravity.CENTER
            setPadding(dp(2), dp(5), dp(2), dp(5))
            background = android.graphics.drawable.GradientDrawable().apply {
                setColor(android.graphics.Color.parseColor("#E6161B2E"))
                setCornerRadii(
                    floatArrayOf(
                        0f, 0f,
                        dp(9).toFloat(), dp(9).toFloat(),
                        dp(9).toFloat(), dp(9).toFloat(),
                        0f, 0f
                    )
                )
                setStroke(dp(1), resources.getColor(R.color.accent_amber, theme))
            }
        }
        repeat(3) { index ->
            val dot = android.view.View(this).apply {
                background = android.graphics.drawable.GradientDrawable().apply {
                    shape = android.graphics.drawable.GradientDrawable.OVAL
                    setColor(resources.getColor(R.color.accent_amber, theme))
                }
            }
            tabPreview.addView(
                dot,
                android.widget.LinearLayout.LayoutParams(dp(4), dp(4)).apply {
                    if (index < 2) bottomMargin = dp(7)
                }
            )
        }

        val tabParams = android.widget.FrameLayout.LayoutParams(
            dp(previewTabWidthDp),
            dp(previewTabHeightDp),
            android.view.Gravity.TOP or android.view.Gravity.LEFT
        )
        previewScreen.addView(tabPreview, tabParams)

        var dragStartY = 0f
        var dragStartTop = 0
        fun updatePositionFromPreview() {
            val maxTop = (previewScreen.height - tabPreview.height).coerceAtLeast(0)
            selectedPercent[0] = if (maxTop == 0) {
                50
            } else {
                RustBridge.nativeClampTabPositionPercent(
                    (tabParams.topMargin * 100f / maxTop + 0.5f).toInt()
                )
            }
            positionLabel.text = when (selectedPercent[0]) {
                in 0..16 -> "Vị trí: gần cạnh trên"
                in 17..38 -> "Vị trí: phía trên"
                in 39..61 -> "Vị trí: giữa màn hình"
                in 62..83 -> "Vị trí: phía dưới"
                else -> "Vị trí: gần cạnh dưới"
            }
        }

        tabPreview.setOnTouchListener { _, event ->
            when (event.actionMasked) {
                android.view.MotionEvent.ACTION_DOWN -> {
                    dragStartY = event.rawY
                    dragStartTop = tabParams.topMargin
                    true
                }
                android.view.MotionEvent.ACTION_MOVE -> {
                    val maxTop = (previewScreen.height - tabPreview.height).coerceAtLeast(0)
                    tabParams.topMargin = (dragStartTop + event.rawY - dragStartY)
                        .toInt()
                        .coerceIn(0, maxTop)
                    previewScreen.updateViewLayout(tabPreview, tabParams)
                    updatePositionFromPreview()
                    true
                }
                android.view.MotionEvent.ACTION_UP,
                android.view.MotionEvent.ACTION_CANCEL -> {
                    updatePositionFromPreview()
                    true
                }
                else -> true
            }
        }

        val previewAreaWidth = dp(previewScreenWidthDp + 8)
        val previewAreaHeight = dp(previewScreenHeightDp + 12)
        if (isLandscape) {
            root.addView(
                previewArea,
                android.widget.LinearLayout.LayoutParams(previewAreaWidth, previewAreaHeight)
            )
            root.addView(
                infoColumn,
                android.widget.LinearLayout.LayoutParams(
                    0,
                    android.widget.LinearLayout.LayoutParams.WRAP_CONTENT,
                    1f
                ).apply {
                    marginStart = dp(12)
                }
            )
        } else {
            root.addView(infoColumn)
            root.addView(
                previewArea,
                android.widget.LinearLayout.LayoutParams(
                    android.widget.LinearLayout.LayoutParams.MATCH_PARENT,
                    previewAreaHeight
                )
            )
        }

        val dialog = androidx.appcompat.app.AlertDialog.Builder(this)
            .setTitle("Di chuyển thanh vuốt")
            .setView(root)
            .setPositiveButton("Lưu vị trí", null)
            .setNegativeButton("Hủy", null)
            .create()
        dialog.setOnShowListener {
            dialog.window?.setLayout(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                android.view.ViewGroup.LayoutParams.WRAP_CONTENT
            )
            dialog.getButton(androidx.appcompat.app.AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                SettingsStore.setTabPositionPercent(this, selectedPercent[0])
                Toast.makeText(this, "Đã lưu vị trí thanh vuốt", Toast.LENGTH_SHORT).show()
                dialog.dismiss()
            }
        }
        dialog.show()
        previewScreen.post {
            val maxTop = (previewScreen.height - tabPreview.height).coerceAtLeast(0)
            tabParams.topMargin = (maxTop * initial / 100f + 0.5f).toInt()
            previewScreen.updateViewLayout(tabPreview, tabParams)
            updatePositionFromPreview()
        }
    }

    override fun onPause() {
        super.onPause()
        statsRunning = false
        statsHandler.removeCallbacks(statsRunnable)
    }

    override fun onDestroy() {
        if (isFinishing) {
            // The intro should replay on the next fresh launch even when background
            // monitoring is disabled (in that case no Service receives onTaskRemoved).
            SettingsStore.setIntroPlayed(this, false)
        }
        introRevealRunnable?.let(introHandler::removeCallbacks)
        introRevealRunnable = null
        introPlayer?.let { player ->
            findViewById<PlayerView>(R.id.open_intro_video)?.let { playerView ->
                playerView.player = null
                playerView.visibility = android.view.View.GONE
            }
            introPlayer = null
            player.release()
            restoreSystemBars()
        }
        super.onDestroy()
    }

    /** Game ordering and fallback selection policy are owned by the Rust core. */
    private fun sortedGamePackages(): List<String> =
        RustBridge.nativeSortPackageNames(GameListStore.getGames(this).toTypedArray()).toList()

    private fun resolveLaunchableGame(
        preferredPackage: String?,
        packages: Iterable<String>
    ): String? {
        // PackageManager supplies launchable candidates; Rust resolves and commits selection atomically.
        val launchable = packages.filter {
            packageManager.getLaunchIntentForPackage(it) != null
        }.toTypedArray()
        return RustBridge.nativeResolveAndSetGameSelection(preferredPackage, launchable)
    }

    private fun renderNoGameSelection() {
        findViewById<ImageView>(R.id.showcase_icon).setImageDrawable(null)
        findViewById<ImageView>(R.id.showcase_backdrop).setImageDrawable(null)
        findViewById<TextView>(R.id.showcase_name).text = "Chưa chọn game"
    }

    /** User selection is committed to Rust before the Android showcase is rendered. */
    private fun selectGame(pkg: String) {
        RustBridge.nativeSetSelectedGame(pkg)
        renderSelectedGame(pkg)
    }

    private fun removeGame(pkg: String, refreshMainList: Boolean = true) {
        GameListStore.removeGame(this, pkg)
        if (selectedGame == pkg) {
            val nextGame = resolveLaunchableGame(null, GameListStore.getGames(this))
            if (nextGame != null) renderSelectedGame(nextGame) else renderNoGameSelection()
        }
        if (refreshMainList) refreshList()
    }

    /** UI adapter for Rust-owned per-package GameManager downscaling. */
    private fun showGameResolutionDialog(pkg: String) {
        val saved = RustBridge.nativeGetGameResolutionScale(this, pkg)
        val initial = if (saved in 30..90 && saved % 5 == 0) saved else 80
        val root = android.widget.LinearLayout(this).apply {
            orientation = android.widget.LinearLayout.VERTICAL
            setPadding(24, 16, 24, 8)
        }
        val status = TextView(this).apply {
            text = "Đang kiểm tra GameManager..."
            setTextColor(resources.getColor(R.color.text_secondary, theme))
            textSize = 12f
        }
        val scaleText = TextView(this).apply {
            text = "Render scale: $initial%"
            setTextColor(resources.getColor(R.color.text_primary, theme))
            textSize = 18f
            setPadding(0, 16, 0, 8)
        }
        val seek = android.widget.SeekBar(this).apply {
            max = 12
            progress = ((initial - 30) / 5).coerceIn(0, 12)
        }
        seek.setOnSeekBarChangeListener(object : android.widget.SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(bar: android.widget.SeekBar?, progress: Int, fromUser: Boolean) {
                scaleText.text = "Render scale: ${30 + progress * 5}%"
            }
            override fun onStartTrackingTouch(bar: android.widget.SeekBar?) = Unit
            override fun onStopTrackingTouch(bar: android.widget.SeekBar?) = Unit
        })
        val hint = TextView(this).apply {
            text = "Chỉ tác động game đã chọn. Android hỗ trợ các mức 30–90%, bước 5%. Cần thoát hoàn toàn và mở lại game."
            setTextColor(resources.getColor(R.color.text_secondary, theme))
            textSize = 12f
            setPadding(0, 8, 0, 0)
        }
        root.addView(status)
        root.addView(scaleText)
        root.addView(seek)
        root.addView(hint)

        val dialog = androidx.appcompat.app.AlertDialog.Builder(this)
            .setTitle("Độ phân giải game")
            .setView(root)
            .setPositiveButton("Áp dụng", null)
            .setNeutralButton("Khôi phục", null)
            .setNegativeButton("Đóng", null)
            .create()
        dialog.setOnShowListener {
            val apply = dialog.getButton(androidx.appcompat.app.AlertDialog.BUTTON_POSITIVE)
            val restore = dialog.getButton(androidx.appcompat.app.AlertDialog.BUTTON_NEUTRAL)
            apply.setOnClickListener {
                apply.isEnabled = false
                status.text = "Đang áp dụng..."
                val percent = 30 + seek.progress * 5
                thread {
                    val result = RustBridge.nativeApplyGameResolution(this, pkg, percent)
                    runOnUiThread {
                        if (dialog.isShowing) {
                            status.text = result
                            apply.isEnabled = true
                            if (result.startsWith("OK:")) {
                                Toast.makeText(this, "Đã đặt $percent%. Hãy thoát và mở lại game.", Toast.LENGTH_LONG).show()
                                dialog.dismiss()
                            }
                        }
                    }
                }
            }
            restore.setOnClickListener {
                restore.isEnabled = false
                status.text = "Đang khôi phục..."
                thread {
                    val result = RustBridge.nativeRestoreGameResolution(this, pkg)
                    runOnUiThread {
                        if (dialog.isShowing) {
                            status.text = result
                            restore.isEnabled = true
                            if (result.startsWith("OK:")) {
                                Toast.makeText(this, "Đã khôi phục cấu hình game.", Toast.LENGTH_SHORT).show()
                                dialog.dismiss()
                            }
                        }
                    }
                }
            }
        }
        dialog.show()
        thread {
            val capability = RustBridge.nativeProbeGameResolution()
            runOnUiThread { if (dialog.isShowing) status.text = capability }
        }
    }

    private fun renderSelectedGame(pkg: String) {
        val icon = findViewById<ImageView>(R.id.showcase_icon)
        val backdrop = findViewById<ImageView>(R.id.showcase_backdrop)
        val name = findViewById<TextView>(R.id.showcase_name)
        try {
            val appInfo = packageManager.getApplicationInfo(pkg, 0)
            val drawable = packageManager.getApplicationIcon(appInfo)
            icon.setImageDrawable(drawable)
            backdrop.setImageDrawable(drawable)
            name.text = packageManager.getApplicationLabel(appInfo).toString()
        } catch (e: PackageManager.NameNotFoundException) {
            icon.setImageDrawable(null)
            backdrop.setImageDrawable(null)
            name.text = pkg
        }
    }

    /** Đọc pin/CPU%/GPU% thật, hiện ở thanh trên cùng — chỉ chạy khi màn hình đang hiển thị. */
    private fun refreshTopStats() {
        try {
            val bm = getSystemService(BATTERY_SERVICE) as android.os.BatteryManager
            val level = bm.getIntProperty(android.os.BatteryManager.BATTERY_PROPERTY_CAPACITY)
            findViewById<TextView>(R.id.stat_battery).text = "🔋 $level%"
        } catch (e: Exception) { }

        if (!topStatsReadInFlight.compareAndSet(false, true)) return
        thread {
            try {
                val cpu = PerfProfileManager.readCpuUsagePercent()
                val gpu = PerfProfileManager.readGpuUsagePercent()
                runOnUiThread {
                    if (!isFinishing && !isDestroyed) {
                        findViewById<TextView>(R.id.stat_cpu).text = if (cpu >= 0) "$cpu%" else "--%"
                        findViewById<TextView>(R.id.stat_gpu).text = if (gpu >= 0) "$gpu%" else "--%"
                    }
                }
            } finally {
                topStatsReadInFlight.set(false)
            }
        }
    }

    /** Lấy tên file hiển thị cho 1 content URI, dùng để liệt kê trong danh sách "Video đã thêm". */
    private fun displayNameForUri(uriString: String): String {
        return try {
            val uri = Uri.parse(uriString)
            var name: String? = null
            contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                val idx = cursor.getColumnIndex(android.provider.OpenableColumns.DISPLAY_NAME)
                if (idx >= 0 && cursor.moveToFirst()) {
                    name = cursor.getString(idx)
                }
            }
            name ?: uri.lastPathSegment ?: "Video"
        } catch (e: Exception) {
            "Video"
        }
    }

    /**
     * Đồng bộ lại thẻ "Video mở app" trong menu Cài đặt (switch bật/tắt + dòng tên
     * video đang dùng) theo đúng trạng thái đang lưu — gọi lại mỗi khi trạng thái đổi
     * (chọn video mới, bật/tắt, chọn từ danh sách đã thêm...).
     */
    private fun syncIntroVideoCard(menuView: android.view.View?) {
        menuView ?: return
        val enabled = SettingsStore.isIntroVideoEnabled(this)
        val switch = menuView.findViewById<SwitchCompat>(R.id.switch_intro_video_enabled)
        switch.setOnCheckedChangeListener(null)
        switch.isChecked = enabled
        switch.setOnCheckedChangeListener { _, isChecked -> toggleIntroVideo(menuView, isChecked) }

        val nameView = menuView.findViewById<TextView>(R.id.intro_video_current_name)
        val uri = SettingsStore.getIntroVideoUri(this)
        nameView.text = if (enabled && uri != null) displayNameForUri(uri) else "Animation gốc"
    }

    private fun toggleIntroVideo(menuView: android.view.View, enabled: Boolean) {
        SettingsStore.setIntroVideoEnabled(this, enabled)
        syncIntroVideoCard(menuView)
        val rotateBtn = menuView.findViewById<TextView>(R.id.btn_rotate_intro_video)
        val thumbRow = menuView.findViewById<android.widget.LinearLayout>(R.id.video_thumb_row)
        refreshVideoThumbRow(thumbRow, rotateBtn)
        Toast.makeText(
            this,
            if (enabled) "Đã bật lại video mở app" else "Đã tắt — dùng animation gốc",
            Toast.LENGTH_SHORT
        ).show()
    }

    /**
     * Dựng lại lưới thumbnail chọn video (kiểu MIUI Game Turbo): ô "+" cố định đầu
     * tiên (đã có sẵn trong XML) + 1 ô cho mỗi video trong lịch sử, viền sáng quanh ô
     * đang được chọn. Thumbnail lấy từ khung hình đầu video, giải mã chạy nền vì hơi
     * tốn thời gian, tránh giật lúc mở menu.
     */
    private fun refreshVideoThumbRow(row: android.widget.LinearLayout, rotateBtn: TextView) {
        // Xóa hết trừ ô "+" (view đầu tiên, luôn giữ nguyên vị trí)
        while (row.childCount > 1) {
            row.removeViewAt(1)
        }

        val history = SettingsStore.getIntroVideoHistory(this)
        val enabled = SettingsStore.isIntroVideoEnabled(this)
        val activeUri = if (enabled) SettingsStore.getIntroVideoUri(this) else null
        val dp = resources.displayMetrics.density

        // Ô "Animation gốc" — luôn đứng ngay sau "+", bấm để quay lại animation mặc định
        // (logo bụp + sóng xung) bất cứ lúc nào mà không mất video đã chọn.
        val gocTile = android.widget.FrameLayout(this).apply {
            layoutParams = android.widget.LinearLayout.LayoutParams((72 * dp).toInt(), (72 * dp).toInt()).apply {
                marginEnd = (8 * dp).toInt()
            }
            setBackgroundResource(R.drawable.tile_bg_inactive)
        }
        val gocLabel = TextView(this).apply {
            layoutParams = android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT
            )
            gravity = android.view.Gravity.CENTER
            text = "🎬\nGốc"
            textSize = 10f
            setTextColor(resources.getColor(R.color.text_secondary, theme))
        }
        gocTile.addView(gocLabel)
        if (!enabled) {
            val border = android.view.View(this).apply {
                layoutParams = android.widget.FrameLayout.LayoutParams(
                    android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                    android.widget.FrameLayout.LayoutParams.MATCH_PARENT
                )
                setBackgroundResource(R.drawable.video_thumb_selected_border)
            }
            gocTile.addView(border)
        }
        gocTile.setOnClickListener {
            SettingsStore.setIntroVideoEnabled(this, false)
            syncIntroVideoCard(settingsMenuView)
            refreshVideoThumbRow(row, rotateBtn)
            Toast.makeText(this, "Đã chuyển về animation gốc", Toast.LENGTH_SHORT).show()
        }
        row.addView(gocTile)

        for ((uri, rotation) in history) {
            val tile = layoutInflater.inflate(R.layout.item_video_thumb, row, false)
            val image = tile.findViewById<ImageView>(R.id.thumb_image)
            val border = tile.findViewById<android.view.View>(R.id.thumb_selected_border)
            val badge = tile.findViewById<TextView>(R.id.thumb_rotation_badge)

            border.visibility = if (uri == activeUri) android.view.View.VISIBLE else android.view.View.GONE
            if (rotation != 0) {
                badge.text = "$rotation°"
                badge.visibility = android.view.View.VISIBLE
            }

            tile.setOnClickListener {
                if (!RustBridge.nativeUseIntroVideoHistory(this, uri, rotation)) {
                    Toast.makeText(this, "Không thể chọn video này", Toast.LENGTH_SHORT).show()
                    return@setOnClickListener
                }
                rotateBtn.text = "Xoay video này: $rotation°"
                syncIntroVideoCard(settingsMenuView)
                refreshVideoThumbRow(row, rotateBtn)
                Toast.makeText(this, "Đã chọn: ${displayNameForUri(uri)}", Toast.LENGTH_SHORT).show()
            }

            row.addView(tile)

            thread {
                val bitmap = try {
                    val retriever = android.media.MediaMetadataRetriever()
                    try {
                        retriever.setDataSource(this, Uri.parse(uri))
                        retriever.frameAtTime
                    } finally {
                        retriever.release()
                    }
                } catch (e: Exception) {
                    null
                }
                if (bitmap != null) {
                    runOnUiThread {
                        if (!isFinishing && !isDestroyed && image.isAttachedToWindow) {
                            image.setImageBitmap(bitmap)
                        } else {
                            bitmap.recycle()
                        }
                    }
                }
            }
        }
    }

    /** Animation nhẹ lúc vừa mở app: header + card trượt lên và mờ dần vào. */
    private fun playEntranceAnimation() {
        val overlay = findViewById<android.view.View>(R.id.open_anim_overlay)

        val introUriString = if (SettingsStore.isIntroVideoEnabled(this)) {
            SettingsStore.getIntroVideoUri(this)
        } else {
            null
        }
        if (introUriString != null) {
            if (playIntroVideo(overlay, Uri.parse(introUriString))) return
            // Không phát được video (file bị xóa/thu hồi quyền...) -> rơi về animation mặc định
        }

        val badge = findViewById<android.view.View>(R.id.open_logo_badge)
        val title = findViewById<android.view.View>(R.id.open_logo_title)
        val rings = listOf(
            findViewById<android.view.View>(R.id.open_ring1),
            findViewById<android.view.View>(R.id.open_ring2),
            findViewById<android.view.View>(R.id.open_ring3)
        )

        // Logo "bụp" vào dứt khoát: từ to hơn 1.3x co lại 1x, không bounce
        val badgeScaleX = ObjectAnimator.ofFloat(badge, "scaleX", 1.3f, 1f)
        val badgeScaleY = ObjectAnimator.ofFloat(badge, "scaleY", 1.3f, 1f)
        val badgeAlpha = ObjectAnimator.ofFloat(badge, "alpha", 0f, 1f)
        val badgeSet = AnimatorSet().apply {
            playTogether(badgeScaleX, badgeScaleY, badgeAlpha)
            duration = 220
            interpolator = DecelerateInterpolator(2.2f)
        }

        val titleAlpha = ObjectAnimator.ofFloat(title, "alpha", 0f, 1f).apply { duration = 200 }

        // 3 vòng sóng xung bung ra lệch nhịp quanh logo
        val ringAnims = rings.mapIndexed { index, ring ->
            val scaleX = ObjectAnimator.ofFloat(ring, "scaleX", 0.3f, 2.6f)
            val scaleY = ObjectAnimator.ofFloat(ring, "scaleY", 0.3f, 2.6f)
            val alpha = ObjectAnimator.ofFloat(ring, "alpha", 0.7f, 0f)
            AnimatorSet().apply {
                playTogether(scaleX, scaleY, alpha)
                duration = 620
                startDelay = 100L + index * 150L
                interpolator = DecelerateInterpolator()
            }
        }

        val masterSet = AnimatorSet()
        val allAnims = mutableListOf<android.animation.Animator>(badgeSet, titleAlpha)
        allAnims.addAll(ringAnims)
        masterSet.playTogether(allAnims)
        masterSet.start()

        // Cancel the delayed reveal when Activity is destroyed before the intro ends.
        introRevealRunnable?.let(introHandler::removeCallbacks)
        introRevealRunnable = Runnable {
            introRevealRunnable = null
            if (!isFinishing && !isDestroyed) revealRealUi(overlay)
        }
        introHandler.postDelayed(introRevealRunnable!!, 850)
    }

    /**
     * Phát video mp4 do người dùng chọn thay cho animation logo mặc định.
     * Dùng ExoPlayer (Media3) thay vì VideoView vì VideoView đọc sai kích thước với
     * video có metadata xoay (video quay dọc như TikTok) -> tính crop sai hướng.
     *
     * Đơn giản: 1 lớp duy nhất, luôn "fit" (hiện đủ 100% nội dung, không cắt, không
     * zoom, không lớp nền phụ). Có viền tối 2 bên nếu tỉ lệ video khác màn hình —
     * chấp nhận đánh đổi này để giữ mọi thứ đơn giản, nhẹ máy, không phèn.
     *
     * Trả về true nếu bắt đầu phát được; false nếu URI không dùng được (mất quyền,
     * file bị xóa...) -> rơi về animation mặc định ngay lập tức.
     */
    private fun playIntroVideo(overlay: android.view.View, uri: Uri): Boolean {
        val playerView = findViewById<PlayerView>(R.id.open_intro_video)
        playerView.resizeMode = AspectRatioFrameLayout.RESIZE_MODE_FIT

        hideSystemBarsForVideo()

        val manualRotation = SettingsStore.getIntroVideoRotation(this)
        val dm = resources.displayMetrics
        playerView.rotation = manualRotation.toFloat()
        playerView.layoutParams = if (manualRotation == 90 || manualRotation == 270) {
            android.widget.FrameLayout.LayoutParams(dm.heightPixels, dm.widthPixels).apply {
                gravity = android.view.Gravity.CENTER
            }
        } else {
            android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT
            )
        }

        var createdPlayer: ExoPlayer? = null
        return try {
            val player = ExoPlayer.Builder(this).build()
            createdPlayer = player
            introPlayer = player
            playerView.player = player
            playerView.visibility = android.view.View.VISIBLE

            player.addListener(object : Player.Listener {
                override fun onPlaybackStateChanged(playbackState: Int) {
                    if (playbackState == Player.STATE_ENDED) {
                        finishIntroVideo(overlay, playerView, player)
                    }
                }

                override fun onPlayerError(error: androidx.media3.common.PlaybackException) {
                    finishIntroVideo(overlay, playerView, player)
                }
            })

            player.setMediaItem(MediaItem.fromUri(uri))
            player.playWhenReady = true
            player.prepare()
            true
        } catch (e: Exception) {
            createdPlayer?.let { player ->
                if (introPlayer === player) introPlayer = null
                playerView.player = null
                player.release()
            }
            playerView.visibility = android.view.View.GONE
            restoreSystemBars()
            false
        }
    }

    /** Ẩn thanh trạng thái/điều hướng tạm thời (chỉ trong lúc phát video mở app). */
    private fun hideSystemBarsForVideo() {
        androidx.core.view.WindowCompat.setDecorFitsSystemWindows(window, false)
        val controller = androidx.core.view.WindowInsetsControllerCompat(window, window.decorView)
        controller.hide(androidx.core.view.WindowInsetsCompat.Type.systemBars())
        controller.systemBarsBehavior =
            androidx.core.view.WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    }

    /** Trả lại thanh trạng thái/điều hướng bình thường sau khi video phát xong. */
    private fun restoreSystemBars() {
        androidx.core.view.WindowCompat.setDecorFitsSystemWindows(window, true)
        val controller = androidx.core.view.WindowInsetsControllerCompat(window, window.decorView)
        controller.show(androidx.core.view.WindowInsetsCompat.Type.systemBars())
    }

    private fun finishIntroVideo(overlay: android.view.View, playerView: PlayerView, player: ExoPlayer) {
        if (introPlayer !== player || isFinishing || isDestroyed) return
        introPlayer = null
        playerView.player = null
        playerView.visibility = android.view.View.GONE
        player.release()
        restoreSystemBars()
        revealRealUi(overlay)
    }

    private fun revealRealUi(overlay: android.view.View) {
        val cx = overlay.width / 2
        val cy = overlay.height / 2
        val startRadius = kotlin.math.hypot(cx.toDouble(), cy.toDouble()).toFloat()
        val anim = android.view.ViewAnimationUtils.createCircularReveal(overlay, cx, cy, startRadius, 0f)
        anim.duration = 360
        anim.interpolator = android.view.animation.AccelerateInterpolator()
        anim.addListener(object : android.animation.AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: android.animation.Animator) {
                overlay.visibility = android.view.View.GONE
            }
        })
        anim.start()
    }

    /** Quét thật xem app có quyền root dùng được không, chạy ở thread nền vì Shell.getShell() có thể chặn. */
    private fun scanRootAccess(icon: TextView, title: TextView) {
        title.text = "Đang quét root..."
        icon.text = "?"

        thread {
            val granted = PerfProfileManager.hasRootAccess()
            runOnUiThread {
                if (isFinishing || isDestroyed || !icon.isAttachedToWindow || !title.isAttachedToWindow) return@runOnUiThread
                if (granted) {
                    icon.text = "✓"
                    title.text = "Đã cấp quyền root"
                } else {
                    icon.text = "✕"
                    title.text = "Chưa có quyền root"
                }
            }
        }
    }

    private fun ensurePermissions() {
        if (!hasUsageAccess()) {
            pendingPermissionStep = 1
            Toast.makeText(this, "Cần cấp quyền truy cập dữ liệu sử dụng", Toast.LENGTH_LONG).show()
            startActivity(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))
            return
        }

        if (!Settings.canDrawOverlays(this)) {
            pendingPermissionStep = 2
            startActivity(
                Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName"))
            )
            return
        }

        pendingPermissionStep = 0
        val missingPhonePerms = listOf(
            android.Manifest.permission.READ_PHONE_STATE,
            android.Manifest.permission.ANSWER_PHONE_CALLS
        ).filter {
            androidx.core.content.ContextCompat.checkSelfPermission(this, it) != PackageManager.PERMISSION_GRANTED
        }
        if (missingPhonePerms.isNotEmpty()) {
            androidx.core.app.ActivityCompat.requestPermissions(this, missingPhonePerms.toTypedArray(), 101)
        }
    }

    private fun hasUsageAccess(): Boolean {
        val appOps = getSystemService(APP_OPS_SERVICE) as AppOpsManager
        val mode = appOps.checkOpNoThrow(
            AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), packageName
        )
        return mode == AppOpsManager.MODE_ALLOWED
    }

    private fun refreshList() {
        adapter.submit(sortedGamePackages())
    }

    private fun showGameManagerDialog() {
        val pm = packageManager
        val allApps = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            pm.getInstalledApplications(PackageManager.ApplicationInfoFlags.of(0))
        } else {
            @Suppress("DEPRECATION")
            pm.getInstalledApplications(0)
        }
            .filter { pm.getLaunchIntentForPackage(it.packageName) != null }

        // Android supplies package metadata; Rust owns the ordering and search policy.
        val appPackages = allApps.map { it.packageName }.toTypedArray()
        val appLabels = allApps.map { pm.getApplicationLabel(it).toString() }.toTypedArray()

        val dialogView = layoutInflater.inflate(R.layout.dialog_game_manager, null)
        val addedList = dialogView.findViewById<RecyclerView>(R.id.list_added_games)
        val availableList = dialogView.findViewById<RecyclerView>(R.id.list_available_apps)
        val addedLabel = dialogView.findViewById<TextView>(R.id.label_added_count)
        val availableLabel = dialogView.findViewById<TextView>(R.id.label_available_count)
        val searchBox = dialogView.findViewById<android.widget.EditText>(R.id.game_manager_search)
        addedList.layoutManager = LinearLayoutManager(this)
        availableList.layoutManager = LinearLayoutManager(this)

        val dialog = androidx.appcompat.app.AlertDialog.Builder(this, android.R.style.Theme_Material_NoActionBar_Fullscreen)
            .setView(dialogView)
            .create()

        var currentQuery = ""

        lateinit var addedAdapter: AppToggleAdapter
        lateinit var availableAdapter: AppToggleAdapter

        fun refreshBothLists() {
            val filteredIndexes = RustBridge.nativeFilterAppIndexes(
                appPackages,
                appLabels,
                currentQuery
            )
            val filtered = filteredIndexes.asSequence().mapNotNull { index -> allApps.getOrNull(index) }.toList()
            val filteredPackages = filtered.map { it.packageName }.toTypedArray()
            val partition = RustBridge.nativePartitionGameIndexes(this, filteredPackages)
            val partitionIsValid = partition != null &&
                partition.size == filtered.size + 1 &&
                partition[0] in 0..filtered.size &&
                partition.drop(1).toSet() == filtered.indices.toSet()

            val added: List<android.content.pm.ApplicationInfo>
            val available: List<android.content.pm.ApplicationInfo>
            if (partition != null && partitionIsValid) {
                val packed = partition
                val split = 1 + packed[0]
                added = (1 until split).mapNotNull { index -> filtered.getOrNull(packed[index]) }
                available = (split until packed.size).mapNotNull { index -> filtered.getOrNull(packed[index]) }
            } else {
                // Keep the previous JNI membership route as a safe fallback if packing fails.
                val membership = RustBridge.nativeGetGameMembership(this, filteredPackages)
                added = filtered.filterIndexed { index, _ -> membership.getOrElse(index) { false } }
                available = filtered.filterIndexed { index, _ -> !membership.getOrElse(index) { false } }
            }
            addedAdapter.submit(added)
            availableAdapter.submit(available)
            addedLabel.text = "Đã thêm ${added.size} game"
            availableLabel.text = "Chưa thêm ${available.size} app"
            refreshList()
        }

        addedAdapter = AppToggleAdapter(
            pm,
            emptyList(),
            isOn = { true }
        ) { app, checked ->
            if (!checked) {
                removeGame(app.packageName, refreshMainList = false)
                // Dời việc dựng lại danh sách sang chu kỳ tiếp theo của looper, SAU KHI
                // sự kiện chạm hiện tại (bấm switch) đã xử lý xong hoàn toàn — tránh
                // RecyclerView tái sử dụng/đổi view NGAY giữa lúc đang chạm, dễ gây bấm
                // nhầm ô bên cạnh do view đó bất ngờ đổi sang app khác.
                dialogView.post { refreshBothLists() }
            }
        }
        availableAdapter = AppToggleAdapter(
            pm,
            emptyList(),
            isOn = { false }
        ) { app, checked ->
            if (checked) {
                GameListStore.addGame(this, app.packageName)
                val currentlySelected = selectedGame
                val nextSelection = resolveLaunchableGame(
                    app.packageName,
                    GameListStore.getGames(this)
                )
                if (nextSelection != currentlySelected) {
                    if (nextSelection != null) renderSelectedGame(nextSelection)
                    else renderNoGameSelection()
                }
                dialogView.post { refreshBothLists() }
            }
        }
        addedList.adapter = addedAdapter
        availableList.adapter = availableAdapter
        refreshBothLists()

        searchBox.addTextChangedListener(object : android.text.TextWatcher {
            override fun afterTextChanged(s: android.text.Editable?) {
                currentQuery = s?.toString() ?: ""
                refreshBothLists()
            }
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
        })

        dialogView.findViewById<TextView>(R.id.btn_back_game_manager).setOnClickListener {
            dialog.dismiss()
        }

        dialog.show()
    }

    private fun showInstalledAppsPicker(onSelected: (String) -> Unit) {
        val pm = packageManager
        val apps = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            pm.getInstalledApplications(PackageManager.ApplicationInfoFlags.of(0))
        } else {
            @Suppress("DEPRECATION")
            pm.getInstalledApplications(0)
        }
            .filter { pm.getLaunchIntentForPackage(it.packageName) != null }

        val dialogView = layoutInflater.inflate(R.layout.dialog_app_picker, null)
        val recyclerView = dialogView.findViewById<RecyclerView>(R.id.picker_list)
        val searchBox = dialogView.findViewById<android.widget.EditText>(R.id.picker_search)
        recyclerView.layoutManager = LinearLayoutManager(this)

        val dialog = androidx.appcompat.app.AlertDialog.Builder(this)
            .setView(dialogView)
            .create()
        dialog.window?.setBackgroundDrawableResource(android.R.color.transparent)

        val pickerAdapter = AppPickerAdapter(pm, apps) { app ->
            onSelected(app.packageName)
            dialog.dismiss()
        }
        recyclerView.adapter = pickerAdapter

        searchBox.addTextChangedListener(object : android.text.TextWatcher {
            override fun afterTextChanged(s: android.text.Editable?) {
                pickerAdapter.filter(s?.toString() ?: "")
            }
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
        })

        dialog.show()
    }

    private fun refreshQuickApps(row: android.widget.LinearLayout) {
        row.removeAllViews()
        val pm = packageManager
        val quickApps = RustBridge.nativeSortPackageNames(SettingsStore.getQuickApps(this).toTypedArray())
        for (pkg in quickApps) {
            val itemView = layoutInflater.inflate(R.layout.item_quick_app, row, false)
            val icon = itemView.findViewById<android.widget.ImageView>(R.id.quick_app_icon)
            val name = itemView.findViewById<TextView>(R.id.quick_app_name)
            try {
                val appInfo = pm.getApplicationInfo(pkg, 0)
                icon.setImageDrawable(pm.getApplicationIcon(appInfo))
                name.text = pm.getApplicationLabel(appInfo).toString()
            } catch (e: PackageManager.NameNotFoundException) {
                name.text = pkg
            }
            itemView.setOnLongClickListener {
                SettingsStore.removeQuickApp(this, pkg)
                refreshQuickApps(row)
                true
            }
            row.addView(itemView)
        }
    }
}
