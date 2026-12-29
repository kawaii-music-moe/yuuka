package moe.kawaiimusic.agentdesk.ui.components

import android.content.ActivityNotFoundException
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import java.io.File
import moe.kawaiimusic.agentdesk.util.cameraPhotoDir
import moe.kawaiimusic.agentdesk.util.deleteOldFiles

/** 撮影できるカメラのアプリが無いときの案内。 */
const val NO_CAMERA_MESSAGE = "写真を撮れるカメラのアプリが見つかりませんでした。"

/**
 * カメラのアプリで写真を 1 枚撮り、撮れたら [onTaken] に渡す（返す関数を呼ぶと撮影を始める）。
 * 写真は [cameraPhotoDir] に保存する。カメラのアプリに撮ってもらうので、CAMERA の許可は要らない。
 * 撮影中にアプリが閉じられても、戻ってきたときに受け取れるように保存先を覚えておく。
 */
@Composable
fun rememberTakePhoto(prefix: String, onError: (String) -> Unit, onTaken: (Uri) -> Unit): () -> Unit {
    val context = LocalContext.current
    var pending by rememberSaveable { mutableStateOf<String?>(null) }
    val capture = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val path = pending
        pending = null
        if (path == null) return@rememberLauncherForActivityResult
        val file = File(path)
        // 撮らずに戻ったときは、空のファイルが残らないようにする。
        if (ok && file.length() > 0) {
            onTaken(FileProvider.getUriForFile(context, "${context.packageName}.files", file))
        } else {
            file.delete()
        }
    }
    return {
        val dir = cameraPhotoDir(context).apply { mkdirs() }
        deleteOldFiles(dir, System.currentTimeMillis())
        val file = File(dir, "$prefix-${System.currentTimeMillis()}.jpg")
        pending = file.path
        try {
            capture.launch(FileProvider.getUriForFile(context, "${context.packageName}.files", file))
        } catch (_: ActivityNotFoundException) {
            pending = null
            onError(NO_CAMERA_MESSAGE)
        }
    }
}
