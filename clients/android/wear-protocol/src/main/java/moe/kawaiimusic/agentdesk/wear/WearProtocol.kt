package moe.kawaiimusic.agentdesk.wear

import kotlinx.serialization.Serializable

/*
 * スマホ（clients/android/app）と時計（clients/android/wear）の間のメッセージ（Wearable Data Layer の
 * MessageClient・本文は JSON）。このソースは 1 つで、両方のアプリがそのままコンパイルする（各 build.gradle.kts の sourceSets）。
 *
 * スマホと時計のアプリは別々に更新されるので、片方が古いままでも通じるように変える（項目を足すときは既定値を付け、
 * 今ある項目とパスの名前は変えない）。
 *
 * Data Layer は同じパッケージ名・同じ署名鍵のアプリ同士でしか届かないので、受け取ったメッセージは
 * 自分の時計アプリからのものとして扱ってよい。時計はトークンを持たず、サーバーとのやり取りはすべてスマホが行う。
 */
object WearPaths {
    /** 時計 → スマホ: 音声で言った指示を送る（[WatchChatRequest]）。 */
    const val CHAT_SEND = "/yuuka/chat/send"

    /** スマホ → 時計: 受け付けた・失敗した（[WatchChatStatus]）。 */
    const val CHAT_STATUS = "/yuuka/chat/status"

    /** スマホ → 時計: 返事（[WatchChatReply]）。前の版の時計が [WatchChatMode.NOTIFY] で頼んだものは、スマホに通知するだけで送らない。 */
    const val CHAT_REPLY = "/yuuka/chat/reply"

    /** 時計 → スマホ: ログイン状態と選択中のエージェントを尋ねる（本文なし）。 */
    const val STATUS_REQUEST = "/yuuka/status/request"

    /** スマホ → 時計: [PhoneStatus]。問い合わせへの返事と、選択中のエージェントが変わったとき。 */
    const val STATUS = "/yuuka/status"

    /** スマホ → 時計: アラームが鳴り始めた（[WatchAlarm]）。 */
    const val ALARM_RING = "/yuuka/alarm/ring"

    /** スマホ → 時計: アラームが止まった（[WatchAlarmRef]。スマホで止めた・スヌーズした・時間切れ）。 */
    const val ALARM_STOPPED = "/yuuka/alarm/stopped"

    /** 時計 → スマホ: アラームを止める（[WatchAlarmRef]）。 */
    const val ALARM_DISMISS = "/yuuka/alarm/dismiss"

    /** 時計 → スマホ: アラームをスヌーズする（[WatchAlarmRef]）。 */
    const val ALARM_SNOOZE = "/yuuka/alarm/snooze"
}

/** スマホのアプリが Data Layer で名乗る機能名（app/src/main/res/values/wear.xml）。 */
const val CAPABILITY_PHONE = "yuuka_phone"

/** 時計のアプリが名乗る機能名（wear/src/main/res/values/wear.xml）。 */
const val CAPABILITY_WATCH = "yuuka_watch"

/** 返事の受け取り方。今の時計はいつも [CONVERSATION] で送る（読み上げるかどうかは時計だけで決め、スマホには伝えない）。 */
object WatchChatMode {
    /** 前の版の時計の「話しかける」。返事はスマホに通知し、スマホで読む（通知は時計にも転送される）。 */
    const val NOTIFY = "notify"

    /** 返事を時計に返し、時計が表示する（設定がオンなら読み上げる）。 */
    const val CONVERSATION = "conversation"
}

@Serializable
data class WatchChatRequest(val requestId: String, val text: String, val mode: String)

@Serializable
data class WatchChatStatus(val requestId: String, val state: String, val message: String? = null) {
    companion object {
        const val ACCEPTED = "accepted"
        const val ERROR = "error"
    }
}

/** `text` は表示用（Markdown のまま・長すぎれば切る）、`speech` は読み上げ用に整えた文。 */
@Serializable
data class WatchChatReply(val requestId: String, val agentName: String, val text: String, val speech: String)

/**
 * `agentName` は選択中のエージェントの名前（選ばれていなければ null）。`agentUnknown` は、サーバーにつながらないなどで
 * 選択を確かめられなかったときだけ true（それ以外は null のままにして送らない。前の版と同じ形になる）。
 */
@Serializable
data class PhoneStatus(val loggedIn: Boolean, val agentName: String? = null, val agentUnknown: Boolean? = null)

@Serializable
data class WatchAlarm(val id: Long, val time: String, val label: String, val vibrate: Boolean, val snoozeMinutes: Int)

@Serializable
data class WatchAlarmRef(val id: Long)
