package moe.kawaiimusic.agentdesk.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.EditNote
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ChevronLeft
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.Checklist
import androidx.compose.material.icons.outlined.Payments
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.Place
import androidx.compose.material.icons.outlined.SelfImprovement
import androidx.compose.material.icons.outlined.Train
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SecondaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatFile
import moe.kawaiimusic.agentdesk.data.TIMELINE_EXPENSE_CATEGORIES
import moe.kawaiimusic.agentdesk.data.TimelineDay
import moe.kawaiimusic.agentdesk.data.TimelineMediaInput
import moe.kawaiimusic.agentdesk.data.TimelineNeighbors
import moe.kawaiimusic.agentdesk.data.TimelinePlanBlock
import moe.kawaiimusic.agentdesk.data.TimelinePlanInput
import moe.kawaiimusic.agentdesk.data.TimelinePlanType
import moe.kawaiimusic.agentdesk.data.TimelineRecord
import moe.kawaiimusic.agentdesk.data.TimelineRecordInput
import moe.kawaiimusic.agentdesk.data.TimelineRecordType
import moe.kawaiimusic.agentdesk.ui.components.AlertModal
import moe.kawaiimusic.agentdesk.ui.components.ConfirmDialog
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.MediaAttachment
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.SelectField
import moe.kawaiimusic.agentdesk.ui.components.StateText
import moe.kawaiimusic.agentdesk.ui.components.TimeField
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.LocalFile
import moe.kawaiimusic.agentdesk.util.dayToEpochMillis
import moe.kawaiimusic.agentdesk.util.describeLocalFile
import moe.kawaiimusic.agentdesk.util.epochMillisToDay
import moe.kawaiimusic.agentdesk.util.planTimeRange
import moe.kawaiimusic.agentdesk.util.prepareTimelineMedia
import moe.kawaiimusic.agentdesk.util.recordTime
import moe.kawaiimusic.agentdesk.util.timelineDayLabel
import moe.kawaiimusic.agentdesk.util.transitText
import java.time.LocalDate

