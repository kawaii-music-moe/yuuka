package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.Looper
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

/** 時計で知らせ続ける上限。スマホが自動で止める時間（10 分）に合わせ、止まった知らせが届かなくても画面と通知を残さない。 */
internal const val ALARM_LIMIT_MS = 10 * 60_000L

private const val EXTRA_ALARM = "alarm"

/**
 * アラームの情報を Intent に入れる。通知は時計のアプリが終了しても残るので、通知から開く画面もボタンも、
 * メモリの [WatchAlarms.ringing] に頼らず、ここに入れたものでどのアラームかを決める。
 */
internal fun Intent.putAlarm(alarm: WatchAlarm): Intent =
    putExtra(EXTRA_ALARM, WearCodec.encodeText(WatchAlarm.serializer(), alarm))

/** [putAlarm] で入れたアラーム（入っていなければ null）。 */
internal fun Intent.alarm(): WatchAlarm? =
    getStringExtra(EXTRA_ALARM)?.let { WearCodec.decodeText(WatchAlarm.serializer(), it) }

/**
 * スマホでアラーム [stoppedId] が止まったとき、時計の通知と画面を片付けるか。アプリが終了していて [ringing] が
 * 空なら、残っている通知はそのアラームのものとみなす（別のアラームが鳴っているときだけ残す）。
 */
internal fun shouldClear(ringing: WatchAlarm?, stoppedId: Long): Boolean = ringing == null || ringing.id == stoppedId

/** 鳴っているアラームに対して時計からできること。[path] でスマホへ伝える。 */
enum class AlarmAction(val path: String) {
    Dismiss(WearPaths.ALARM_DISMISS),
    Snooze(WearPaths.ALARM_SNOOZE),
}

/**
 * スマホで鳴っているアラームを時計でも知らせる（振動・全画面・通知の「停止」「スヌーズ」）。
 *
 * スマホが鳴らし始めると [start]、スマホで止まると [stopped]、時計で止めると [resolve]（スマホへも送る）。
 * どれも起きなければ [ALARM_LIMIT_MS] で片付ける。
 */
object WatchAlarms {
    private val _ringing = MutableStateFlow<WatchAlarm?>(null)

    /** 鳴っているアラーム（[AlarmActivity] が表示に使い、null になったら閉じる）。 */
    val ringing: StateFlow<WatchAlarm?> = _ringing.asStateFlow()

    private val handler = Handler(Looper.getMainLooper())

    fun start(context: Context, alarm: WatchAlarm) {
        val app = context.applicationContext
        ring(app, alarm)
        if (alarm.vibrate) AlarmVibrator.vibrateForAWhile(app)
        WatchNotifications.alarm(app, alarm)
        // 全画面の通知で開くが、出せない状態に備えて直接も開いてみる（バックグラウンドからは断られることがある）。
        runCatching { app.startActivity(AlarmActivity.intent(app)) }
    }

    /** スマホでアラームが止まった。 */
    fun stopped(context: Context, id: Long) {
        if (shouldClear(_ringing.value, id)) clear(context)
    }

    /**
     * 時計で [alarm] を止めた・スヌーズした。時計の振動と画面を閉じ、スマホへ伝える。伝え終えたら [done] を呼ぶ。
     * どのアラームか分からない（null）ときも、スマホに届かなかったときと同じ案内を出す（黙って通知だけ消さない）。
     */
    fun resolve(context: Context, action: AlarmAction, alarm: WatchAlarm?, done: () -> Unit = {}) {
        val app = context.applicationContext
        clear(app)
        val finish = { sent: Boolean ->
            if (!sent) WatchNotifications.error(app, "スマホに届きませんでした。スマホのアラームを止めてください。")
            done()
        }
        if (alarm == null) {
            finish(false)
        } else {
            PhoneLink.sendDetached(app, action.path, WearCodec.encode(WatchAlarmRef.serializer(), WatchAlarmRef(alarm.id)), finish)
        }
    }

    /** アプリが終了したあとに通知から画面が開かれたとき、通知に入れておいたアラームから戻す。 */
    fun restore(context: Context, alarm: WatchAlarm) {
        if (_ringing.value == null) ring(context.applicationContext, alarm)
    }

    private fun ring(app: Context, alarm: WatchAlarm) {
        _ringing.value = alarm
        handler.removeCallbacksAndMessages(null)
        handler.postDelayed({ clear(app) }, ALARM_LIMIT_MS)
    }

    private fun clear(context: Context) {
        handler.removeCallbacksAndMessages(null)
        _ringing.value = null
        AlarmVibrator.cancel(context)
        WatchNotifications.cancelAlarm(context)
    }
}
