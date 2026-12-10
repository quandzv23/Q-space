package com.quandzv23.gamespace

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build

/**
 * Tự khởi động GameWatcherService ngay khi máy vừa khởi động xong, KHÔNG cần mở app —
 * bật theo mặc định sau lần mở Q-space đầu tiên; người dùng vẫn có thể tắt nhận diện tự động
 * trong Cài đặt. Các quyền Usage Access và hiển thị trên ứng dụng khác vẫn phải được cấp.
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
