package moe.kawaiimusic.agentdesk.watch

import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json

/** スマホとのメッセージ（WearProtocol.kt）の JSON。スマホ側が新しくても読めるよう、知らない項目は無視する。 */
private val WatchJson = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
    encodeDefaults = true
}

internal fun <T> encodeText(serializer: KSerializer<T>, value: T): String = WatchJson.encodeToString(serializer, value)

/** 読めない内容なら null。 */
internal fun <T> decodeText(serializer: KSerializer<T>, json: String): T? =
    runCatching { WatchJson.decodeFromString(serializer, json) }.getOrNull()

internal fun <T> encode(serializer: KSerializer<T>, value: T): ByteArray =
    encodeText(serializer, value).toByteArray(Charsets.UTF_8)

/** 読めない内容なら null。 */
internal fun <T> decode(serializer: KSerializer<T>, data: ByteArray): T? =
    decodeText(serializer, String(data, Charsets.UTF_8))
