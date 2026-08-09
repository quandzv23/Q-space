#!/usr/bin/env bash
set -e

# TOAN BO thay doi phien lam viec nay, gom:
# - Tu khoi dong GameWatcherService khi may boot xong (BootReceiver moi)
# - Nho trang thai switch Theo doi nen (truoc day mat khi mo lai menu)
# - Bo tinh nang doi nen giao dien
# - Fix GPU freq sai don vi + retry ghi sysfs thang HAL ghi de
# - Bao dich danh node loi khi ap dung che do hieu nang
# - RAM con trong trong panel thanh vuot
# - Fix goc bug them game (DiffUtil thay notifyDataSetChanged)
# - Nut back to hon trong dialog them game

mkdir -p "$(dirname app/src/main/AndroidManifest.xml)"
cat > app/src/main/AndroidManifest.xml << 'QSPACE_EOF'
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    xmlns:tools="http://schemas.android.com/tools">

    <uses-permission android:name="android.permission.SYSTEM_ALERT_WINDOW" />
    <uses-permission android:name="android.permission.PACKAGE_USAGE_STATS"
        tools:ignore="ProtectedPermissions" />
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
    <uses-permission android:name="android.permission.FOREGROUND_SERVICE_SPECIAL_USE" />
    <uses-permission android:name="android.permission.POST_NOTIFICATIONS" />
    <uses-permission android:name="android.permission.WRITE_SECURE_SETTINGS"
        tools:ignore="ProtectedPermissions" />
    <uses-permission android:name="android.permission.QUERY_ALL_PACKAGES" />
    <uses-permission android:name="android.permission.READ_PHONE_STATE" />
    <uses-permission android:name="android.permission.ANSWER_PHONE_CALLS" />
    <uses-permission android:name="android.permission.ACCESS_WIFI_STATE" />
    <uses-permission android:name="android.permission.CHANGE_WIFI_STATE" />
    <uses-permission android:name="android.permission.WAKE_LOCK" />
    <uses-permission android:name="android.permission.RECEIVE_BOOT_COMPLETED" />

    <application
        android:label="@string/app_name"
        android:icon="@mipmap/ic_launcher"
        android:roundIcon="@mipmap/ic_launcher_round"
        android:allowBackup="true"
        android:theme="@style/Theme.GameSpace">

        <activity
            android:name=".MainActivity"
            android:screenOrientation="landscape"
            android:configChanges="orientation|screenSize|keyboardHidden"
            android:exported="true">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>

        <service
            android:name=".GameWatcherService"
            android:foregroundServiceType="specialUse"
            android:exported="false">
            <property
                android:name="android.app.PROPERTY_SPECIAL_USE_FGS_SUBTYPE"
                android:value="game performance and overlay management" />
        </service>

        <service
            android:name=".OverlayBubbleService"
            android:exported="false" />

        <!-- exported=true BẮT BUỘC — nếu để false, hệ thống sẽ KHÔNG gửi broadcast
             BOOT_COMPLETED tới receiver này (Android chặn broadcast hệ thống tới receiver
             không exported từ API 31 trở lên, kể cả broadcast do chính hệ thống gửi). -->
        <receiver
            android:name=".BootReceiver"
            android:enabled="true"
            android:exported="true">
            <intent-filter>
                <action android:name="android.intent.action.BOOT_COMPLETED" />
            </intent-filter>
        </receiver>

    </application>
</manifest>
QSPACE_EOF

mkdir -p "$(dirname app/src/main/java/com/quandzv23/gamespace/BootReceiver.kt)"
cat > app/src/main/java/com/quandzv23/gamespace/BootReceiver.kt << 'QSPACE_EOF'
package com.quandzv23.gamespace

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build

/**
 * Tự khởi động GameWatcherService ngay khi máy vừa khởi động xong, KHÔNG cần mở app —
 * chỉ hoạt động nếu người dùng đã từng bật "Theo dõi nền" ít nhất 1 lần (SettingsStore
 * nhớ lựa chọn này, không phải cứ cài app là tự bật service nền không xin phép).
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent?) {
        if (intent?.action != Intent.ACTION_BOOT_COMPLETED) return
        if (!SettingsStore.isServiceEnabled(context)) return

        val serviceIntent = Intent(context, GameWatcherService::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            context.startForegroundService(serviceIntent)
        } else {
            context.startService(serviceIntent)
        }
    }
}
QSPACE_EOF

mkdir -p "$(dirname app/src/main/java/com/quandzv23/gamespace/AppToggleAdapter.kt)"
cat > app/src/main/java/com/quandzv23/gamespace/AppToggleAdapter.kt << 'QSPACE_EOF'
package com.quandzv23.gamespace

import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.appcompat.widget.SwitchCompat
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.RecyclerView

class AppToggleAdapter(
    private val packageManager: PackageManager,
    private var apps: List<ApplicationInfo>,
    private val isOn: (String) -> Boolean,
    private val onToggle: (ApplicationInfo, Boolean) -> Unit
) : RecyclerView.Adapter<AppToggleAdapter.ViewHolder>() {

    class ViewHolder(view: View) : RecyclerView.ViewHolder(view) {
        val icon: ImageView = view.findViewById(R.id.toggle_item_icon)
        val name: TextView = view.findViewById(R.id.toggle_item_name)
        val switch: SwitchCompat = view.findViewById(R.id.toggle_item_switch)
    }

    /**
     * Dùng DiffUtil thay vì notifyDataSetChanged() thô — chỉ cập nhật ĐÚNG những dòng thực
     * sự thay đổi (thêm/bớt 1 app), thay vì rebind toàn bộ danh sách đang hiển thị. Đây là
     * nguyên nhân gốc của bug "thêm app xong bấm thoát bị mất app": notifyDataSetChanged()
     * buộc RecyclerView tái sử dụng lại TẤT CẢ view đang hiện trên màn hình ngay lập tức,
     * kể cả những dòng chẳng liên quan gì tới thao tác vừa bấm — nếu người dùng chạm/thả tay
     * đúng lúc đó, sự kiện chạm có thể rơi vào 1 view vừa bị đổi nội dung sang app khác.
     * DiffUtil chỉ động vào đúng vị trí thay đổi, các dòng khác giữ nguyên view cũ, loại bỏ
     * hẳn khả năng này.
     */
    fun submit(newApps: List<ApplicationInfo>) {
        val oldApps = apps
        val diff = DiffUtil.calculateDiff(object : DiffUtil.Callback() {
            override fun getOldListSize() = oldApps.size
            override fun getNewListSize() = newApps.size
            override fun areItemsTheSame(oldPos: Int, newPos: Int) =
                oldApps[oldPos].packageName == newApps[newPos].packageName
            override fun areContentsTheSame(oldPos: Int, newPos: Int) =
                oldApps[oldPos].packageName == newApps[newPos].packageName &&
                    isOn(oldApps[oldPos].packageName) == isOn(newApps[newPos].packageName)
        })
        apps = newApps
        diff.dispatchUpdatesTo(this)
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): ViewHolder {
        val view = LayoutInflater.from(parent.context).inflate(R.layout.item_app_toggle, parent, false)
        return ViewHolder(view)
    }

    override fun onBindViewHolder(holder: ViewHolder, position: Int) {
        val app = apps[position]
        holder.icon.setImageDrawable(packageManager.getApplicationIcon(app))
        holder.name.text = packageManager.getApplicationLabel(app).toString()
        holder.switch.setOnCheckedChangeListener(null)
        holder.switch.isChecked = isOn(app.packageName)
        holder.switch.setOnCheckedChangeListener { _, checked -> onToggle(app, checked) }
    }

    override fun getItemCount(): Int = apps.size
}
QSPACE_EOF

mkdir -p "$(dirname app/src/main/java/com/quandzv23/gamespace/GameAdapter.kt)"
cat > app/src/main/java/com/quandzv23/gamespace/GameAdapter.kt << 'QSPACE_EOF'
package com.quandzv23.gamespace

import android.content.Context
import android.content.pm.PackageManager
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.DiffUtil
import androidx.recyclerview.widget.RecyclerView

class GameAdapter(
    private val context: Context,
    private val packageManager: PackageManager,
    private var packages: List<String>,
    private val onRemove: (String) -> Unit,
    private val onSelect: (String) -> Unit
) : RecyclerView.Adapter<GameAdapter.ListViewHolder>() {

    class ListViewHolder(view: View) : RecyclerView.ViewHolder(view) {
        val icon: ImageView = view.findViewById(R.id.app_icon)
        val name: TextView = view.findViewById(R.id.app_name)
        val removeBtn: TextView = view.findViewById(R.id.btn_remove)
    }

    /** DiffUtil thay vì notifyDataSetChanged() thô — chỉ động vào đúng dòng thay đổi. */
    fun submit(newPackages: List<String>) {
        val oldPackages = packages
        val diff = DiffUtil.calculateDiff(object : DiffUtil.Callback() {
            override fun getOldListSize() = oldPackages.size
            override fun getNewListSize() = newPackages.size
            override fun areItemsTheSame(oldPos: Int, newPos: Int) =
                oldPackages[oldPos] == newPackages[newPos]
            override fun areContentsTheSame(oldPos: Int, newPos: Int) =
                oldPackages[oldPos] == newPackages[newPos]
        })
        packages = newPackages
        diff.dispatchUpdatesTo(this)
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): ListViewHolder {
        return ListViewHolder(LayoutInflater.from(parent.context).inflate(R.layout.item_game, parent, false))
    }

    override fun onBindViewHolder(holder: ListViewHolder, position: Int) {
        val pkg = packages[position]
        var label: String = pkg
        var icon: android.graphics.drawable.Drawable? = null
        try {
            val appInfo = packageManager.getApplicationInfo(pkg, 0)
            icon = packageManager.getApplicationIcon(appInfo)
            label = packageManager.getApplicationLabel(appInfo).toString()
        } catch (e: PackageManager.NameNotFoundException) {
        }

        holder.icon.setImageDrawable(icon)
        holder.name.text = label
        holder.removeBtn.setOnClickListener { onRemove(pkg) }
        holder.itemView.setOnClickListener { onSelect(pkg) }
    }

    override fun getItemCount(): Int = packages.size
}
QSPACE_EOF

