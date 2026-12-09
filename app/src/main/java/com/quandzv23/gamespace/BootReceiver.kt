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

        // A reboot starts a fresh UI session regardless of whether the watcher is enabled.
        SettingsStore.setIntroPlayed(context, false)
        // Kernel sysfs settings reset during boot; the next watcher start captures a fresh baseline.
        RustBridge.nativeClearDefaultSnapshot(context)
        if (!SettingsStore.isServiceEnabled(context)) return

        val serviceIntent = Intent(context, GameWatcherService::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            context.startForegroundService(serviceIntent)
        } else {
            context.startService(serviceIntent)
        }
    }
}
