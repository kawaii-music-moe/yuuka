package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** 時計のアプリの設定（この時計にだけ保存する）。 */
object WatchSettings {
    private const val PREFS = "settings"
    private const val KEY_READ_ALOUD = "read_aloud"

    private val _readAloud = MutableStateFlow(true)

    /** 返事を時計で読み上げるか（オフなら画面に出すだけ）。 */
    val readAloud: StateFlow<Boolean> = _readAloud.asStateFlow()

    /** 保存した設定を読む（アプリの起動時に 1 回）。 */
    fun load(context: Context) {
        _readAloud.value = prefs(context).getBoolean(KEY_READ_ALOUD, true)
    }

    fun setReadAloud(context: Context, on: Boolean) {
        _readAloud.value = on
        prefs(context).edit().putBoolean(KEY_READ_ALOUD, on).apply()
    }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