mkdir -p "$(dirname app/src/main/java/com/quandzv23/gamespace/MainActivity.kt)"
cat > app/src/main/java/com/quandzv23/gamespace/MainActivity.kt << 'QSPACE_EOF'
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
import com.topjohnwu.superuser.Shell
import kotlin.concurrent.thread

class MainActivity : AppCompatActivity() {

    private lateinit var adapter: GameAdapter
    private var selectedGame: String? = null
    private var introPlayer: ExoPlayer? = null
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
            SettingsStore.setIntroVideoUri(this, uri.toString())
            // Video mới -> góc xoay cũ (nếu có) không còn đúng nữa, reset về 0.
            SettingsStore.setIntroVideoRotation(this, 0)
            SettingsStore.addIntroVideoToHistory(this, uri.toString(), 0)
            SettingsStore.setIntroVideoEnabled(this, true)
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

        if (SettingsStore.getIntroPlayed(this)) {
            // Đã phát trong phiên hiện tại (chưa bị vuốt khỏi Recents kể từ lần phát trước)
            // -> vào lại lần này không phát video/animation nữa.
            findViewById<android.view.View>(R.id.open_anim_overlay).visibility = android.view.View.GONE
        } else {
            SettingsStore.setIntroPlayed(this, true)
            playEntranceAnimation()
        }
        ensurePermissions()

        val listView = findViewById<RecyclerView>(R.id.game_list)
        listView.layoutManager = LinearLayoutManager(this)
        val games = GameListStore.getGames(this).toList().sorted()
        adapter = GameAdapter(
            this, packageManager, games,
            onRemove = { pkg ->
                GameListStore.removeGame(this, pkg)
                refreshList()
            },
            onSelect = { pkg -> selectGame(pkg) }
        )
        listView.adapter = adapter
        if (games.isNotEmpty()) selectGame(games.first())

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

        findViewById<TextView>(R.id.btn_open_settings_menu).setOnClickListener {
            showSettingsMenu(openQuickAppPickerAfter = false)
        }

