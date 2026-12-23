package moe.kawaiimusic.agentdesk.wear

import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json

/** スマホと時計のメッセージ（WearProtocol.kt）の JSON の変換。 */
internal object WearCodec {
    /** 片方のアプリだけが新しくても読めるよう、知らない項目は無視する。 */
    private val format = Json {
        ignoreUnknownKeys = true
        explicitNulls = false
        encodeDefaults = true
    }

    fun <T> encodeText(serializer: KSerializer<T>, value: T): String = format.encodeToString(serializer, value)

    /** 読めない内容なら null。 */
    fun <T> decodeText(serializer: KSerializer<T>, json: String): T? =
        runCatching { format.decodeFromString(serializer, json) }.getOrNull()

    fun <T> encode(serializer: KSerializer<T>, value: T): ByteArray =
        encodeText(serializer, value).toByteArray(Charsets.UTF_8)

    /** 読めない内容なら null。 */
    fun <T> decode(serializer: KSerializer<T>, data: ByteArray): T? =
        decodeText(serializer, String(data, Charsets.UTF_8))
}
