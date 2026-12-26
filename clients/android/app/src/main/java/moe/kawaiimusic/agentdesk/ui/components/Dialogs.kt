package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/** 入力不足などの案内（PWA の `AlertModal`）。`message` が空なら出さない。 */
@Composable
fun AlertModal(message: String, onDismiss: () -> Unit, title: String = "入力内容を確認してください") {
    if (message.isEmpty()) return
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(message) },
        confirmButton = { TextButton(onClick = onDismiss) { Text("OK") } },
        containerColor = AgentColors.Surface1,
    )
}

/** 取り消せない操作の確認。 */
@Composable
fun ConfirmDialog(message: String, confirmLabel: String, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        text = { Text(message) },
        confirmButton = { TextButton(onClick = onConfirm) { Text(confirmLabel, color = AgentColors.Error) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("キャンセル") } },
        containerColor = AgentColors.Surface1,
    )
}