        // Được mở từ shortcut/widget bên ngoài để thêm nhanh 1 app đa nhiệm -> mở luôn
        // menu cài đặt (nơi giờ chứa mục Đa nhiệm nhanh) rồi bật sẵn bộ chọn app.
        if (intent?.getBooleanExtra("open_add_quick_app", false) == true) {
            showSettingsMenu(openQuickAppPickerAfter = true)
        }
    }

    override fun onResume() {
        super.onResume()
        statsRunning = true
        statsHandler.post(statsRunnable)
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
                startForegroundService(Intent(this, GameWatcherService::class.java))
                Toast.makeText(this, "Qspace đang chạy nền, tự khởi động lại sau khi mở máy", Toast.LENGTH_SHORT).show()
            } else {
                stopService(Intent(this, GameWatcherService::class.java))
            }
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
            // Chỉ để chỉnh cho video có nội dung nghiêng sẵn trong file (không có cờ
            // rotation để tự phát hiện) — bấm lần lượt 0 -> 90 -> 180 -> 270 -> 0.
            val current = SettingsStore.getIntroVideoRotation(this)
            val next = (current + 90) % 360
            SettingsStore.setIntroVideoRotation(this, next)
            // Nhớ luôn góc xoay này riêng cho video đang chọn, để lỡ chuyển qua video
            // khác rồi quay lại thì không phải chỉnh lại từ đầu.
            SettingsStore.getIntroVideoUri(this)?.let {
                SettingsStore.updateIntroVideoRotationInHistory(this, it, next)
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
        fun gcd(a: Int, b: Int): Int = if (b == 0) a else gcd(b, a % b)
        val g = gcd(w, h)
        menuView.findViewById<TextView>(R.id.intro_video_ratio_hint).text =
            "Tỉ lệ khuyến nghị để không viền/không cắt: ${w}×${h} (${w / g}:${h / g})"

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

    override fun onPause() {
        super.onPause()
        statsRunning = false
        statsHandler.removeCallbacks(statsRunnable)
    }

    override fun onDestroy() {
        super.onDestroy()
        introPlayer?.release()
        introPlayer = null
    }

    /** Đưa 1 game lên khung showcase trung tâm. */
    private fun selectGame(pkg: String) {
        selectedGame = pkg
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

        thread {
            val cpu = PerfProfileManager.readCpuUsagePercent()
            val gpu = PerfProfileManager.readGpuUsagePercent()
            runOnUiThread {
                findViewById<TextView>(R.id.stat_cpu).text = if (cpu >= 0) "$cpu%" else "--%"
                findViewById<TextView>(R.id.stat_gpu).text = if (gpu >= 0) "$gpu%" else "--%"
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
                SettingsStore.setIntroVideoUri(this, uri)
                SettingsStore.setIntroVideoRotation(this, rotation)
                SettingsStore.setIntroVideoEnabled(this, true)
                rotateBtn.text = "Xoay video này: $rotation°"
                syncIntroVideoCard(settingsMenuView)
                refreshVideoThumbRow(row, rotateBtn)
                Toast.makeText(this, "Đã chọn: ${displayNameForUri(uri)}", Toast.LENGTH_SHORT).show()
            }

            row.addView(tile)

            thread {
                val bitmap = try {
                    val retriever = android.media.MediaMetadataRetriever()
                    retriever.setDataSource(this, Uri.parse(uri))
                    val frame = retriever.frameAtTime
                    retriever.release()
                    frame
                } catch (e: Exception) {
                    null
                }
                if (bitmap != null) {
                    runOnUiThread { image.setImageBitmap(bitmap) }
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

        // Sau khi hiệu ứng chạy xong, khép tròn (iris) lộ giao diện thật ra
        android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
            revealRealUi(overlay)
        }, 850)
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

        // Ẩn hẳn thanh trạng thái lúc phát video mở app -> video được dùng TOÀN BỘ diện
        // tích màn hình thật, không bị status bar ăn mất 1 dải phía trên (nguyên nhân
        // gây lệch tỉ lệ / dư viền dù video đã đúng tỉ lệ máy).
        hideSystemBarsForVideo()

        // Góc xoay thủ công (nút "Xoay video") — dùng cho video có nội dung nghiêng
        // sẵn trong file, không có cờ rotation để tự phát hiện được (như video F1 kiểu meme).
        val manualRotation = SettingsStore.getIntroVideoRotation(this)
        val dm = resources.displayMetrics
        playerView.rotation = manualRotation.toFloat()
        playerView.layoutParams = if (manualRotation == 90 || manualRotation == 270) {
            // Xoay ngang <-> dọc: view trước khi xoay phải có kích thước ĐẢO chiều
            // (rộng = chiều cao màn hình, cao = chiều rộng màn hình), để sau khi xoay
            // 90/270 độ quanh tâm thì vừa khít đúng màn hình thật, không méo/hụt.
            android.widget.FrameLayout.LayoutParams(dm.heightPixels, dm.widthPixels).apply {
                gravity = android.view.Gravity.CENTER
            }
        } else {
            android.widget.FrameLayout.LayoutParams(
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT,
                android.widget.FrameLayout.LayoutParams.MATCH_PARENT
            )
        }

        return try {
            val player = ExoPlayer.Builder(this).build()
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
            restoreSystemBars()
            playerView.visibility = android.view.View.GONE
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
        playerView.visibility = android.view.View.GONE
        player.release()
        if (introPlayer === player) introPlayer = null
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
        Shell.getShell()

        if (!hasUsageAccess()) {
            Toast.makeText(this, "Cần cấp quyền truy cập dữ liệu sử dụng", Toast.LENGTH_LONG).show()
            startActivity(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))
        }
        if (!Settings.canDrawOverlays(this)) {
            startActivity(
                Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName"))
            )
        }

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
        adapter.submit(GameListStore.getGames(this).toList().sorted())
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
            .sortedBy { pm.getApplicationLabel(it).toString() }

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

        fun matchesQuery(app: android.content.pm.ApplicationInfo): Boolean {
            if (currentQuery.isBlank()) return true
            return pm.getApplicationLabel(app).toString().contains(currentQuery, ignoreCase = true) ||
                app.packageName.contains(currentQuery, ignoreCase = true)
        }

        lateinit var addedAdapter: AppToggleAdapter
        lateinit var availableAdapter: AppToggleAdapter

        fun refreshBothLists() {
            val filtered = allApps.filter { matchesQuery(it) }
            val added = filtered.filter { GameListStore.isGame(this, it.packageName) }
            val available = filtered.filter { !GameListStore.isGame(this, it.packageName) }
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
                GameListStore.removeGame(this, app.packageName)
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
                if (selectedGame == null) selectGame(app.packageName)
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
            .sortedBy { pm.getApplicationLabel(it).toString() }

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
        for (pkg in SettingsStore.getQuickApps(this).toList().sorted()) {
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
QSPACE_EOF

mkdir -p "$(dirname app/src/main/java/com/quandzv23/gamespace/OverlayBubbleService.kt)"
cat > app/src/main/java/com/quandzv23/gamespace/OverlayBubbleService.kt << 'QSPACE_EOF'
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
import android.util.DisplayMetrics
import android.view.Gravity
import android.view.LayoutInflater
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.TextView
import android.widget.Toast
import kotlin.concurrent.thread
import kotlin.math.abs

/**
 * Thanh vuốt cạnh phải màn hình (edge tab) — vuốt vào trong để mở panel
 * hiệu năng/thông báo, giống thanh công cụ Xiaomi Game Turbo, thay cho
 * bong bóng nổi tròn trước đây.
 */
class OverlayBubbleService : Service() {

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
    private var isPanelOpen = false

    private var currentProfile: PerfProfileManager.Profile = PerfProfileManager.Profile.BALANCED
    private var targetPackage: String? = null

    private var panelStatsHandler: Handler? = null
    private var panelStatsRunning = false


    // Khóa cảm ứng góc (chống chạm nhầm)
    private var touchLockTopLeft: View? = null
    private var touchLockTopRight: View? = null

    // Tối ưu WiFi — giữ radio ở chế độ độ trễ thấp, tránh tụt ping do tiết kiệm pin
    private var wifiLock: android.net.wifi.WifiManager.WifiLock? = null

    override fun onCreate() {
        super.onCreate()
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        refreshScreenMetrics()
        addEdgeTab()
    }

    private fun refreshScreenMetrics() {
        val dm = DisplayMetrics()
        windowManager.defaultDisplay.getMetrics(dm)
        screenWidthPx = dm.widthPixels
        screenHeightPx = dm.heightPixels
        panelWidthPx = (272 * dm.density).toInt()
        // Phải khớp với android:layout_height trong res/layout/edge_tab.xml (190dp).
        // Trước đây dùng số "150" cứng (đơn vị px thực tế nhưng viết như dp) -> sai trên
        // máy mật độ điểm ảnh khác 1x, giờ tính đúng theo density của máy.
        tabHeightPx = (190 * dm.density).toInt()
        portraitTabOffsetPx = (10 * dm.density).toInt()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val newPackage = intent?.getStringExtra("target_package")
        if (newPackage != null && newPackage != targetPackage) {
            targetPackage = newPackage
            // Đo lại kích thước màn hình mỗi lần vào game MỚI — Service chỉ tạo (onCreate) một
            // lần duy nhất, các lần vào game sau chỉ chạy lại onStartCommand, nên nếu không đo
            // lại ở đây, kích thước cũ (đo từ lần đầu) sẽ dùng mãi mãi và có thể sai lệch nếu
            // thanh điều hướng/thanh trạng thái ẩn-hiện khác nhau giữa các lần.
            refreshScreenMetrics()
            resetTabToEdge()
        }
        return START_STICKY
    }

    /** Đưa thanh vuốt về đúng mép trái màn hình theo kích thước vừa đo lại, đóng panel nếu đang mở. */
    private fun resetTabToEdge() {
        if (isPanelOpen) snapPanelClosed()
        tabParams?.let {
            val isPortrait = screenHeightPx > screenWidthPx
            it.x = if (isPortrait) portraitTabOffsetPx else 0
            it.y = it.y.coerceIn(0, screenHeightPx - tabHeightPx)
            tabView?.let { tv -> try { windowManager.updateViewLayout(tv, it) } catch (e: Exception) { } }
        }
    }

    private fun addEdgeTab() {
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
            gravity = Gravity.TOP or Gravity.START
            x = if (screenHeightPx > screenWidthPx) portraitTabOffsetPx else 0
            y = SettingsStore.getTabYPosition(this@OverlayBubbleService)
        }
        tabParams = params

        var startTouchX = 0f
        var startTouchY = 0f
        var startTabY = 0
        var dragging = false
        var verticalDrag = false
        var horizontalDrag = false

        view.setOnTouchListener { _, event ->
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    startTouchX = event.rawX
                    startTouchY = event.rawY
                    startTabY = tabParams?.y ?: 260
                    dragging = false
                    verticalDrag = false
                    horizontalDrag = false
                    if (!isPanelOpen) ensurePanelAdded()
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = event.rawX - startTouchX
                    val dy = event.rawY - startTouchY
                    if (!dragging && (abs(dx) > 10 || abs(dy) > 10)) {
                        dragging = true
                        // Quyết định hướng kéo NGAY từ lúc vượt ngưỡng, giữ nguyên suốt cử chỉ
                        if (abs(dy) > abs(dx)) verticalDrag = true else horizontalDrag = true
                    }
                    if (verticalDrag) {
                        // Kéo lên/xuống: di chuyển thanh vuốt dọc theo cạnh màn hình
                        tabParams?.let {
                            it.y = (startTabY + dy).toInt().coerceIn(0, screenHeightPx - tabHeightPx)
                            tabView?.let { tv -> windowManager.updateViewLayout(tv, it) }
                        }
                    } else if (horizontalDrag) {
                        // Kéo ngang: chỉ panel trượt theo tay, thanh vuốt đứng yên tại vị
                        // trí nghỉ của nó (không bám theo panel nữa — trước đây làm vậy
                        // khiến thanh vuốt bị "thụt" về sát mép mỗi khi mở/đóng panel).
                        val hiddenX = -panelWidthPx
                        val openX = 0
                        var newX = (hiddenX + dx).toInt()
                        if (newX < hiddenX) newX = hiddenX
                        if (newX > openX) newX = openX
                        panelParams?.let {
                            it.x = newX
                            panelView?.let { pv -> windowManager.updateViewLayout(pv, it) }
                        }
                    }
                    true
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    val dx = event.rawX - startTouchX
                    when {
                        verticalDrag -> {
                            tabParams?.let { SettingsStore.setTabYPosition(this@OverlayBubbleService, it.y) }
                        }
                        horizontalDrag -> {
                            val openedEnough = dx > panelWidthPx / 2f
                            if (openedEnough) snapPanelOpen() else snapPanelClosed()
                        }
                        else -> togglePanel() // chạm nhẹ không kéo: bật/tắt panel
                    }
                    true
                }
                else -> false
            }
        }

        windowManager.addView(view, params)
    }

    private fun ensurePanelAdded() {
        if (panelView != null) return
        val view = LayoutInflater.from(this).inflate(R.layout.sidebar_panel, null)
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
            SettingsStore.isTouchLockEnabled(this)
        ) { enabled ->
            SettingsStore.setTouchLockEnabled(this, enabled)
            if (enabled) showTouchLock() else hideTouchLock()
        }

        setupToggleRow(
            view.findViewById(R.id.row_callblock),
            view.findViewById(R.id.callblock_state),
            SettingsStore.isCallBlockEnabled(this)
        ) { enabled ->
            SettingsStore.setCallBlockEnabled(this, enabled)
        }

        setupToggleRow(
            view.findViewById(R.id.row_wifi),
            view.findViewById(R.id.wifi_state),
            SettingsStore.isWifiOptimizeEnabled(this)
        ) { enabled ->
            SettingsStore.setWifiOptimizeEnabled(this, enabled)
            if (enabled) enableWifiOptimization() else disableWifiOptimization()
        }

        val clearRamTile = view.findViewById<View>(R.id.row_clear_ram)
        val clearRamState = view.findViewById<TextView>(R.id.clear_ram_state)
        clearRamTile.setOnClickListener {
            clearRamState.text = "Đang dọn..."
            thread {
                val count = PerfProfileManager.clearBackgroundApps(packageName, targetPackage)
                Handler(Looper.getMainLooper()).post {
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
                acquireScreenOffWakeLock()
                val ok = PerfProfileManager.turnScreenOff()
                Handler(Looper.getMainLooper()).post {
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
        windowManager.addView(view, params)
        startPanelStatsPolling(view)
    }

    private fun togglePanel() {
        if (isPanelOpen) snapPanelClosed() else snapPanelOpen()
    }

    private fun snapPanelOpen() {
        ensurePanelAdded()
        animatePanelX(0) { isPanelOpen = true }
    }

    private fun snapPanelClosed() {
        val pv = panelView ?: return
        stopPanelStatsPolling()
        animatePanelX(-panelWidthPx) {
            isPanelOpen = false
            try { windowManager.removeView(pv) } catch (e: Exception) { }
            panelView = null
            panelParams = null
        }
    }

    private fun animatePanelX(targetX: Int, onDone: () -> Unit) {
        val params = panelParams ?: return
        val pv = panelView ?: return
        val startX = params.x
        ValueAnimator.ofInt(startX, targetX).apply {
            duration = 220
            addUpdateListener {
                val x = it.animatedValue as Int
                params.x = x
                try { windowManager.updateViewLayout(pv, params) } catch (e: Exception) { }
                // Thanh vuốt KHÔNG di chuyển theo panel nữa — nó đứng yên tại vị trí nghỉ
                // (resetTabToEdge) trong suốt lúc mở/đóng, tránh bị "thụt" về sát mép.
            }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    onDone()
                }
            })
            start()
        }
    }

    private fun toggleDnd(panel: View) {
        val nm = getSystemService(NotificationManager::class.java)
        val stateLabel = panel.findViewById<TextView>(R.id.dnd_state)
        if (!nm.isNotificationPolicyAccessGranted) {
            Toast.makeText(this, "Chưa cấp quyền truy cập Không làm phiền", Toast.LENGTH_SHORT).show()
            return
        }
        val newFilter = if (nm.currentInterruptionFilter == NotificationManager.INTERRUPTION_FILTER_ALL) {
            NotificationManager.INTERRUPTION_FILTER_NONE
        } else {
            NotificationManager.INTERRUPTION_FILTER_ALL
        }
        nm.setInterruptionFilter(newFilter)
        val isOn = newFilter == NotificationManager.INTERRUPTION_FILTER_NONE
        stateLabel.text = if (isOn) "Bật" else "Tắt"
        stateLabel.setTextColor(
            if (isOn) resources.getColor(R.color.accent_amber, theme)
            else resources.getColor(R.color.text_secondary, theme)
        )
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
                if (failedNodes.isEmpty()) {
                    currentProfile = profile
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

    private fun setupToggleRow(row: View, stateLabel: TextView, initialOn: Boolean, onToggle: (Boolean) -> Unit) {
        var isOn = initialOn
        fun render() {
            stateLabel.text = if (isOn) "Bật" else "Tắt"
            stateLabel.setTextColor(
                if (isOn) resources.getColor(R.color.accent_amber, theme)
                else resources.getColor(R.color.text_secondary, theme)
            )
            row.setBackgroundResource(if (isOn) R.drawable.tile_bg_active else R.drawable.tile_bg_inactive)
        }
        render()
        row.setOnClickListener {
            isOn = !isOn
            render()
            onToggle(isOn)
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

                thread {
                    val cpuPercent = PerfProfileManager.readCpuUsagePercent()
                    val gpuPercent = PerfProfileManager.readGpuUsagePercent()
                    Handler(Looper.getMainLooper()).post {
                        if (panelStatsRunning) {
                            cpuText.text = if (cpuPercent >= 0) "$cpuPercent%" else "--%"
                            gpuText.text = if (gpuPercent >= 0) "$gpuPercent%" else "--%"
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
        if (touchLockTopLeft != null) return
        val size = 90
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

        touchLockTopLeft = left
        touchLockTopRight = right
        windowManager.addView(left, leftParams)
        windowManager.addView(right, rightParams)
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

        for (pkg in SettingsStore.getQuickApps(this).toList().sorted()) {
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
        startActivity(intent)
    }

    private fun launchQuickApp(pkg: String) {
        val launchIntent = packageManager.getLaunchIntentForPackage(pkg) ?: return
        try {
            val dm = DisplayMetrics()
            windowManager.defaultDisplay.getMetrics(dm)
            val bounds = android.graphics.Rect(
                dm.widthPixels / 4, dm.heightPixels / 6,
                dm.widthPixels * 3 / 4, dm.heightPixels * 5 / 6
            )
            val options = android.app.ActivityOptions.makeBasic()
            options.launchBounds = bounds
            launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            startActivity(launchIntent, options.toBundle())
        } catch (e: Exception) {
            launchIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            startActivity(launchIntent)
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
    private fun acquireScreenOffWakeLock() {
        if (screenOffWakeLock?.isHeld == true) return
        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        val lock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Qspace:ScreenOffPlay")
        lock.setReferenceCounted(false)
        lock.acquire(10 * 60 * 1000L) // tự nhả sau tối đa 10 phút phòng trường hợp lỡ quên, tránh hao pin vô hạn
        screenOffWakeLock = lock

        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context?, intent: Intent?) {
                releaseScreenOffWakeLock()
            }
        }
        screenOnReceiver = receiver
        registerReceiver(receiver, IntentFilter(Intent.ACTION_SCREEN_ON))
    }

    private fun releaseScreenOffWakeLock() {
        screenOffWakeLock?.let { if (it.isHeld) it.release() }
        screenOffWakeLock = null
        screenOnReceiver?.let {
            try { unregisterReceiver(it) } catch (e: Exception) { }
        }
        screenOnReceiver = null
    }

    override fun onDestroy() {
        stopPanelStatsPolling()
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
}
QSPACE_EOF

mkdir -p "$(dirname app/src/main/java/com/quandzv23/gamespace/PerfProfileManager.kt)"
cat > app/src/main/java/com/quandzv23/gamespace/PerfProfileManager.kt << 'QSPACE_EOF'
package com.quandzv23.gamespace

import com.topjohnwu.superuser.Shell

/**
 * Đẩy/khôi phục các thông số hiệu năng qua sysfs khi vào và thoát game.
 *
 * Đường dẫn sysfs bên dưới đã xác nhận thật trên A21s (Exynos 850) qua Termux.
 */
object PerfProfileManager {

    private const val CPU0_GOV_PATH = "/sys/devices/system/cpu/cpufreq/policy0/scaling_governor"
    private const val CPU0_MAX_FREQ_PATH = "/sys/devices/system/cpu/cpufreq/policy0/scaling_max_freq"
    private const val CPU4_GOV_PATH = "/sys/devices/system/cpu/cpufreq/policy4/scaling_governor"
    private const val CPU4_MAX_FREQ_PATH = "/sys/devices/system/cpu/cpufreq/policy4/scaling_max_freq"

    private const val GPU_MAX_FREQ_PATH = "/sys/kernel/gpu/gpu_max_clock"
    private const val GPU_GOVERNOR_PATH = "/sys/kernel/gpu/gpu_governor"

    private var defaultGovernor = "schedutil"
    private var defaultCpu0MaxFreq = "2002000"
    private var defaultCpu4MaxFreq = "2002000"
    // Node gpu_max_clock lưu giá trị dạng 6 chữ số giống CPU (đã xác nhận qua Termux:
    // gpu_max_clock hiện tại đọc ra "1196000", KHÔNG phải "1196") — trước đây app ghi
    // sai đơn vị ("1196"/"1001"), dưới cả gpu_min_clock=100000 nên bị kernel bỏ qua
    // hoàn toàn mà không báo lỗi gì, tưởng lệnh chạy được nhưng thực ra không đổi gì.
    private var defaultGpuMaxFreq = "1001000"
    private var defaultGpuGovernor = "Default"

    enum class Profile { BALANCED, PERFORMANCE, BATTERY_SAVER }

    /** Danh sách app luôn được giữ lại khi "Dọn RAM" — nhạc/media hay chạy nền, tắt đi sẽ gián
     *  đoạn nhạc đang phát. Có thể mở rộng thêm nếu thiếu app nào người dùng hay dùng. */
    private val keepAlivePackages = setOf(
        "com.google.android.youtube",
        "com.google.android.apps.youtube.music",
        "com.spotify.music",
        "com.vng.zingmp3",
        "com.nct.nhaccuatui",
        "com.soundcloud.android",
        "com.zing.mp3",
        // Bàn phím phổ biến — giữ dự phòng cả khi lệnh đọc IME hiện tại thất bại
        "com.google.android.inputmethod.latin",
        "com.samsung.android.honeyboard",
        "com.touchtype.swiftkey",
        "com.sec.android.inputmethod"
    )

    /** Dọn RAM: force-stop các app bên thứ 3 đang cài (trừ app nhạc/YouTube, chính Qspace,
     *  và game đang chơi). Trả về số lượng app đã tắt, hoặc -1 nếu lệnh thất bại (thiếu root). */
    fun clearBackgroundApps(ownPackage: String, currentGamePackage: String?): Int {
        val listResult = Shell.cmd("pm list packages -3").exec()
        if (!listResult.isSuccess) return -1

        // Bàn phím (IME) đang dùng — tuyệt đối không được tắt, không thì mất chữ đang gõ ngay.
        val imeResult = Shell.cmd("settings get secure default_input_method").exec()
        val currentImePackage = imeResult.out.firstOrNull()?.substringBefore("/")?.trim()

        val packages = listResult.out
            .mapNotNull { line -> line.removePrefix("package:").trim().takeIf { it.isNotEmpty() } }
            .filter {
                it != ownPackage && it != currentGamePackage && it != currentImePackage &&
                    it !in keepAlivePackages
            }

        var stoppedCount = 0
        for (pkg in packages) {
            val result = Shell.cmd("am force-stop $pkg").exec()
            if (result.isSuccess) stoppedCount++
        }
        return stoppedCount
    }

    /** Đọc % CPU tổng thật qua /proc/stat, dùng chung cho cả OverlayBubbleService và MainActivity. */
    fun readCpuUsagePercent(): Int {
        try {
            fun readStatLine(): LongArray? {
                val result = Shell.cmd("cat /proc/stat").exec()
                if (!result.isSuccess) return null
                val line = result.out.firstOrNull { it.startsWith("cpu ") } ?: return null
                val parts = line.trim().split(Regex("\\s+")).drop(1).mapNotNull { it.toLongOrNull() }
                if (parts.size < 4) return null
                val idle = parts[3] + (parts.getOrElse(4) { 0L })
                val total = parts.sum()
                return longArrayOf(idle, total)
            }
            val first = readStatLine() ?: return -1
            Thread.sleep(200)
            val second = readStatLine() ?: return -1
            val idleDelta = second[0] - first[0]
            val totalDelta = second[1] - first[1]
            if (totalDelta <= 0) return -1
            val usage = (100 * (totalDelta - idleDelta) / totalDelta).toInt()
            return usage.coerceIn(0, 100)
        } catch (e: Exception) {
            return -1
        }
    }

    /** Đọc % tải GPU thật qua /sys/kernel/gpu/gpu_busy — node đã xác nhận có trên A21s. */
    fun readGpuUsagePercent(): Int {
        val value = readSysfs("/sys/kernel/gpu/gpu_busy") ?: return -1
        // Một số kernel trả về kèm "%" hoặc chữ khác (vd "12 %", "busy: 12") — lọc lấy số đầu tiên
        val digitsOnly = Regex("\\d+").find(value)?.value ?: return -1
        return digitsOnly.toIntOrNull()?.coerceIn(0, 100) ?: -1
    }

    /** Kiểm tra thật xem app có quyền root dùng được không (không chỉ "đã cài KernelSU"). */
    fun hasRootAccess(): Boolean {
        return try {
            Shell.getShell().isRoot
        } catch (e: Exception) {
            false
        }
    }

    /** Kiểm tra thật xem tiến trình của app còn sống trong nền không (chưa bị hệ thống/kill hẳn),
     *  dùng để quyết định có cần hiện lại splash lúc vào game hay không. */
    fun isProcessAlive(pkg: String): Boolean {
        val result = Shell.cmd("pidof $pkg").exec()
        return result.isSuccess && result.out.any { it.isNotBlank() }
    }

    private var gpuGovernorCaptured = false

    fun captureCurrentAsDefault() {
        defaultGovernor = readSysfs(CPU4_GOV_PATH) ?: defaultGovernor
        defaultCpu0MaxFreq = readSysfs(CPU0_MAX_FREQ_PATH) ?: defaultCpu0MaxFreq
        defaultCpu4MaxFreq = readSysfs(CPU4_MAX_FREQ_PATH) ?: defaultCpu4MaxFreq
        defaultGpuMaxFreq = readSysfs(GPU_MAX_FREQ_PATH) ?: defaultGpuMaxFreq
        val realGov = readSysfs(GPU_GOVERNOR_PATH)
        if (realGov != null) {
            defaultGpuGovernor = realGov
            gpuGovernorCaptured = true
        }
    }

    /**
     * Ghi profile hiệu năng, xác nhận THẬT từng giá trị qua đọc lại (xem writeSysfsVerified).
     * Trả về danh sách các mục THẤT BẠI kèm tên dễ hiểu (rỗng = tất cả đều áp dụng thành
     * công thật sự) — thay vì chỉ true/false chung chung, để biết CHÍNH XÁC node nào bị kernel
     * từ chối, không phải đoán mò.
     */
    fun applyGameProfile(profile: Profile): List<String> {
        val cpu0Freqs = availableFreqs(CPU0_MAX_FREQ_PATH)
        val cpu4Freqs = availableFreqs(CPU4_MAX_FREQ_PATH)
        val failed = mutableListOf<String>()
        fun check(label: String, ok: Boolean) {
            if (!ok) failed += label
        }

        when (profile) {
            Profile.PERFORMANCE -> {
                check("CPU nhỏ - governor", writeSysfsVerified(CPU0_GOV_PATH, "performance"))
                check("CPU lớn - governor", writeSysfsVerified(CPU4_GOV_PATH, "performance"))
                check("CPU nhỏ - tần số", writeSysfsVerified(CPU0_MAX_FREQ_PATH, nearestFreq(cpu0Freqs, 2210000)))
                check("CPU lớn - tần số", writeSysfsVerified(CPU4_MAX_FREQ_PATH, nearestFreq(cpu4Freqs, 2210000)))
                check("GPU - governor", writeSysfsVerified(GPU_GOVERNOR_PATH, "Static"))
                check("GPU - tần số", writeSysfsVerified(GPU_MAX_FREQ_PATH, "1196000"))
            }
            Profile.BALANCED -> {
                check("CPU nhỏ - governor", writeSysfsVerified(CPU0_GOV_PATH, "schedutil"))
                check("CPU lớn - governor", writeSysfsVerified(CPU4_GOV_PATH, "schedutil"))
                check("CPU nhỏ - tần số", writeSysfsVerified(CPU0_MAX_FREQ_PATH, defaultCpu0MaxFreq))
                // 2106000 là mốc "giữa" chủ ý (nhanh hơn mặc định, thấp hơn hẳn mức OC full
                // performance) — nhưng có thể KHÔNG phải bước tần số hợp lệ của chip, nên
                // luôn khớp về bước thật gần nhất trước khi ghi.
                check("CPU lớn - tần số", writeSysfsVerified(CPU4_MAX_FREQ_PATH, nearestFreq(cpu4Freqs, 2106000)))
                // Chỉ ghi lại governor GPU nếu đã CHỤP ĐƯỢC giá trị thật của máy trước đó —
                // nếu chưa từng chụp được (gpuGovernorCaptured=false), "defaultGpuGovernor"
                // vẫn là chuỗi giữ chỗ "Default" không có thật -> ghi chắc chắn thất bại,
                // nên bỏ qua bước này thay vì báo lỗi giả.
                if (gpuGovernorCaptured) {
                    check("GPU - governor", writeSysfsVerified(GPU_GOVERNOR_PATH, defaultGpuGovernor))
                }
                check("GPU - tần số", writeSysfsVerified(GPU_MAX_FREQ_PATH, "1001000"))
            }
            Profile.BATTERY_SAVER -> {
                check("CPU nhỏ - governor", writeSysfsVerified(CPU0_GOV_PATH, "powersave"))
                check("CPU lớn - governor", writeSysfsVerified(CPU4_GOV_PATH, "powersave"))
                check("CPU nhỏ - tần số", writeSysfsVerified(CPU0_MAX_FREQ_PATH, defaultCpu0MaxFreq))
                check("CPU lớn - tần số", writeSysfsVerified(CPU4_MAX_FREQ_PATH, defaultCpu4MaxFreq))
                if (gpuGovernorCaptured) {
                    check("GPU - governor", writeSysfsVerified(GPU_GOVERNOR_PATH, defaultGpuGovernor))
                }
                check("GPU - tần số", writeSysfsVerified(GPU_MAX_FREQ_PATH, defaultGpuMaxFreq))
            }
        }
        return failed
    }

    fun restoreDefault(): Boolean {
        val results = mutableListOf(
            writeSysfsVerified(CPU0_GOV_PATH, defaultGovernor),
            writeSysfsVerified(CPU4_GOV_PATH, defaultGovernor),
            writeSysfsVerified(CPU0_MAX_FREQ_PATH, defaultCpu0MaxFreq),
            writeSysfsVerified(CPU4_MAX_FREQ_PATH, defaultCpu4MaxFreq),
            writeSysfsVerified(GPU_MAX_FREQ_PATH, defaultGpuMaxFreq)
        )
        if (gpuGovernorCaptured) {
            results += writeSysfsVerified(GPU_GOVERNOR_PATH, defaultGpuGovernor)
        }
        return results.all { it }
    }

    /** Đọc bảng tần số CPU hợp lệ thật của policy này (rỗng nếu đọc không được). */
    private fun availableFreqs(scalingMaxFreqPath: String): List<Long> {
        val availPath = scalingMaxFreqPath.replace("scaling_max_freq", "scaling_available_frequencies")
        val raw = readSysfs(availPath) ?: return emptyList()
        return raw.trim().split(Regex("\\s+")).mapNotNull { it.toLongOrNull() }
    }

    /** Khớp target về đúng bước tần số gần nhất có thật trong danh sách; nếu không đọc được
     *  danh sách (thiết bị/kernel không hỗ trợ liệt kê) thì đành dùng nguyên target. */
    private fun nearestFreq(available: List<Long>, target: Long): String {
        if (available.isEmpty()) return target.toString()
        return (available.minByOrNull { kotlin.math.abs(it - target) } ?: target).toString()
    }

    /**
     * Tắt màn hình thật (giả lập bấm nút nguồn qua root) để chạy nền/AFK farm,
     * không phải overlay đen giả — máy thật sự tắt hình, tiết kiệm pin đúng nghĩa.
     * Bên gọi (OverlayBubbleService) phải giữ PARTIAL_WAKE_LOCK TRƯỚC khi gọi hàm này,
     * nếu không game/CPU sẽ bị hệ thống cho ngủ theo màn hình, auto-click sẽ dừng luôn.
     */
    fun turnScreenOff(): Boolean {
        val result = Shell.cmd("input keyevent 26").exec()
        return result.isSuccess
    }

    /** Ghi sysfs qua root, trả về true/false theo kết quả THẬT của lệnh shell. */
    private fun writeSysfs(path: String, value: String): Boolean {
        val result = Shell.cmd("echo $value > $path").exec()
        return result.isSuccess
    }

    /**
     * Ghi sysfs RỒI ĐỌC LẠI để xác nhận giá trị đã thực sự được kernel áp dụng — không chỉ
     * tin vào exit code của "echo". Đây là cách duy nhất biết chắc chế độ hiệu năng có tác
     * động phần cứng thật hay chỉ đổi UI mà không đổi gì bên dưới.
     *
     * THỬ LẠI TỐI ĐA 3 LẦN: một số node (đặc biệt CPU policy4/GPU) có thể bị 1 daemon hệ
     * thống (ví dụ Samsung Power HAL) ghi đè lại giá trị ngay sau khi vừa ghi — y hệt hiện
     * tượng "gpu_min_freq bị reset sau boot" đã gặp lúc build kernel Atlas, lúc đó phải cần
     * vòng lặp giữ liên tục mới ăn được. Ở đây không giữ liên tục (tốn pin), nhưng thử ghi
     * lại vài lần với khoảng nghỉ ngắn để có cơ hội "thắng" daemon đó trước khi báo thất bại.
     *
     * Với giá trị dạng SỐ (tần số): chấp nhận sai lệch nhỏ (≤5%) vì một số kernel làm tròn
     * xuống bước hợp lệ gần nhất thay vì áp đúng số tuyệt đối — vẫn coi là áp dụng thành công.
     * Với giá trị dạng CHỮ (governor: "performance", "powersave"...): bắt buộc khớp chính xác.
     */
    private fun writeSysfsVerified(path: String, value: String): Boolean {
        repeat(3) { attempt ->
            val writeResult = Shell.cmd("echo $value > $path").exec()
            if (writeResult.isSuccess) {
                if (attempt > 0) Thread.sleep(120)
                val readBack = readSysfs(path)
                if (readBack != null && valuesMatch(value, readBack)) {
                    return true
                }
            }
            if (attempt < 2) Thread.sleep(150)
        }
        return false
    }

    private fun valuesMatch(target: String, actual: String): Boolean {
        val targetNum = target.toLongOrNull()
        val readNum = actual.toLongOrNull()
        return if (targetNum != null && readNum != null) {
            val diff = kotlin.math.abs(targetNum - readNum)
            val tolerance = (targetNum / 20).coerceAtLeast(1) // ~5%, tối thiểu 1 để tránh chia hết về 0
            diff <= tolerance
        } else {
            actual.trim().equals(target.trim(), ignoreCase = true)
        }
    }

    private fun readSysfs(path: String): String? {
        val result = Shell.cmd("cat $path").exec()
        return if (result.isSuccess) result.out.firstOrNull()?.trim() else null
    }
}
QSPACE_EOF

mkdir -p "$(dirname app/src/main/java/com/quandzv23/gamespace/SettingsStore.kt)"
cat > app/src/main/java/com/quandzv23/gamespace/SettingsStore.kt << 'QSPACE_EOF'
package com.quandzv23.gamespace

import android.content.Context

object SettingsStore {
    private const val PREFS = "qspace_settings"
    private const val KEY_TOUCH_LOCK = "touch_lock_enabled"
    private const val KEY_CALL_BLOCK = "call_block_enabled"
    private const val KEY_WIFI_OPT = "wifi_optimize_enabled"
    private const val KEY_TAB_Y = "edge_tab_y_position"
    private const val KEY_QUICK_APPS = "quick_apps"
    private const val KEY_INTRO_VIDEO_URI = "intro_video_uri"
    private const val KEY_INTRO_PLAYED = "intro_played"
    private const val KEY_INTRO_VIDEO_ROTATION = "intro_video_rotation"
    private const val KEY_INTRO_VIDEO_ENABLED = "intro_video_enabled"
    private const val KEY_INTRO_VIDEO_HISTORY = "intro_video_history"

    fun isTouchLockEnabled(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_TOUCH_LOCK, false)

    fun setTouchLockEnabled(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_TOUCH_LOCK, enabled).apply()
    }

    fun isCallBlockEnabled(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_CALL_BLOCK, false)

    fun setCallBlockEnabled(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_CALL_BLOCK, enabled).apply()
    }

    fun isWifiOptimizeEnabled(context: Context) =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_WIFI_OPT, false)

    fun setWifiOptimizeEnabled(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_WIFI_OPT, enabled).apply()
    }

    fun getTabYPosition(context: Context): Int =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getInt(KEY_TAB_Y, 260)

    fun setTabYPosition(context: Context, y: Int) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putInt(KEY_TAB_Y, y).apply()
    }

    fun getQuickApps(context: Context): Set<String> =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getStringSet(KEY_QUICK_APPS, emptySet()) ?: emptySet()

    fun addQuickApp(context: Context, packageName: String) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val current = getQuickApps(context).toMutableSet()
        current.add(packageName)
        prefs.edit().putStringSet(KEY_QUICK_APPS, current).apply()
    }

    fun removeQuickApp(context: Context, packageName: String) {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val current = getQuickApps(context).toMutableSet()
        current.remove(packageName)
        prefs.edit().putStringSet(KEY_QUICK_APPS, current).apply()
    }

    /** URI (dạng String) của video mp4 dùng làm hiệu ứng lúc mở app. Null = dùng animation mặc định. */
    fun getIntroVideoUri(context: Context): String? =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_INTRO_VIDEO_URI, null)

    fun setIntroVideoUri(context: Context, uri: String?) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString(KEY_INTRO_VIDEO_URI, uri).apply()
    }

    /**
     * Đã phát animation/video mở app trong "phiên" hiện tại chưa.
     * Dùng SharedPreferences (không phải biến static) để không phụ thuộc vào việc
     * process có còn sống hay không — chỉ reset khi GameWatcherService nhận
     * onTaskRemoved (người dùng vuốt app khỏi Recents), xem GameWatcherService.kt.
     */
    fun getIntroPlayed(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_INTRO_PLAYED, false)

    fun setIntroPlayed(context: Context, played: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_INTRO_PLAYED, played).apply()
    }

    /**
     * Góc xoay thủ công (0/90/180/270) cho video mở app — dùng cho trường hợp video
     * có nội dung bị nghiêng sẵn trong file (không có cờ rotation metadata để tự phát
     * hiện được), người dùng tự chỉnh qua nút "Xoay video". Mặc định 0 = không xoay,
     * giữ nguyên hành vi tự động phát hiện dọc/ngang như trước.
     */
    fun getIntroVideoRotation(context: Context): Int =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getInt(KEY_INTRO_VIDEO_ROTATION, 0)

    fun setIntroVideoRotation(context: Context, degrees: Int) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putInt(KEY_INTRO_VIDEO_ROTATION, degrees).apply()
    }

    /**
     * Có đang dùng video mở app hay không. false = quay về animation gốc (logo bụp +
     * sóng xung + khép tròn) dù URI video vẫn còn được lưu — bấm "Video: Bật" lại là
     * dùng video ngay, khỏi phải chọn lại file.
     */
    fun isIntroVideoEnabled(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_INTRO_VIDEO_ENABLED, true)

    fun setIntroVideoEnabled(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_INTRO_VIDEO_ENABLED, enabled).apply()
    }

    /**
     * Danh sách video đã từng thêm (mới nhất ở đầu), mỗi video nhớ riêng góc xoay của nó
     * -> chuyển qua lại giữa các video không bị mất góc xoay đã chỉnh trước đó.
     * Lưu dạng "uri::ROT::độ", mỗi dòng 1 video, tối đa 6 video gần nhất.
     */
    private const val HISTORY_SEPARATOR = "::ROT::"
    private const val HISTORY_MAX = 6

    fun getIntroVideoHistory(context: Context): List<Pair<String, Int>> {
        val raw = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_INTRO_VIDEO_HISTORY, "") ?: ""
        if (raw.isBlank()) return emptyList()
        return raw.split("\n").mapNotNull { entry ->
            val idx = entry.lastIndexOf(HISTORY_SEPARATOR)
            if (idx < 0) return@mapNotNull null
            val uri = entry.substring(0, idx)
            val deg = entry.substring(idx + HISTORY_SEPARATOR.length).toIntOrNull() ?: 0
            uri to deg
        }
    }

    private fun saveIntroVideoHistory(context: Context, list: List<Pair<String, Int>>) {
        val encoded = list.joinToString("\n") { "${it.first}$HISTORY_SEPARATOR${it.second}" }
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString(KEY_INTRO_VIDEO_HISTORY, encoded).apply()
    }

    /** Thêm video mới chọn vào đầu danh sách (đưa lên đầu nếu đã có sẵn), giới hạn 6 video gần nhất. */
    fun addIntroVideoToHistory(context: Context, uri: String, rotation: Int) {
        val current = getIntroVideoHistory(context).toMutableList()
        current.removeAll { it.first == uri }
        current.add(0, uri to rotation)
        saveIntroVideoHistory(context, current.take(HISTORY_MAX))
    }

    /** Cập nhật lại góc xoay đã lưu cho 1 video có sẵn trong danh sách, không đổi thứ tự. */
    fun updateIntroVideoRotationInHistory(context: Context, uri: String, rotation: Int) {
        val current = getIntroVideoHistory(context).toMutableList()
        val idx = current.indexOfFirst { it.first == uri }
        if (idx >= 0) {
            current[idx] = uri to rotation
        } else {
            current.add(0, uri to rotation)
        }
        saveIntroVideoHistory(context, current.take(HISTORY_MAX))
    }

    /**
     * Có bật "Theo dõi nền" hay không — lưu lại để (1) switch trong menu Cài đặt hiện
     * đúng trạng thái mỗi lần mở lại (trước đây không lưu, mở lại menu là mất trạng thái
     * hiển thị dù service vẫn đang chạy), và (2) BootReceiver biết có nên tự khởi động
     * service này sau khi máy khởi động lại hay không.
     */
    private const val KEY_SERVICE_ENABLED = "service_enabled"

    fun isServiceEnabled(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean(KEY_SERVICE_ENABLED, false)

    fun setServiceEnabled(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_SERVICE_ENABLED, enabled).apply()
    }

}
QSPACE_EOF

