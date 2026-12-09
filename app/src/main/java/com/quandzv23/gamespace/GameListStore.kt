package com.quandzv23.gamespace

import android.content.Context

/** Framework-independent game-list policy is backed by the Rust preference engine. */
object GameListStore {
    private const val STORE = 1
    private const val PACKAGES = 0

    fun getGames(context: Context): Set<String> = RustBridge.nativeGetStringSet(context, STORE, PACKAGES).toSet()
    fun addGame(context: Context, packageName: String) { RustBridge.nativeModifyStringSet(context, STORE, PACKAGES, packageName, true) }
    fun removeGame(context: Context, packageName: String) { RustBridge.nativeModifyStringSet(context, STORE, PACKAGES, packageName, false) }
    fun isGame(context: Context, packageName: String): Boolean =
        RustBridge.nativeHasStringSetValue(context, STORE, PACKAGES, packageName)
}
