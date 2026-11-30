package moe.kawaiimusic.agentdesk.ui.components

import android.app.DownloadManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.widget.Toast
import androidx.browser.customtabs.CustomTabsIntent

/** 外部 URL（共有ログイン・Google 連携・管理画面）を Custom Tab（無ければ既定ブラウザ）で開く。 */
fun openInBrowser(context: Context, url: String) {
    val uri = Uri.parse(url)
    try {
        CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, uri)
    } catch (_: Exception) {
        try {
            context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (_: Exception) {
            Toast.makeText(context, "ブラウザを開けませんでした。", Toast.LENGTH_SHORT).show()
        }
    }
}

/**
 * 認証必須のチャット添付をダウンロードする（PWA の `<a download>` 相当）。DownloadManager は独自に通信するため
 * Bearer ヘッダーを明示的に付ける（URL は同一オリジンのみ）。Android 10 未満はストレージ権限が要らない
 * アプリ専用ディレクトリへ保存する。
 */
fun downloadAttachment(context: Context, url: String, fileName: String, mimeType: String, token: String?) {
    val request = DownloadManager.Request(Uri.parse(url))
        .setTitle(fileName)
        .setMimeType(mimeType)
        .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
    if (token != null) request.addRequestHeader("Authorization", "Bearer $token")
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        request.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, fileName)
    } else {
        request.setDestinationInExternalFilesDir(context, Environment.DIRECTORY_DOWNLOADS, fileName)
    }
    try {
        context.getSystemService(DownloadManager::class.java).enqueue(request)
        Toast.makeText(context, "ダウンロードを開始しました。", Toast.LENGTH_SHORT).show()
    } catch (_: Exception) {
        Toast.makeText(context, "ダウンロードできませんでした。", Toast.LENGTH_SHORT).show()
    }
}
