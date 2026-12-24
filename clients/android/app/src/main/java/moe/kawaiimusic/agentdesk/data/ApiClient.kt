package moe.kawaiimusic.agentdesk.data

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * 失敗応答。`serverMessage` はサーバーが返した `{ message }`（400/409/429 などユーザーに見せて良い
 * 日本語の案内文）。JSON でない / 無い場合は null。`status` が null のときは通信自体の失敗。
 */
class ApiException(
    message: String,
    val status: Int? = null,
    val serverMessage: String? = null,
    cause: Throwable? = null,
    /** 失敗応答の本文（デバイスフローの `{ error }` 解釈用）。 */
    val body: String? = null,
) : Exception(message, cause)

val AppJson = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
    encodeDefaults = true
}

private val JSON_MEDIA = "application/json".toMediaType()

/**
 * Yuuka backend への HTTP クライアント。PWA は Cookie セッションだが、ネイティブアプリは
 * デスクトップクライアントと同じ Bearer トークン（デバイスフローで取得）で認証する。
 * Bearer 付きリクエストはサーバー側 CSRF チェックの対象外（crates/yuuka-web/src/csrf.rs）。
 */
class ApiClient(
    baseUrl: String,
    private val tokenProvider: () -> String?,
    okHttp: OkHttpClient = defaultOkHttp(),
) {
    /** 接続先オリジン（`BuildConfig.API_BASE` に固定。テストではモックサーバーの URL を渡す）。 */
    val base: HttpUrl = parseBase(baseUrl)

    /** 認証ヘッダーを付ける OkHttp（画像読み込み・ダウンロードでも共有する）。 */
    val http: OkHttpClient = okHttp.newBuilder()
        .addInterceptor { chain ->
            val request = chain.request()
            val token = tokenProvider()
            // 他オリジン（外部リンクの画像等）へトークンを漏らさない。
            if (token != null && request.tag(NoAuth::class.java) == null && request.url.host == base.host && request.url.port == base.port && request.header("Authorization") == null) {
                chain.proceed(request.newBuilder().header("Authorization", "Bearer $token").build())
            } else {
                chain.proceed(request)
            }
        }
        .build()

    /** `/api/...` のような同一オリジン相対パスを絶対 URL にする。 */
    fun resolve(path: String): HttpUrl = base.resolve(path) ?: throw IllegalArgumentException("invalid path: $path")

    /**
     * 要求を送り、応答を [deserialize] で変換して返す。添付を含む本文は 10MB 近くになるので、本文と応答の変換は
     * 呼び出し元（画面の Main）ではなく Default で行う（[deserialize] も Default で呼ぶ）。
     */
    suspend fun <T> request(
        path: String,
        deserialize: (String) -> T,
        method: String = "GET",
        body: String? = null,
        authenticated: Boolean = true,
        slow: Boolean = false,
    ): T = withContext(Dispatchers.Default) {
        val builder = Request.Builder()
            .url(resolve(path))
            .header("Accept", "application/json")
            .method(method, body?.toRequestBody(JSON_MEDIA) ?: if (method == "GET") null else "".toRequestBody(JSON_MEDIA))
        if (!authenticated) builder.tag(NoAuth::class.java, NoAuth)
        val client = if (slow) slowHttp else http
        val text = client.newCall(builder.build()).await().use { response ->
            val raw = withContext(Dispatchers.IO) { response.body?.string().orEmpty() }
            if (!response.isSuccessful) throw failure(response.code, raw)
            raw
        }
        try {
            deserialize(text)
        } catch (e: Exception) {
            throw ApiException("Invalid response: ${e.message}", cause = e)
        }
    }

    /**
     * 時間のかかる処理（レシートの読み取り・サーバーでの声の生成・読み上げ）用。音声生成サーバーは
     * しばらく使わないとモデルを手放すので、最初の 1 回は準備に 10〜20 秒以上かかる。
     */
    private val slowHttp: OkHttpClient = http.newBuilder().readTimeout(180, TimeUnit.SECONDS).build()

    suspend inline fun <reified T> get(path: String): T = request(path, { AppJson.decodeFromString<T>(it) })

    /** [payload] を JSON にして送る（JSON にするのも [request] と同じく Default で行う）。 */
    suspend inline fun <reified B, reified T> send(method: String, path: String, payload: B, slow: Boolean = false): T =
        withContext(Dispatchers.Default) {
            request(path, { AppJson.decodeFromString<T>(it) }, method, AppJson.encodeToString(payload), slow = slow)
        }

    /** 本文をそのまま受け取る GET（声の話者条件など）。 */
    suspend fun requestBytes(path: String): ByteArray {
        val request = Request.Builder().url(resolve(path)).build()
        return http.newCall(request).await().use { response ->
            val bytes = withContext(Dispatchers.IO) { response.body?.bytes() ?: ByteArray(0) }
            if (!response.isSuccessful) throw failure(response.code, String(bytes, Charsets.UTF_8))
            bytes
        }
    }

    /**
     * POST して、応答を閉じずに返す（音声のように区切りごとに届く本文を順に読むため）。失敗応答は
     * [ApiException] にする。返した [OpenStream] は呼び出し側で必ず close する（別スレッドから
     * [OpenStream.cancel] すると読み込み中でも打ち切れる）。
     */
    suspend fun openStream(path: String, body: String): OpenStream {
        val request = Request.Builder().url(resolve(path)).post(body.toRequestBody(JSON_MEDIA)).build()
        val call = slowHttp.newCall(request)
        val response = call.await()
        if (!response.isSuccessful) {
            val raw = response.use { withContext(Dispatchers.IO) { it.body?.string().orEmpty() } }
            throw failure(response.code, raw)
        }
        return OpenStream(call, response)
    }

    companion object {
        fun defaultOkHttp(): OkHttpClient = OkHttpClient.Builder()
            .connectTimeout(15, TimeUnit.SECONDS)
            .readTimeout(30, TimeUnit.SECONDS)
            .build()

        /** `https://host[:port]` を受け付ける（末尾の `/` やパスは無視・スキーム省略時は https）。 */
        fun parseBase(value: String): HttpUrl {
            val trimmed = value.trim().trimEnd('/')
            val withScheme = if (trimmed.contains("://")) trimmed else "https://$trimmed"
            val url = withScheme.toHttpUrl()
            return url.newBuilder().encodedPath("/").query(null).fragment(null).build()
        }

        /** 失敗応答（非 2xx）の本文から [ApiException] を作る。 */
        private fun failure(code: Int, raw: String) = ApiException("Request failed: $code", code, readServerMessage(raw), body = raw)

        internal fun readServerMessage(raw: String): String? = try {
            AppJson.parseToJsonElement(raw).jsonObject["message"]?.jsonPrimitive?.takeIf { it.isString }?.content
        } catch (_: Exception) {
            null
        }
    }
}

/** 読み途中の応答（[ApiClient.openStream]）。 */
class OpenStream(private val call: Call, val response: Response) : java.io.Closeable {
    /** 読み込みを打ち切る（別スレッドから呼べる）。 */
    fun cancel() = call.cancel()

    override fun close() = response.close()
}

/** 認証ヘッダーを付けないリクエストの目印（デバイスフローの code/token 交換）。 */
object NoAuth

/** OkHttp の Call をコルーチンでキャンセル可能に待つ。 */
suspend fun Call.await(): Response = suspendCancellableCoroutine { cont ->
    cont.invokeOnCancellation { runCatching { cancel() } }
    enqueue(object : Callback {
        override fun onResponse(call: Call, response: Response) = cont.resume(response)
        override fun onFailure(call: Call, e: IOException) {
            if (!cont.isCancelled) cont.resumeWithException(ApiException("Network error: ${e.message}", cause = e))
        }
    })
}
