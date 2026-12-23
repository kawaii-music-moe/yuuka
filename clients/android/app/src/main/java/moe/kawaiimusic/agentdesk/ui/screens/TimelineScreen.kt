package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.ChevronLeft
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SecondaryTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.TimelineDay
import moe.kawaiimusic.agentdesk.data.TimelineMediaInput
import moe.kawaiimusic.agentdesk.data.TimelineNeighbors
import moe.kawaiimusic.agentdesk.data.TimelinePlanBlock
import moe.kawaiimusic.agentdesk.data.TimelinePlanInput
import moe.kawaiimusic.agentdesk.data.TimelinePlanType
import moe.kawaiimusic.agentdesk.data.TimelineRecordInput
import moe.kawaiimusic.agentdesk.data.TimelineRecordType
import moe.kawaiimusic.agentdesk.ui.components.ConfirmDialog
import moe.kawaiimusic.agentdesk.ui.components.DayPickerDialog
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.StateText
import moe.kawaiimusic.agentdesk.util.attempt
import moe.kawaiimusic.agentdesk.util.ignoringFailure
import moe.kawaiimusic.agentdesk.util.prepareTimelineMedia
import moe.kawaiimusic.agentdesk.util.timelineDayLabel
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
    var deleting by remember { mutableStateOf<TimelineDeletion?>(null) }
    var actionError by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    LaunchedEffect(day, reload) {
        loading = true
        error = ""
        try {
            attempt(onFailure = { error = "タイムラインを取得できません。" }) { data = gateway.getTimelineDay(day) }
        } finally {
            loading = false
        }
    }
    LaunchedEffect(day) {
        neighbors = TimelineNeighbors()
        // 前後が分からなくても、日付の選択からは移動できる。
        neighbors = ignoringFailure { gateway.getTimelineNeighbors(day) } ?: TimelineNeighbors()
    }

    /** 計画・記録の保存に共通の処理（保存中の表示・失敗の案内・保存できたら読み直す）。 */
    fun save(failureMessage: String, block: suspend () -> Unit) {
        saving = true
        saveError = ""
        scope.launch {
            try {
                attempt(onFailure = { saveError = describeSaveError(it, failureMessage) }) {
                    block()
                    reload++
                }
            } finally {
                saving = false
            }
        }
    }

    fun savePlan(id: Long, plan: TimelinePlanInput) = save("計画を保存できませんでした。") {
        if (id == 0L) gateway.addTimelinePlan(plan) else gateway.updateTimelinePlan(id, plan)
        editingPlan = null
    }

    fun saveRecord(form: RecordForm) = save("記録を追加できませんでした。") {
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
    }

    fun delete(target: TimelineDeletion) {
        scope.launch {
            attempt(onFailure = { actionError = "削除できませんでした。もう一度お試しください。" }) {
                if (target.isPlan) gateway.deleteTimelinePlan(target.id) else gateway.deleteTimelineRecord(target.id)
                editingPlan = null
                reload++
            }
        }
    }

    ScreenColumn {
        DayNavigation(day, today, neighbors, onMove = { day = it }, onPick = { picking = true })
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
                    TimelinePlanCard(block) {
                        saveError = ""
                        editingPlan = block
                    }
                }
            } else {
                if (data.records.isEmpty()) StateText("記録はまだありません。")
                data.records.forEach { record ->
                    TimelineRecordCard(record, gateway, resolveUrl, token) {
                        actionError = ""
                        deleting = TimelineDeletion(isPlan = false, record.id)
                    }
                }
            }
        }
    }

    if (picking) {
        DayPickerDialog(initialDay = day, onDismiss = { picking = false }, onPick = { day = it })
    }
    editingPlan?.let { block ->
        TimelinePlanEditor(
            initial = block,
            saving = saving,
            error = saveError,
            onDismiss = { editingPlan = null },
            onSave = { savePlan(block.id, it.copy(date = day)) },
            onDelete = if (block.id == 0L) null else ({ deleting = TimelineDeletion(isPlan = true, block.id) }),
        )
    }
    if (addingRecord) {
        TimelineRecordEditor(saving = saving, error = saveError, onDismiss = { addingRecord = false }, onSave = ::saveRecord)
    }
    deleting?.let { target ->
        ConfirmDialog(
            message = if (target.isPlan) "この計画を削除しますか？" else "この記録を削除しますか？",
            confirmLabel = "削除",
            onDismiss = { deleting = null },
            onConfirm = {
                deleting = null
                delete(target)
            },
        )
    }
}

/** 削除の確認中の項目（計画か記録）。 */
private data class TimelineDeletion(val isPlan: Boolean, val id: Long)

private fun describeSaveError(e: Exception, fallback: String): String = when {
    e is ApiException && e.status == 413 -> "ファイルが大きすぎます。"
    e is ApiException && e.status == 400 && e.serverMessage != null -> "入力内容を確認してください（${e.serverMessage}）。"
    else -> fallback
}

/** 日付の移動（前後の矢印・日付の選択・今日へ戻る）。 */
@Composable
private fun DayNavigation(day: String, today: String, neighbors: TimelineNeighbors, onMove: (String) -> Unit, onPick: () -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = { neighbors.prev?.let(onMove) }, enabled = neighbors.prev != null) {
            Icon(Icons.Outlined.ChevronLeft, contentDescription = "前の日")
        }
        Row(
            Modifier.weight(1f).clickable(onClick = onPick).padding(vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center,
        ) {
            Icon(Icons.Outlined.CalendarMonth, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
            Text(timelineDayLabel(day), color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.SemiBold, fontSize = 16.sp, modifier = Modifier.padding(start = 6.dp))
        }
        IconButton(onClick = { neighbors.next?.let(onMove) }, enabled = neighbors.next != null) {
            Icon(Icons.Outlined.ChevronRight, contentDescription = "次の日")
        }
        if (day != today) TextButton(onClick = { onMove(today) }) { Text("今日") }
    }
}
