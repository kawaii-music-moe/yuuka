package moe.kawaiimusic.agentdesk.device

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat

/**
 * 端末連携の設定（端末内だけに保存）。
 *
 * - [linkEnabled]: バックグラウンドでサーバーへつなぎっぱなしにするか（通知・位置情報・エージェントからのアラームに必要）。
 * - [notifyReplies] / [notifyNotices]: 返信・お知らせを通知するか。
 * - [locationSharing]: エージェントが現在地を取得してよいか（端末の位置情報の許可とは別に、アプリでも明示的にオンにする）。
 */
class DeviceSettings(context: Context) {
    private val app = context.applicationContext
    private val prefs = app.getSharedPreferences("device", Context.MODE_PRIVATE)

    var linkEnabled: Boolean
        get() = prefs.getBoolean(KEY_LINK, true)
        set(value) = prefs.edit().putBoolean(KEY_LINK, value).apply()

    var notifyReplies: Boolean
        get() = prefs.getBoolean(KEY_REPLIES, true)
        set(value) = prefs.edit().putBoolean(KEY_REPLIES, value).apply()

    var notifyNotices: Boolean
        get() = prefs.getBoolean(KEY_NOTICES, true)
        set(value) = prefs.edit().putBoolean(KEY_NOTICES, value).apply()

    var locationSharing: Boolean
        get() = prefs.getBoolean(KEY_LOCATION, false)
        set(value) = prefs.edit().putBoolean(KEY_LOCATION, value).apply()

    /** 通知の許可を一度でも尋ねたか（勝手に何度も出さない）。 */
    var askedNotificationPermission: Boolean
        get() = prefs.getBoolean(KEY_ASKED_NOTIFY, false)
        set(value) = prefs.edit().putBoolean(KEY_ASKED_NOTIFY, value).apply()

    /** ロングポーリングのカーソル（サーバーのプロセス ID と連番）。 */
    var cursor: Pair<String, Long>?
        get() = prefs.getString(KEY_BOOT, null)?.let { it to prefs.getLong(KEY_CURSOR, 0L) }
        set(value) {
            prefs.edit().apply {
                if (value == null) remove(KEY_BOOT).remove(KEY_CURSOR) else putString(KEY_BOOT, value.first).putLong(KEY_CURSOR, value.second)
            }.apply()
        }

    /** 位置情報をバックグラウンドでも取れるか（「常に許可」。Android 9 以前は通常の許可で足りる）。 */
    fun locationPermitted(): Boolean {
        val fine = granted(Manifest.permission.ACCESS_FINE_LOCATION) || granted(Manifest.permission.ACCESS_COARSE_LOCATION)
        val background = Build.VERSION.SDK_INT < Build.VERSION_CODES.Q || granted(Manifest.permission.ACCESS_BACKGROUND_LOCATION)
        return fine && background
    }

    /** サーバーへ申告する、この端末で使える機能（`caps`）。 */
    fun capabilities(): List<String> = buildList {
        add(CAP_ALARM)
        if (locationSharing && locationPermitted()) add(CAP_LOCATION)
    }

    private fun granted(permission: String) = ContextCompat.checkSelfPermission(app, permission) == PackageManager.PERMISSION_GRANTED

    companion object {
        const val CAP_ALARM = "alarm"
        const val CAP_LOCATION = "location"
        private const val KEY_LINK = "link"
        private const val KEY_REPLIES = "replies"
        private const val KEY_NOTICES = "notices"
        private const val KEY_LOCATION = "location"
        private const val KEY_ASKED_NOTIFY = "askedNotify"
        private const val KEY_BOOT = "boot"
        private const val KEY_CURSOR = "cursor"
    }
}
