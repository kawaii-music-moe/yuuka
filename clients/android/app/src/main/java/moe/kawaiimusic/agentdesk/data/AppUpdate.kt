package moe.kawaiimusic.agentdesk.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import moe.kawaiimusic.agentdesk.BuildConfig
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit

/** サーバーが配信している APK の情報（`/android/version.json`。PWA の設定画面と同じもの）。 */
@Serializable
data class AndroidAppInfo(val versionName: String, val versionCode: Int, val size: Long)

/**
 * アプリ内アップデート。バックエンドが静的配信する `/android/version.json` と `/android/agent-desk.apk`
 * （crates/yuuka-web/src/static_files.rs の serve_android）を使う。認証は不要なので Bearer は付けない。
 */
class AppUpdater(private val context: Context, baseUrl: String = BuildConfig.API_BASE.trimEnd('/')) {
    private val versionUrl = "$baseUrl/android/version.json"
    private val apkUrl = "$baseUrl/android/agent-desk.apk"
    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(60, TimeUnit.SECONDS)
        .build()

    val currentVersionCode: Int get() = BuildConfig.VERSION_CODE
    val currentVersionName: String get() = BuildConfig.VERSION_NAME

    /** 配信情報。APK が置かれていない（404）なら null。 */
    suspend fun fetchLatest(): AndroidAppInfo? = withContext(Dispatchers.IO) {
        http.newCall(Request.Builder().url(versionUrl).header("Cache-Control", "no-cache").build()).execute().use { res ->
            if (res.code == 404) return@withContext null
            if (!res.isSuccessful) throw IOException("version.json: ${res.code}")
            AppJson.decodeFromString(AndroidAppInfo.serializer(), res.body?.string().orEmpty())
        }
    }

    fun isNewer(info: AndroidAppInfo): Boolean = info.versionCode > currentVersionCode

    /** APK をキャッシュへ落とす。`onProgress` は 0..1。 */
    suspend fun download(onProgress: (Float) -> Unit): File = withContext(Dispatchers.IO) {
        val dir = File(context.cacheDir, "updates").apply { mkdirs() }
        val target = File(dir, "agent-desk.apk")
        val partial = File(dir, "agent-desk.apk.part")
        http.newCall(Request.Builder().url(apkUrl).build()).execute().use { res ->
            if (!res.isSuccessful) throw IOException("apk: ${res.code}")
            val body = res.body ?: throw IOException("apk: empty body")
            val total = body.contentLength()
            body.byteStream().use { input ->
                partial.outputStream().use { output ->
                    val buf = ByteArray(64 * 1024)
                    var done = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        output.write(buf, 0, n)
                        done += n
                        if (total > 0) onProgress((done.toFloat() / total).coerceIn(0f, 1f))
                    }
                }
            }
        }
        if (!partial.renameTo(target)) {
            partial.copyTo(target, overwrite = true)
            partial.delete()
        }
        target
    }

    /** 提供元不明のアプリのインストールが許可されているか（Android 8 以降はアプリごとの許可）。 */
    fun canInstall(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.O || context.packageManager.canRequestPackageInstalls()

    /** 「この提供元のアプリを許可」の設定画面。 */
    fun installPermissionIntent(): Intent =
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    /** システムのインストーラーを開く（上書き更新。署名が同じ必要がある）。 */
    fun installIntent(apk: File): Intent {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", apk)
        return Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    }
}
