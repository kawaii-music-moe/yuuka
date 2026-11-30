package moe.kawaiimusic.agentdesk.data

import kotlinx.coroutines.delay
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.jsonObject

/*
 * ログイン（OAuth デバイスフロー・RFC 8628 型）。デスクトップクライアント（clients/desktop/src/net/auth.rs）と同じ
 * サーバー API（crates/yuuka-auth/src/device_auth.rs）を使う。
 *
 * 1. POST /api/auth/device/code      → user_code / verification_uri_complete / interval
 * 2. ブラウザで verification_uri_complete を開き、共有ログイン（/manage/login）→ 承認
 * 3. POST /api/auth/device/token をポーリング → authorization_pending / slow_down / access_token
 * 4. access_token を [TokenStore] へ保存し、以後 Bearer で `/api/client/...` を呼ぶ
 */

@Serializable
data class DeviceCodeRequest(val client: String, val device_name: String? = null)

@Serializable
data class DeviceCode(
    val device_code: String,
    val user_code: String,
    val verification_uri: String,
    val verification_uri_complete: String,
    val interval: Long,
    val expires_in: Long,
)

@Serializable
data class DeviceTokenRequest(val device_code: String)

@Serializable
data class DeviceTokenResponse(val error: String? = null, val access_token: String? = null)

class DeviceCodeExpiredException : Exception("device code expired before approval")

class DeviceAuth(private val api: ApiClient) {
    suspend fun requestCode(deviceName: String?): DeviceCode =
        api.request(
            "/api/auth/device/code",
            { AppJson.decodeFromString<DeviceCode>(it) },
            method = "POST",
            body = AppJson.encodeToString(DeviceCodeRequest(client = "android", device_name = deviceName)),
            authenticated = false,
        )

    /** 承認されるまでポーリングし、access_token を返す。`expired_token` で [DeviceCodeExpiredException]。 */
    suspend fun awaitToken(code: DeviceCode): String {
        var intervalMs = code.interval.coerceAtLeast(1) * 1000
        while (true) {
            delay(intervalMs)
            val response = try {
                api.request(
                    "/api/auth/device/token",
                    { AppJson.decodeFromString<DeviceTokenResponse>(it) },
                    method = "POST",
                    body = AppJson.encodeToString(DeviceTokenRequest(code.device_code)),
                    authenticated = false,
                )
            } catch (e: ApiException) {
                if (e.status == null) continue // 一時的な通信失敗はポーリングを続ける
                // 失効（410）等は非 2xx でも JSON 本体 `{ error }` で返る。
                e.body?.let { runCatching { AppJson.decodeFromString<DeviceTokenResponse>(it) }.getOrNull() }
                    ?: DeviceTokenResponse(error = "http_${e.status}")
            }
            response.access_token?.let { return it }
            when (response.error) {
                "authorization_pending" -> Unit
                "slow_down" -> intervalMs += 5_000
                "expired_token" -> throw DeviceCodeExpiredException()
                else -> throw ApiException("device token error: ${response.error}")
            }
        }
    }
}

/** ログアウト時に、このアプリのトークンをサーバー側で失効させる（`GET /api/devices` → `POST /api/devices/revoke`）。 */
@Serializable
private data class RevokeRequest(val id: Long)

suspend fun revokeCurrentDevice(api: ApiClient) {
    val devices = api.request("/api/devices", { AppJson.parseToJsonElement(it).jsonObject["devices"] as? JsonArray })
    val current = devices?.map { it.jsonObject }?.firstOrNull { it["current"]?.toString() == "true" } ?: return
    val id = current["id"]?.toString()?.toLongOrNull() ?: return
    api.request("/api/devices/revoke", { it }, method = "POST", body = AppJson.encodeToString(RevokeRequest(id)))
}
