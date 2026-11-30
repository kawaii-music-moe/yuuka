package moe.kawaiimusic.agentdesk.ui

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.SmartToy
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.DeviceAuth
import moe.kawaiimusic.agentdesk.data.DeviceCode
import moe.kawaiimusic.agentdesk.data.DeviceCodeExpiredException
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.openInBrowser
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/**
 * ログイン画面。PWA は共有ログイン（`/admin/login`）へリダイレクトして Cookie を得るが、ネイティブアプリは
 * デスクトップクライアントと同じデバイスフローで Bearer トークンを得る。ブラウザでは同じ共有ログイン画面を
 * 経由して承認するので、アカウント・権限は PWA と共通。
 */
@Composable
fun LoginScreen(
    deviceAuth: DeviceAuth,
    initialServer: String,
    onServerChange: (String) -> Unit,
    onToken: (String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var code by remember { mutableStateOf<DeviceCode?>(null) }
    var error by remember { mutableStateOf("") }
    var starting by remember { mutableStateOf(false) }
    var job by remember { mutableStateOf<Job?>(null) }
    var server by rememberSaveable { mutableStateOf(initialServer) }

    fun start() {
        error = ""
        try {
            onServerChange(server)
        } catch (_: IllegalArgumentException) {
            error = "サーバーの URL が正しくありません（例: https://agent.example.com）。"
            return
        }
        starting = true
        job?.cancel()
        job = scope.launch {
            try {
                val issued = deviceAuth.requestCode(deviceName = "${Build.MANUFACTURER} ${Build.MODEL}".trim())
                code = issued
                starting = false
                openInBrowser(context, issued.verification_uri_complete)
                onToken(deviceAuth.awaitToken(issued))
            } catch (e: CancellationException) {
                throw e
            } catch (e: DeviceCodeExpiredException) {
                code = null
                error = "承認の有効期限が切れました。もう一度ログインしてください。"
            } catch (e: Exception) {
                code = null
                error = "サーバーに接続できませんでした。"
            } finally {
                starting = false
            }
        }
    }

    Column(
        Modifier.fillMaxSize().padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Column(Modifier.widthIn(max = 420.dp).fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Icon(Icons.Outlined.SmartToy, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(28.dp))
                Text("Agent Desk", fontSize = 22.sp, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
            }
            val issued = code
            if (issued == null) {
                OutlinedTextField(
                    value = server,
                    onValueChange = { server = it },
                    label = { Text("サーバー") },
                    placeholder = { Text("https://agent.example.com") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth(),
                )
                Text("ブラウザで共有ログイン画面を開き、この端末を承認します。", fontSize = 14.sp, textAlign = TextAlign.Center)
                Button(onClick = ::start, enabled = !starting && server.isNotBlank(), modifier = Modifier.fillMaxWidth()) { Text("ログイン") }
            } else {
                Text("ブラウザでログインし、次のコードが表示されていることを確認して承認してください。", fontSize = 14.sp, textAlign = TextAlign.Center)
                Text(issued.user_code, fontSize = 28.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, color = MaterialTheme.colorScheme.primary)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                    Text("承認を待っています…", fontSize = 13.sp, color = AgentColors.TextMedium)
                }
                OutlinedButton(onClick = { openInBrowser(context, issued.verification_uri_complete) }, modifier = Modifier.fillMaxWidth()) {
                    Text("ブラウザをもう一度開く")
                }
                TextButton(onClick = {
                    job?.cancel()
                    code = null
                }) { Text("キャンセル") }
            }
            ErrorText(error)
        }
    }
}
