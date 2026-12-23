package moe.kawaiimusic.agentdesk.ui.components

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings

/** 端末の設定で、このアプリの画面（許可の一覧など）を開く。開けない端末では何もしない。 */
fun openAppSettings(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}
