package moe.kawaiimusic.agentdesk.alarm

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import moe.kawaiimusic.agentdesk.MainActivity
import moe.kawaiimusic.agentdesk.data.AppJson
import java.time.ZonedDateTime

/**
 * アラームの保存と AlarmManager への登録（端末内だけ。サーバーには保存しない）。
 *
 * 変更はすべてここを通し、保存と同時に登録し直す。画面は [alarms] を購読する。
 * アプリ画面・FCM で起こされたときの処理（エージェントからの登録）・鳴動サービスから同時に呼ばれるので、操作は同期する。
 */
class AlarmStore private constructor(private val context: Context) {
    private val prefs = context.getSharedPreferences("alarms", Context.MODE_PRIVATE)
    private val _alarms = MutableStateFlow(load())
    val alarms: StateFlow<List<Alarm>> = _alarms.asStateFlow()

    fun get(id: Long): Alarm? = _alarms.value.firstOrNull { it.id == id }

    /** 新しいアラームを足す（`id` は採番する）。 */
    @Synchronized
    fun add(alarm: Alarm): Alarm {
        val id = (_alarms.value.maxOfOrNull { it.id } ?: 0L) + 1
        val created = alarm.copy(id = id)
        save(_alarms.value + created)
        schedule(created)
        return created
    }

    @Synchronized
    fun update(alarm: Alarm) {
        if (_alarms.value.none { it.id == alarm.id }) return
        save(_alarms.value.map { if (it.id == alarm.id) alarm else it })
        schedule(alarm)
    }

    @Synchronized
    fun delete(id: Long): Boolean {
        val found = _alarms.value.firstOrNull { it.id == id } ?: return false
        cancel(found.id)
        save(_alarms.value.filterNot { it.id == id })
        return true
    }

    /** 全アラームを登録し直す（再起動・時刻やタイムゾーンの変更・アプリの更新のあと）。 */
    @Synchronized
    fun rescheduleAll() {
        // 再起動中に過ぎた 1 回だけのアラームは鳴らせないので、オフにする。
        val now = ZonedDateTime.now()
        val refreshed = _alarms.value.map { a ->
            if (a.enabled && !a.repeating && a.nextTrigger(now) == null) a.copy(enabled = false, snoozedUntil = null) else a
        }
        if (refreshed != _alarms.value) save(refreshed)
        refreshed.forEach(::schedule)
    }

    fun nextTrigger(alarm: Alarm): Long? = alarm.nextTrigger(ZonedDateTime.now())

    private fun schedule(alarm: Alarm) {
        val at = nextTrigger(alarm)
        if (at == null) {
            cancel(alarm.id)
            return
        }
        val manager = context.getSystemService(AlarmManager::class.java) ?: return
        val operation = ringIntent(alarm.id)
        val show = PendingIntent.getActivity(
            context,
            alarm.id.toInt(),
            Intent(context, MainActivity::class.java).putExtra(MainActivity.EXTRA_OPEN, MainActivity.OPEN_ALARMS),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        try {
            // setAlarmClock は Doze 中でも定刻に鳴り、ステータスバーに次のアラームが出る（アラームアプリの標準）。
            manager.setAlarmClock(AlarmManager.AlarmClockInfo(at, show), operation)
        } catch (_: SecurityException) {
            // 正確なアラームが許可されていない端末（Android 12 で取り消された等）。多少ずれても鳴らす。
            manager.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, operation)
        }
    }

    private fun cancel(id: Long) {
        context.getSystemService(AlarmManager::class.java)?.cancel(ringIntent(id))
    }

    private fun ringIntent(id: Long): PendingIntent = PendingIntent.getBroadcast(
        context,
        id.toInt(),
        Intent(context, AlarmReceiver::class.java).setAction(AlarmReceiver.ACTION_RING).putExtra(AlarmReceiver.EXTRA_ID, id),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    private fun load(): List<Alarm> = prefs.getString(KEY_LIST, null)
        ?.let { runCatching { AppJson.decodeFromString<List<Alarm>>(it) }.getOrNull() }
        .orEmpty()

    private fun save(list: List<Alarm>) {
        val sorted = list.sortedWith(compareBy({ it.hour }, { it.minute }, { it.id }))
        prefs.edit().putString(KEY_LIST, AppJson.encodeToString(sorted)).apply()
        _alarms.value = sorted
    }

    /** 正確なアラームを予約できるか（できなければ設定画面へ案内する）。 */
    fun canScheduleExact(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
            context.getSystemService(AlarmManager::class.java)?.canScheduleExactAlarms() == true

    companion object {
        private const val KEY_LIST = "list"

        @Volatile
        private var instance: AlarmStore? = null

        fun get(context: Context): AlarmStore = instance ?: synchronized(this) {
            instance ?: AlarmStore(context.applicationContext).also { instance = it }
        }
    }
}