/**
 * デイリータイムライン（その日の計画と記録・PWA の TimelinePage.vue と同じ）。管理画面から移した。
 * 前後の矢印は計画か記録のある日へ飛び、日付を押すと任意の日を選べる。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TimelineScreen(gateway: AgentGateway, resolveUrl: (String) -> String, token: () -> String?) {
    val today = remember { LocalDate.now().toString() }
    var day by rememberSaveable { mutableStateOf(today) }
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var data by remember { mutableStateOf(TimelineDay()) }
    var neighbors by remember { mutableStateOf(TimelineNeighbors()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf("") }
    var reload by remember { mutableIntStateOf(0) }
    var picking by remember { mutableStateOf(false) }
    // 計画の編集（追加は id 0 の空の計画）。
    var editingPlan by remember { mutableStateOf<TimelinePlanBlock?>(null) }
    var addingRecord by remember { mutableStateOf(false) }
    var saving by remember { mutableStateOf(false) }
    var saveError by remember { mutableStateOf("") }
    var deleting by remember { mutableStateOf<Pair<Boolean, Long>?>(null) } // (計画か, id)
    var actionError by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    LaunchedEffect(day, reload) {
        loading = true
        error = ""
        try {
            data = gateway.getTimelineDay(day)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = "タイムラインを取得できません。"
        } finally {
            loading = false
        }
    }
    LaunchedEffect(day) {
        neighbors = TimelineNeighbors()
        neighbors = try {
            gateway.getTimelineNeighbors(day)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            TimelineNeighbors() // 前後が分からなくても、日付の選択からは移動できる。
        }
    }

    fun describe(e: Exception, fallback: String): String = when {
        e is ApiException && e.status == 413 -> "ファイルが大きすぎます。"
        e is ApiException && e.status == 400 && e.serverMessage != null -> "入力内容を確認してください（${e.serverMessage}）。"
        else -> fallback
    }

    fun savePlan(id: Long, plan: TimelinePlanInput) {
        saving = true
        saveError = ""
        scope.launch {
            try {
                if (id == 0L) gateway.addTimelinePlan(plan) else gateway.updateTimelinePlan(id, plan)
                editingPlan = null
                reload++
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                saveError = describe(e, "計画を保存できませんでした。")
            } finally {
                saving = false
            }
        }
    }

    fun saveRecord(form: RecordForm) {
        saving = true
        saveError = ""
        scope.launch {
            try {
                val file = form.file
                if (file != null) {
                    val (base64, mimeType) = withContext(Dispatchers.IO) { prepareTimelineMedia(context.contentResolver, file) }
                    gateway.uploadTimelineMedia(
                        TimelineMediaInput(day, base64, mimeType, title = form.title.ifBlank { null }, location = form.location.ifBlank { null }),
                    )
                } else {
                    gateway.addTimelineRecord(
                        TimelineRecordInput(
                            date = day,
                            type = form.type.value,
                            title = form.title.ifBlank { null },
                            content = form.content.ifBlank { null },
                            location = form.location.ifBlank { null },
                            amount = form.amount.takeIf { form.type == TimelineRecordType.Expense },
                            category = form.category.takeIf { form.type == TimelineRecordType.Expense },
                        ),
                    )
                }
                addingRecord = false
                reload++
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                saveError = describe(e, "記録を追加できませんでした。")
            } finally {
                saving = false
            }
        }
    }

    ScreenColumn {
        // 日付の移動。
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { neighbors.prev?.let { day = it } }, enabled = neighbors.prev != null) {
                Icon(Icons.Outlined.ChevronLeft, contentDescription = "前の日")
            }
            Row(
                Modifier.weight(1f).clickable { picking = true }.padding(vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.Center,
            ) {
                Icon(Icons.Outlined.CalendarMonth, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
                Text(timelineDayLabel(day), color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold, fontSize = 16.sp, modifier = Modifier.padding(start = 6.dp))
            }
            IconButton(onClick = { neighbors.next?.let { day = it } }, enabled = neighbors.next != null) {
                Icon(Icons.Outlined.ChevronRight, contentDescription = "次の日")
            }
            if (day != today) TextButton(onClick = { day = today }) { Text("今日") }
        }
        SecondaryTabRow(selectedTabIndex = tab, containerColor = MaterialTheme.colorScheme.background) {
            Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("計画") })
            Tab(selected = tab == 1, onClick = { tab = 1 }, text = { Text("記録") })
        }
        Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalArrangement = Arrangement.End) {
            Button(onClick = {
                saveError = ""
                if (tab == 0) editingPlan = TimelinePlanBlock(id = 0, date = day, type = TimelinePlanType.Event.value, title = "") else addingRecord = true
            }) {
                Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                Text(if (tab == 0) "計画を追加" else "記録を追加", modifier = Modifier.padding(start = 4.dp))
            }
        }
        ErrorText(actionError, Modifier.padding(bottom = 8.dp))
        PageState(loading, error)
        if (loading || error.isNotEmpty()) return@ScreenColumn
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (tab == 0) {
                if (data.blocks.isEmpty()) StateText("計画はまだありません。")
                data.blocks.forEach { block ->
                    Card(onClick = {
                        saveError = ""
                        editingPlan = block
                    }) {
                        Icon(planIcon(block.type), contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                            Meta(listOf(planTimeRange(block.startTime, block.endTime), TimelinePlanType.of(block.type).label))
                            Text(block.title, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                            if (block.type == TimelinePlanType.Transit.value) {
                                transitText(block.transitFrom, block.transitTo, block.transitLine).takeIf { it.isNotBlank() }?.let { Detail(it) }
                            }
                            block.description?.takeIf { it.isNotBlank() }?.let { Detail(it) }
                        }
                    }
                }
            } else {
                if (data.records.isEmpty()) StateText("記録はまだありません。")
                data.records.forEach { record ->
                    RecordCard(record, gateway, resolveUrl, token) {
                        actionError = ""
                        deleting = false to record.id
                    }
                }
            }
        }
    }

    if (picking) {
        val state = rememberDatePickerState(initialSelectedDateMillis = dayToEpochMillis(day))
        DatePickerDialog(
            onDismissRequest = { picking = false },
            confirmButton = {
                TextButton(onClick = {
                    state.selectedDateMillis?.let { day = epochMillisToDay(it) }
                    picking = false
                }) { Text("OK") }
            },
            dismissButton = { TextButton(onClick = { picking = false }) { Text("キャンセル") } },
        ) { DatePicker(state = state) }
    }
    editingPlan?.let { block ->
        PlanEditor(
            initial = block,
            saving = saving,
            error = saveError,
            onDismiss = { editingPlan = null },
            onSave = { savePlan(block.id, it.copy(date = day)) },
            onDelete = if (block.id == 0L) null else ({ deleting = true to block.id }),
        )
    }
    if (addingRecord) {
        RecordEditor(saving = saving, error = saveError, onDismiss = { addingRecord = false }, onSave = ::saveRecord)
    }
    deleting?.let { (plan, id) ->
        ConfirmDialog(
            message = if (plan) "この計画を削除しますか？" else "この記録を削除しますか？",
            confirmLabel = "削除",
            onDismiss = { deleting = null },
            onConfirm = {
                deleting = null
                scope.launch {
                    try {
                        if (plan) gateway.deleteTimelinePlan(id) else gateway.deleteTimelineRecord(id)
                        editingPlan = null
                        reload++
                    } catch (e: CancellationException) {
                        throw e
                    } catch (_: Exception) {
                        actionError = "削除できませんでした。もう一度お試しください。"
                    }
                }
            },
        )
    }
}

@Composable
private fun Card(onClick: (() -> Unit)? = null, content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) {
    val shape = RoundedCornerShape(6.dp)
    Row(
        Modifier
            .fillMaxWidth()
            .background(AgentColors.Surface1, shape)
            .border(1.dp, AgentColors.Line, shape)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.Top,
        content = content,
    )
}

@Composable
private fun Meta(parts: List<String>) {
    Text(parts.filter { it.isNotBlank() }.joinToString(" · "), fontSize = 12.sp, color = AgentColors.TextMedium)
}

@Composable
private fun Detail(text: String) {
    Text(text, fontSize = 13.sp, color = AgentColors.TextMedium)
}

@Composable
private fun RecordCard(
    record: TimelineRecord,
    gateway: AgentGateway,
    resolveUrl: (String) -> String,
    token: () -> String?,
    onDelete: () -> Unit,
) {
    val type = TimelineRecordType.of(record.type)
    Card {
        Icon(recordIcon(type), contentDescription = null, tint = MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Meta(listOf(recordTime(record.recordedAt), type?.label ?: record.type))
            record.title?.takeIf { it.isNotBlank() }?.let { Text(it, fontSize = 15.sp, fontWeight = FontWeight.Bold) }
            if (type == TimelineRecordType.Expense && record.amount != null) {
                Detail("¥%,d · %s".format(record.amount.toLong(), record.expenseCategory.orEmpty()))
            }
            record.content?.takeIf { it.isNotBlank() }?.let { Detail(it) }
            record.mediaPath?.let { path ->
                val url = resolveUrl(gateway.timelineMediaPath(path))
                Box(Modifier.padding(top = 6.dp)) {
                    if (record.mediaType == "video") {
                        MediaAttachment(ChatFile(path, path, "video/mp4", url), url, token)
                    } else {
                        AsyncImage(
                            model = url,
                            contentDescription = record.title ?: "写真",
                            contentScale = ContentScale.Fit,
                            modifier = Modifier.fillMaxWidth().heightIn(max = 320.dp),
                        )
                    }
                }
            }
            record.location?.takeIf { it.isNotBlank() }?.let {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Outlined.Place, contentDescription = null, tint = AgentColors.TextMedium, modifier = Modifier.size(16.dp))
                    Detail(it)
                }
            }
        }
        IconButton(onClick = onDelete) {
            Icon(Icons.Outlined.Delete, contentDescription = "この記録を削除", tint = AgentColors.TextMedium)
        }
    }
}

private fun planIcon(type: String): ImageVector = when (TimelinePlanType.of(type)) {
    TimelinePlanType.Event -> Icons.Outlined.Event
    TimelinePlanType.Task -> Icons.Outlined.Checklist
    TimelinePlanType.Transit -> Icons.Outlined.Train
    TimelinePlanType.Free -> Icons.Outlined.SelfImprovement
}

private fun recordIcon(type: TimelineRecordType?): ImageVector = when (type) {
    TimelineRecordType.Expense -> Icons.Outlined.Payments
    TimelineRecordType.TaskDone -> Icons.Outlined.CheckCircle
    TimelineRecordType.Media -> Icons.Outlined.PhotoCamera
    TimelineRecordType.Location -> Icons.Outlined.Place
    TimelineRecordType.Memo, null -> Icons.Outlined.EditNote
}

/** 計画の追加・編集（`initial.id` が 0 なら追加）。日付は呼び出し側が入れる。 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PlanEditor(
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
private data class RecordForm(
    val type: TimelineRecordType,
    val title: String,
    val content: String,
    val location: String,
    val amount: Double?,
    val category: String,
    val file: LocalFile?,
)

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun RecordEditor(saving: Boolean, error: String, onDismiss: () -> Unit, onSave: (RecordForm) -> Unit) {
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