mkdir -p "$(dirname app/src/main/res/layout/dialog_game_manager.xml)"
cat > app/src/main/res/layout/dialog_game_manager.xml << 'QSPACE_EOF'
<?xml version="1.0" encoding="utf-8"?>
<LinearLayout xmlns:android="http://schemas.android.com/apk/res/android"
    android:layout_width="match_parent"
    android:layout_height="match_parent"
    android:background="@color/bg_deep"
    android:orientation="vertical">

    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:background="@drawable/header_gradient"
        android:orientation="horizontal"
        android:paddingHorizontal="16dp"
        android:paddingVertical="14dp"
        android:gravity="center_vertical">

        <TextView
            android:id="@+id/btn_back_game_manager"
            android:layout_width="wrap_content"
            android:layout_height="wrap_content"
            android:minWidth="44dp"
            android:minHeight="44dp"
            android:gravity="center"
            android:background="?android:attr/selectableItemBackgroundBorderless"
            android:text="←"
            android:textColor="@color/text_primary"
            android:textSize="20sp"
            android:paddingHorizontal="12dp"
            android:paddingVertical="10dp" />

        <TextView
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:text="Thêm trò chơi"
            android:textColor="@color/text_primary"
            android:textSize="17sp"
            android:textStyle="bold" />

        <EditText
            android:id="@+id/game_manager_search"
            android:layout_width="180dp"
            android:layout_height="wrap_content"
            android:background="@drawable/panel_row_bg"
            android:hint="Tìm app..."
            android:textColorHint="@color/text_secondary"
            android:textColor="@color/text_primary"
            android:paddingHorizontal="12dp"
            android:paddingVertical="8dp"
            android:textSize="13sp"
            android:inputType="text"
            android:maxLines="1" />

    </LinearLayout>

    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="0dp"
        android:layout_weight="1"
        android:orientation="horizontal">

        <LinearLayout
            android:layout_width="0dp"
            android:layout_height="match_parent"
            android:layout_weight="1"
            android:orientation="vertical"
            android:paddingHorizontal="16dp"
            android:paddingTop="12dp">

            <TextView
                android:id="@+id/label_added_count"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="Đã thêm 0 game"
                android:textColor="@color/text_secondary"
                android:textSize="12sp"
                android:layout_marginBottom="8dp" />

            <androidx.recyclerview.widget.RecyclerView
                android:id="@+id/list_added_games"
                android:layout_width="match_parent"
                android:layout_height="0dp"
                android:layout_weight="1"
                android:clipToPadding="false" />

        </LinearLayout>

        <View
            android:layout_width="1dp"
            android:layout_height="match_parent"
            android:background="@color/stroke_soft" />

        <LinearLayout
            android:layout_width="0dp"
            android:layout_height="match_parent"
            android:layout_weight="1"
            android:orientation="vertical"
            android:paddingHorizontal="16dp"
            android:paddingTop="12dp">

            <TextView
                android:id="@+id/label_available_count"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="Chưa thêm 0 app"
                android:textColor="@color/text_secondary"
                android:textSize="12sp"
                android:layout_marginBottom="8dp" />

            <androidx.recyclerview.widget.RecyclerView
                android:id="@+id/list_available_apps"
                android:layout_width="match_parent"
                android:layout_height="0dp"
                android:layout_weight="1"
                android:clipToPadding="false" />

        </LinearLayout>

    </LinearLayout>

