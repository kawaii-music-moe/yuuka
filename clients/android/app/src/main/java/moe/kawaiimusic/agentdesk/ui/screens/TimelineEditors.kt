package moe.kawaiimusic.agentdesk.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.TIMELINE_EXPENSE_CATEGORIES
import moe.kawaiimusic.agentdesk.data.TimelinePlanBlock
import moe.kawaiimusic.agentdesk.data.TimelinePlanInput
import moe.kawaiimusic.agentdesk.data.TimelinePlanType
import moe.kawaiimusic.agentdesk.data.TimelineRecordType
import moe.kawaiimusic.agentdesk.ui.components.AlertModal
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.SelectField
import moe.kawaiimusic.agentdesk.ui.components.TimeField
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.LocalFile
import moe.kawaiimusic.agentdesk.util.describeLocalFile

/** 計画の追加・編集（`initial.id` が 0 なら追加）。日付は呼び出し側が入れる。 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TimelinePlanEditor(
    initial: TimelinePlanBlock,
    saving: Boolean,
    error: String,
    onDismiss: () -> Unit,
    onSave: (TimelinePlanInput) -> Unit,
    onDelete: (() -> Unit)?,
) {
    var type by remember { mutableStateOf(TimelinePlanType.of(initial.type)) }
    var title by remember { mutableStateOf(initial.title) }
    var start by remember { mutableStateOf(initial.startTime.orEmpty()) }
    var end by remember { mutableStateOf(initial.endTime.orEmpty()) }
    var description by remember { mutableStateOf(initial.description.orEmpty()) }
    var from by remember { mutableStateOf(initial.transitFrom.orEmpty()) }
    var to by remember { mutableStateOf(initial.transitTo.orEmpty()) }
    var line by remember { mutableStateOf(initial.transitLine.orEmpty()) }
    var validation by remember { mutableStateOf("") }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = AgentColors.Surface1,
        title = { Text(if (initial.id == 0L) "計画を追加" else "計画を編集") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    TimelinePlanType.entries.forEach { option ->
                        FilterChip(selected = type == option, onClick = { type = option }, label = { Text(option.label) })
                    }
                }
                OutlinedTextField(title, { title = it }, label = { Text("タイトル") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TimeField("開始", start, { start = it }, Modifier.weight(1f), clearable = true)
                    TimeField("終了", end, { end = it }, Modifier.weight(1f), clearable = true)
                }
                if (type == TimelinePlanType.Transit) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(from, { from = it }, label = { Text("出発地") }, singleLine = true, modifier = Modifier.weight(1f))
                        OutlinedTextField(to, { to = it }, label = { Text("到着地") }, singleLine = true, modifier = Modifier.weight(1f))
                    }
                    OutlinedTextField(line, { line = it }, label = { Text("路線（任意）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                }
                OutlinedTextField(description, { description = it }, label = { Text("メモ（任意）") }, modifier = Modifier.fillMaxWidth().heightIn(min = 80.dp))
                ErrorText(error)
                if (onDelete != null) {
                    OutlinedButton(onClick = onDelete, enabled = !saving, modifier = Modifier.fillMaxWidth()) { Text("削除", color = AgentColors.Error) }
                }
            }
        },
        confirmButton = {
            TextButton(enabled = !saving, onClick = {
                if (title.isBlank()) {
                    validation = "タイトルを入力してください。"
                    return@TextButton
                }
                val transit = type == TimelinePlanType.Transit
                onSave(
                    TimelinePlanInput(
                        date = initial.date,
                        type = type,
                        title = title.trim(),
                        startTime = start.ifBlank { null },
                        endTime = end.ifBlank { null },
                        description = description.trim().ifBlank { null },
                        transitFrom = from.trim().ifBlank { null }.takeIf { transit },
                        transitTo = to.trim().ifBlank { null }.takeIf { transit },
                        transitLine = line.trim().ifBlank { null }.takeIf { transit },
                    ),
                )
            }) { Text(if (saving) "保存中…" else "保存") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("キャンセル") } },
    )
    AlertModal(validation, onDismiss = { validation = "" })
}

/** 記録の入力内容。`file` があれば写真・動画のアップロード。 */
internal data class RecordForm(
    val type: TimelineRecordType,
    val title: String,
    val content: String,
    val location: String,
    val amount: Double?,
    val category: String,
    val file: LocalFile?,
)

/** 記録の追加（種類によって入力欄が変わる）。 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun TimelineRecordEditor(saving: Boolean, error: String, onDismiss: () -> Unit, onSave: (RecordForm) -> Unit) {
    val context = LocalContext.current
    var type by remember { mutableStateOf(TimelineRecordType.Memo) }
    var title by remember { mutableStateOf("") }
    var content by remember { mutableStateOf("") }
    var location by remember { mutableStateOf("") }
    var amount by remember { mutableStateOf("") }
    var category by remember { mutableStateOf(TIMELINE_EXPENSE_CATEGORIES.first()) }
    var file by remember { mutableStateOf<LocalFile?>(null) }
    var validation by remember { mutableStateOf("") }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) file = describeLocalFile(context.contentResolver, uri)
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = AgentColors.Surface1,
        title = { Text("記録を追加") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    TimelineRecordType.entries.forEach { option ->
                        FilterChip(selected = type == option, onClick = { type = option }, label = { Text(option.label) })
                    }
                }
                if (type == TimelineRecordType.Media) {
                    OutlinedButton(onClick = { picker.launch(arrayOf("image/*", "video/*")) }, modifier = Modifier.fillMaxWidth()) {
                        Icon(Icons.Outlined.PhotoCamera, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text(file?.name ?: "写真・動画を選ぶ", modifier = Modifier.padding(start = 6.dp), maxLines = 1)
                    }
                }
                if (type == TimelineRecordType.Expense) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedTextField(
                            amount,
                            { value -> amount = value.filter { it.isDigit() } },
                            label = { Text("金額（円）") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.weight(1f),
                        )
                        SelectField("分類", category, TIMELINE_EXPENSE_CATEGORIES, { category = it }, Modifier.weight(1f))
                    }
                }
                OutlinedTextField(title, { title = it }, label = { Text(if (type == TimelineRecordType.Expense) "内容（任意）" else "タイトル") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                if (type != TimelineRecordType.Media) {
                    OutlinedTextField(content, { content = it }, label = { Text("メモ（任意）") }, modifier = Modifier.fillMaxWidth().heightIn(min = 80.dp))
                }
                OutlinedTextField(location, { location = it }, label = { Text("場所（任意）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                ErrorText(error)
            }
        },
        confirmButton = {
            TextButton(enabled = !saving, onClick = {
                val yen = amount.toDoubleOrNull()
                validation = when {
                    type == TimelineRecordType.Media && file == null -> "写真か動画を選んでください。"
                    type == TimelineRecordType.Expense && (yen == null || yen <= 0) -> "金額を入力してください。"
                    type != TimelineRecordType.Expense && type != TimelineRecordType.Media &&
                        title.isBlank() && content.isBlank() && location.isBlank() -> "タイトルか内容を入力してください。"
                    else -> ""
                }
                if (validation.isNotEmpty()) return@TextButton
                onSave(
                    RecordForm(
                        type = type,
                        title = title.trim(),
                        content = content.trim(),
                        location = location.trim(),
                        amount = yen,
                        category = category,
                        file = file.takeIf { type == TimelineRecordType.Media },
                    ),
                )
            }) { Text(if (saving) "保存中…" else "追加") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("キャンセル") } },
    )
    AlertModal(validation, onDismiss = { validation = "" })
}
