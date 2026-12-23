package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import moe.kawaiimusic.agentdesk.wear.WatchAlarm
import moe.kawaiimusic.agentdesk.wear.WatchAlarmRef
import moe.kawaiimusic.agentdesk.wear.WearCodec
import moe.kawaiimusic.agentdesk.wear.WearPaths

/** 画面と通知に出すアラームの名前（名前が無ければ「アラーム」）。 */
internal val WatchAlarm.displayLabel: String
    get() = label.ifBlank { "アラーム" }

/** 鳴っているアラームに対して時計からできること。[path] でスマホへ伝える。 */
enum class AlarmAction(val path: String) {
    Dismiss(WearPaths.ALARM_DISMISS),
    Snooze(WearPaths.ALARM_SNOOZE),
}

/**
 * スマホで鳴っているアラームを時計でも知らせる（振動・全画面・通知の「停止」「スヌーズ」）。
 *
 * スマホが鳴らし始めると [start]、スマホで止まると [stopped]、時計で止めると [resolve]（スマホへも送る）。
 */
object WatchAlarms {
    private val _ringing = MutableStateFlow<WatchAlarm?>(null)

    /** 鳴っているアラーム（[AlarmActivity] が表示に使い、null になったら閉じる）。 */
    val ringing: StateFlow<WatchAlarm?> = _ringing.asStateFlow()

    fun start(context: Context, alarm: WatchAlarm) {
        val app = context.applicationContext
        _ringing.value = alarm
        if (alarm.vibrate) AlarmVibrator.vibrateForAWhile(app)
        WatchNotifications.alarm(app, alarm)
        // 全画面の通知で開くが、出せない状態に備えて直接も開いてみる（バックグラウンドからは断られることがある）。
        runCatching { app.startActivity(AlarmActivity.intent(app)) }
    }

    /** スマホでアラームが止まった。 */
    fun stopped(context: Context, id: Long) {
        if (_ringing.value?.id == id) clear(context)
    }

    /** 時計で止めた・スヌーズした。時計の振動と画面を閉じ、スマホへ伝える。伝え終えたら [done] を呼ぶ。 */
    fun resolve(context: Context, action: AlarmAction, done: () -> Unit = {}) {
        val alarm = _ringing.value
        clear(context)
        if (alarm == null) {
            done()
            return
        }
        val app = context.applicationContext
        PhoneLink.sendDetached(app, action.path, WearCodec.encode(WatchAlarmRef.serializer(), WatchAlarmRef(alarm.id))) { sent ->
            if (!sent) WatchNotifications.error(app, "スマホに届きませんでした。スマホのアラームを止めてください。")
            done()
        }
    }

    /** 画面が出ていない状態（全画面の通知から）で開かれたときに、通知の中身から戻す。 */
    fun restore(alarm: WatchAlarm) {
        if (_ringing.value == null) _ringing.value = alarm
    }

    private fun clear(context: Context) {
        _ringing.value = null
        AlarmVibrator.cancel(context)
        WatchNotifications.cancelAlarm(context)
    }
}
