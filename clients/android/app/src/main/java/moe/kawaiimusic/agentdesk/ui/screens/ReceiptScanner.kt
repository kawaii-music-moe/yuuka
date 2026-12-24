package moe.kawaiimusic.agentdesk.ui.screens

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.ReceiptLong
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ReceiptDraft
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.RECEIPT_MIME_TYPES
import moe.kawaiimusic.agentdesk.util.attempt
import moe.kawaiimusic.agentdesk.util.describeLocalFile
import moe.kawaiimusic.agentdesk.util.prepareReceiptImage
import moe.kawaiimusic.agentdesk.util.receiptPhotoDir

/** レシート画像を選ぶ（撮る）と読み取り、下書きを返す（登録はしない）。`filled` の間は「入力しました」の案内を出す。 */
@Composable
internal fun ReceiptScanner(gateway: AgentGateway, filled: Boolean, onScanned: (ReceiptDraft) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var scanning by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var photoUri by rememberSaveable { mutableStateOf<String?>(null) }

    fun scan(uri: Uri) {
        val file = describeLocalFile(context.contentResolver, uri)
        // 拡張子だけで形式が分からない端末もあるため、画像以外と判定できたときだけ断り、残りはサーバーの判定に任せる。
        if (file.mimeType.startsWith("image/") && file.mimeType.lowercase() !in RECEIPT_MIME_TYPES) {
            error = "PNG・JPEG・WebP・HEIC・GIF の画像を選んでください。"
            return
        }
        scanning = true
        error = ""
        scope.launch {
            try {
                attempt(onFailure = { error = (it as? ApiException)?.serverMessage ?: "レシートを読み取れませんでした。もう一度お試しください。" }) {
                    val image = withContext(Dispatchers.IO) { prepareReceiptImage(context.contentResolver, file) }
                    onScanned(gateway.scanReceipt(image))
                }
            } finally {
                scanning = false
            }
        }
    }

    val pick = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri -> if (uri != null) scan(uri) }
    val capture = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val uri = photoUri
        if (ok && uri != null) scan(Uri.parse(uri))
    }

    fun takePhoto() {
        val dir = receiptPhotoDir(context).apply { mkdirs() }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", File(dir, "receipt-${System.currentTimeMillis()}.jpg"))
        photoUri = uri.toString()
        capture.launch(uri)
    }

    Column(
        Modifier
            .padding(top = 24.dp)
            .fillMaxWidth()
            .border(1.dp, AgentColors.Line, RoundedCornerShape(4.dp))
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text("レシートから記録", fontSize = 14.sp, fontWeight = FontWeight.Bold)
        Text("レシートの写真を選ぶと、読み取った内容を下の入力欄に入れます。", fontSize = 12.sp, color = AgentColors.TextMedium)
        when {
            error.isNotEmpty() -> ErrorText(error)
            filled -> Text("読み取った内容を下の欄に入力しました。確認・修正してから「登録」を押してください。", fontSize = 12.sp, color = MaterialTheme.colorScheme.primary)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = { pick.launch("image/*") }, enabled = !scanning) {
                Icon(Icons.Outlined.ReceiptLong, contentDescription = null, modifier = Modifier.size(18.dp))
                Text(if (scanning) "読み取り中…" else "レシート画像を選択", modifier = Modifier.padding(start = 4.dp))
            }
            OutlinedButton(onClick = ::takePhoto, enabled = !scanning) {
                Icon(Icons.Outlined.PhotoCamera, contentDescription = null, modifier = Modifier.size(18.dp))
                Text("撮影する", modifier = Modifier.padding(start = 4.dp))
            }
        }
    }
}