</LinearLayout>
QSPACE_EOF

mkdir -p "$(dirname app/src/main/res/layout/settings_menu.xml)"
cat > app/src/main/res/layout/settings_menu.xml << 'QSPACE_EOF'
<?xml version="1.0" encoding="utf-8"?>
<ScrollView xmlns:android="http://schemas.android.com/apk/res/android"
    android:layout_width="match_parent"
    android:layout_height="wrap_content"
    android:background="@color/bg_deep"
    android:maxHeight="480dp">

    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:orientation="vertical"
        android:padding="16dp">

        <TextView
            android:layout_width="wrap_content"
            android:layout_height="wrap_content"
            android:layout_marginBottom="12dp"
            android:text="CÀI ĐẶT"
            android:textColor="@color/accent_cyan"
            android:textSize="13sp"
            android:letterSpacing="0.15"
            android:textStyle="bold" />

        <!-- Theo dõi nền -->
        <LinearLayout
            android:layout_width="match_parent"
            android:layout_height="wrap_content"
            android:orientation="horizontal"
            android:paddingVertical="10dp"
            android:gravity="center_vertical">

            <TextView
                android:layout_width="0dp"
                android:layout_height="wrap_content"
                android:layout_weight="1"
                android:text="Theo dõi nền"
                android:textColor="@color/text_secondary"
                android:textSize="12sp" />

            <androidx.appcompat.widget.SwitchCompat
                android:id="@+id/switch_service"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:thumbTint="@color/accent_amber"
                android:trackTint="@color/bg_card_alt" />

        </LinearLayout>

        <!-- Video mở app -->
        <LinearLayout
            android:layout_width="match_parent"
            android:layout_height="wrap_content"
            android:layout_marginBottom="14dp"
            android:background="@drawable/card_game_item"
            android:orientation="vertical"
            android:padding="14dp">

            <LinearLayout
                android:layout_width="match_parent"
                android:layout_height="wrap_content"
                android:orientation="horizontal"
                android:gravity="center_vertical">

                <TextView
                    android:layout_width="26dp"
                    android:layout_height="26dp"
                    android:background="@drawable/qspace_logo_bg"
                    android:gravity="center"
                    android:text="🎬"
                    android:textSize="12sp" />

                <TextView
                    android:layout_width="0dp"
                    android:layout_height="wrap_content"
                    android:layout_weight="1"
                    android:layout_marginStart="10dp"
                    android:text="Video mở app"
                    android:textColor="@color/text_primary"
                    android:textSize="12sp"
                    android:textStyle="bold" />

                <androidx.appcompat.widget.SwitchCompat
                    android:id="@+id/switch_intro_video_enabled"
                    android:layout_width="wrap_content"
                    android:layout_height="wrap_content"
                    android:thumbTint="@color/accent_amber"
                    android:trackTint="@color/bg_card_alt" />

            </LinearLayout>

            <TextView
                android:id="@+id/intro_video_current_name"
                android:layout_width="match_parent"
                android:layout_height="wrap_content"
                android:layout_marginTop="8dp"
                android:layout_marginBottom="12dp"
                android:text="Animation gốc"
                android:textColor="@color/text_secondary"
                android:textSize="10sp" />

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:layout_marginBottom="4dp"
                android:text="Chọn hoạt ảnh"
                android:textColor="@color/text_secondary"
                android:textSize="9sp"
                android:letterSpacing="0.1" />

            <TextView
                android:id="@+id/intro_video_ratio_hint"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:layout_marginBottom="8dp"
                android:text=""
                android:textColor="@color/accent_cyan"
                android:textSize="8sp" />

            <HorizontalScrollView
                android:layout_width="match_parent"
                android:layout_height="wrap_content"
                android:scrollbars="none">

                <LinearLayout
                    android:id="@+id/video_thumb_row"
                    android:layout_width="wrap_content"
                    android:layout_height="wrap_content"
                    android:orientation="horizontal">

                    <!-- Ô "+" thêm video mới, luôn nằm đầu tiên -->
                    <LinearLayout
                        android:id="@+id/btn_change_intro_video"
                        android:layout_width="72dp"
                        android:layout_height="72dp"
                        android:layout_marginEnd="8dp"
                        android:background="@drawable/tile_bg_inactive"
                        android:orientation="vertical"
                        android:gravity="center">

                        <TextView
                            android:layout_width="wrap_content"
                            android:layout_height="wrap_content"
                            android:text="+"
                            android:textColor="@color/accent_cyan"
                            android:textSize="26sp"
                            android:textStyle="bold" />
                    </LinearLayout>

                    <!-- Các thumbnail video đã thêm được chèn động ở đây bằng code -->

                </LinearLayout>

            </HorizontalScrollView>

            <TextView
                android:id="@+id/btn_rotate_intro_video"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:layout_marginTop="12dp"
                android:background="@drawable/panel_row_bg"
                android:paddingHorizontal="12dp"
                android:paddingVertical="7dp"
                android:text="Xoay video này: 0°"
                android:textColor="@color/accent_amber"
                android:textSize="10sp"
                android:textStyle="bold" />

        </LinearLayout>

        <!-- Trạng thái root -->
        <LinearLayout
            android:id="@+id/root_status_card"
            android:layout_width="match_parent"
            android:layout_height="wrap_content"
            android:layout_marginBottom="14dp"
            android:background="@drawable/card_game_item"
            android:orientation="horizontal"
            android:padding="10dp"
            android:gravity="center_vertical">

            <TextView
                android:id="@+id/root_status_icon"
                android:layout_width="26dp"
                android:layout_height="26dp"
                android:background="@drawable/qspace_logo_bg"
                android:gravity="center"
                android:text="?"
                android:textSize="11sp"
                android:textColor="@color/bg_deep"
                android:textStyle="bold" />

            <TextView
                android:id="@+id/root_status_title"
                android:layout_width="0dp"
                android:layout_height="wrap_content"
                android:layout_weight="1"
                android:layout_marginStart="10dp"
                android:text="Đang quét root..."
                android:textColor="@color/text_primary"
                android:textSize="11sp" />

            <TextView
                android:id="@+id/root_status_action"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:background="@drawable/panel_row_bg"
                android:paddingHorizontal="10dp"
                android:paddingVertical="6dp"
                android:text="Quét"
                android:textColor="@color/accent_cyan"
                android:textSize="10sp"
                android:textStyle="bold" />

        </LinearLayout>

        <!-- Đa nhiệm nhanh -->
        <TextView
            android:layout_width="wrap_content"
            android:layout_height="wrap_content"
            android:layout_marginBottom="6dp"
            android:text="ĐA NHIỆM NHANH"
            android:textColor="@color/text_secondary"
            android:textSize="9sp"
            android:letterSpacing="0.15" />

        <LinearLayout
            android:layout_width="match_parent"
            android:layout_height="wrap_content"
            android:orientation="horizontal"
            android:gravity="center_vertical">

            <HorizontalScrollView
                android:layout_width="0dp"
                android:layout_height="wrap_content"
                android:layout_weight="1"
                android:scrollbars="none">

                <LinearLayout
                    android:id="@+id/quick_apps_row"
                    android:layout_width="wrap_content"
                    android:layout_height="wrap_content"
                    android:orientation="horizontal" />

            </HorizontalScrollView>

            <TextView
                android:id="@+id/btn_add_quick_app"
                android:layout_width="34dp"
                android:layout_height="34dp"
                android:background="@drawable/tile_bg_inactive"
                android:gravity="center"
                android:text="+"
                android:textColor="@color/accent_cyan"
                android:textSize="20sp"
                android:textStyle="bold" />

        </LinearLayout>

    </LinearLayout>

</ScrollView>
QSPACE_EOF

mkdir -p "$(dirname app/src/main/res/layout/sidebar_panel.xml)"
cat > app/src/main/res/layout/sidebar_panel.xml << 'QSPACE_EOF'
<?xml version="1.0" encoding="utf-8"?>
<ScrollView xmlns:android="http://schemas.android.com/apk/res/android"
    android:layout_width="match_parent"
    android:layout_height="wrap_content"
    android:maxHeight="560dp"
    android:scrollbars="none">

<LinearLayout
    android:layout_width="match_parent"
    android:layout_height="wrap_content"
    android:background="@drawable/sidebar_panel_bg"
    android:orientation="vertical"
    android:padding="16dp">

    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:orientation="horizontal"
        android:gravity="center_vertical">

        <TextView
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:text="QSPACE"
            android:textColor="@color/accent_cyan"
            android:textSize="13sp"
            android:letterSpacing="0.15"
            android:textStyle="bold" />

        <TextView
            android:id="@+id/header_time"
            android:layout_width="wrap_content"
            android:layout_height="wrap_content"
            android:text="--:--"
            android:textColor="@color/text_primary"
            android:textSize="11sp"
            android:layout_marginEnd="8dp" />

        <TextView
            android:id="@+id/header_battery"
            android:layout_width="wrap_content"
            android:layout_height="wrap_content"
            android:text="--%"
            android:textColor="@color/text_primary"
            android:textSize="11sp"
            android:layout_marginEnd="10dp" />

        <TextView
            android:id="@+id/btn_close_panel"
            android:layout_width="22dp"
            android:layout_height="22dp"
            android:text="✕"
            android:gravity="center"
            android:textColor="@color/text_secondary"
            android:textSize="13sp" />
    </LinearLayout>

    <!-- Thanh trạng thái CPU% trực tiếp trong panel, giống GameTurbo thật -->
    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:layout_marginTop="10dp"
        android:orientation="horizontal">

        <LinearLayout
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="6dp"
            android:background="@drawable/panel_row_bg"
            android:orientation="horizontal"
            android:gravity="center"
            android:paddingVertical="6dp">

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="CPU "
                android:textColor="@color/text_secondary"
                android:textSize="11sp" />

            <TextView
                android:id="@+id/cpu_usage_text"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="--%"
                android:textColor="@color/accent_cyan"
                android:textSize="11sp"
                android:textStyle="bold" />
        </LinearLayout>

        <LinearLayout
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="6dp"
            android:background="@drawable/panel_row_bg"
            android:orientation="horizontal"
            android:gravity="center"
            android:paddingVertical="6dp">

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="GPU "
                android:textColor="@color/text_secondary"
                android:textSize="11sp" />

            <TextView
                android:id="@+id/gpu_usage_text"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="--%"
                android:textColor="@color/accent_amber"
                android:textSize="11sp"
                android:textStyle="bold" />
        </LinearLayout>

        <LinearLayout
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:background="@drawable/panel_row_bg"
            android:orientation="horizontal"
            android:gravity="center"
            android:paddingVertical="6dp">

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="RAM "
                android:textColor="@color/text_secondary"
                android:textSize="11sp" />

            <TextView
                android:id="@+id/ram_free_text"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="--"
                android:textColor="@color/accent_cyan"
                android:textSize="11sp"
                android:textStyle="bold" />
        </LinearLayout>

    </LinearLayout>

    <!-- Chế độ hiệu năng: 3 ô vuông ngang hàng, kiểu HyperOS -->
    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:layout_marginTop="14dp"
        android:orientation="horizontal">

        <LinearLayout
            android:id="@+id/btn_balanced"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="6dp"
            android:background="@drawable/tile_bg_active"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="12dp">

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="⚖️"
                android:textSize="20sp" />

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:layout_marginTop="4dp"
                android:text="Cân bằng"
                android:textColor="@color/text_primary"
                android:textSize="10sp" />

            <TextView
                android:id="@+id/check_balanced"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text=""
                android:textColor="@color/accent_amber"
                android:textSize="9sp"
                android:textStyle="bold" />
        </LinearLayout>

        <LinearLayout
            android:id="@+id/btn_perf"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="6dp"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="12dp">

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="⚡"
                android:textSize="20sp" />

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:layout_marginTop="4dp"
                android:text="Hiệu năng"
                android:textColor="@color/text_primary"
                android:textSize="10sp" />

            <TextView
                android:id="@+id/check_perf"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text=""
                android:textColor="@color/accent_amber"
                android:textSize="9sp"
                android:textStyle="bold" />
        </LinearLayout>

        <LinearLayout
            android:id="@+id/btn_battery"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="12dp">

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text="🔋"
                android:textSize="20sp" />

            <TextView
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:layout_marginTop="4dp"
                android:text="Tiết kiệm"
                android:textColor="@color/text_primary"
                android:textSize="10sp" />

            <TextView
                android:id="@+id/check_battery"
                android:layout_width="wrap_content"
                android:layout_height="wrap_content"
                android:text=""
                android:textColor="@color/accent_amber"
                android:textSize="9sp"
                android:textStyle="bold" />
        </LinearLayout>

    </LinearLayout>

    <TextView
        android:id="@+id/feedback_text"
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:layout_marginTop="8dp"
        android:gravity="center"
        android:text=""
        android:textSize="11sp"
        android:textColor="@color/text_secondary" />


    <TextView
        android:layout_width="wrap_content"
        android:layout_height="wrap_content"
        android:layout_marginTop="14dp"
        android:text="TIỆN ÍCH"
        android:textColor="@color/text_secondary"
        android:textSize="10sp"
        android:letterSpacing="0.15" />

    <!-- Lưới tiện ích 4 ô 1 hàng, gọn theo kiểu HyperOS -->
    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:layout_marginTop="8dp"
        android:orientation="horizontal">

        <LinearLayout
            android:id="@+id/row_dnd"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="5dp"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="8dp">

            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:text="🔕" android:textSize="16sp" />
            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:layout_marginTop="2dp" android:text="Chặn TB"
                android:textColor="@color/text_primary" android:textSize="8sp" />
            <TextView android:id="@+id/dnd_state" android:layout_width="wrap_content"
                android:layout_height="wrap_content" android:text="Tắt"
                android:textColor="@color/text_secondary" android:textSize="7sp" />
        </LinearLayout>

        <LinearLayout
            android:id="@+id/row_touchlock"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="5dp"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="8dp">

            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:text="🔒" android:textSize="16sp" />
            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:layout_marginTop="2dp" android:text="Khóa góc"
                android:textColor="@color/text_primary" android:textSize="8sp" />
            <TextView android:id="@+id/touchlock_state" android:layout_width="wrap_content"
                android:layout_height="wrap_content" android:text="Tắt"
                android:textColor="@color/text_secondary" android:textSize="7sp" />
        </LinearLayout>

        <LinearLayout
            android:id="@+id/row_callblock"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="5dp"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="8dp">

            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:text="📵" android:textSize="16sp" />
            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:layout_marginTop="2dp" android:text="Chặn gọi"
                android:textColor="@color/text_primary" android:textSize="8sp" />
            <TextView android:id="@+id/callblock_state" android:layout_width="wrap_content"
                android:layout_height="wrap_content" android:text="Tắt"
                android:textColor="@color/text_secondary" android:textSize="7sp" />
        </LinearLayout>

        <LinearLayout
            android:id="@+id/row_wifi"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="8dp">

            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:text="📶" android:textSize="16sp" />
            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:layout_marginTop="2dp" android:text="WiFi"
                android:textColor="@color/text_primary" android:textSize="8sp" />
            <TextView android:id="@+id/wifi_state" android:layout_width="wrap_content"
                android:layout_height="wrap_content" android:text="Tắt"
                android:textColor="@color/text_secondary" android:textSize="7sp" />
        </LinearLayout>

    </LinearLayout>

    <LinearLayout
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:layout_marginTop="6dp"
        android:orientation="horizontal">

        <LinearLayout
            android:id="@+id/row_clear_ram"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="5dp"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="8dp">

            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:text="🧹" android:textSize="16sp" />
            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:layout_marginTop="2dp" android:text="Dọn RAM"
                android:textColor="@color/text_primary" android:textSize="8sp" />
            <TextView android:id="@+id/clear_ram_state" android:layout_width="wrap_content"
                android:layout_height="wrap_content" android:text=""
                android:textColor="@color/text_secondary" android:textSize="7sp" />
        </LinearLayout>
        <LinearLayout
            android:id="@+id/row_screen_off"
            android:layout_width="0dp"
            android:layout_height="wrap_content"
            android:layout_weight="1"
            android:layout_marginEnd="5dp"
            android:background="@drawable/tile_bg_inactive"
            android:orientation="vertical"
            android:gravity="center"
            android:paddingVertical="8dp">

            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:text="🌑" android:textSize="16sp" />
            <TextView android:layout_width="wrap_content" android:layout_height="wrap_content"
                android:layout_marginTop="2dp" android:text="Tắt màn hình"
                android:textColor="@color/text_primary" android:textSize="8sp" />
            <TextView android:id="@+id/screen_off_state" android:layout_width="wrap_content"
                android:layout_height="wrap_content" android:text=""
                android:textColor="@color/text_secondary" android:textSize="7sp" />
        </LinearLayout>
        <LinearLayout
            android:layout_width="0dp" android:layout_height="wrap_content" android:layout_weight="1"
            android:paddingVertical="8dp" />

    </LinearLayout>

    <TextView
        android:layout_width="wrap_content"
        android:layout_height="wrap_content"
        android:layout_marginTop="14dp"
        android:text="ĐA NHIỆM NHANH"
        android:textColor="@color/text_secondary"
        android:textSize="10sp"
        android:letterSpacing="0.15" />

    <HorizontalScrollView
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:layout_marginTop="8dp"
        android:scrollbars="none">

        <LinearLayout
            android:id="@+id/multitask_dock_container"
            android:layout_width="wrap_content"
            android:layout_height="wrap_content"
            android:orientation="horizontal"
            android:gravity="center_vertical" />

    </HorizontalScrollView>

</LinearLayout>
</ScrollView>
QSPACE_EOF

echo "Xong. git status:"
git status
rm -- "$0"
