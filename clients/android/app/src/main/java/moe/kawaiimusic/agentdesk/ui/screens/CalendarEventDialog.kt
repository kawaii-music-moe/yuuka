package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.CalendarEvent
import moe.kawaiimusic.agentdesk.data.NewCalendarEvent
import moe.kawaiimusic.agentdesk.ui.components.AlertModal
import moe.kawaiimusic.agentdesk.ui.components.DateTimeField
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.attempt
import moe.kawaiimusic.agentdesk.util.calendarEventErrors
import moe.kawaiimusic.agentdesk.util.defaultEventStart
import moe.kawaiimusic.agentdesk.util.oneHourAfter

/** 予定の追加フォーム。`target` が `YYYY-MM-DD` ならその日の 09:00〜10:00、日時ならその時刻から 1 時間を初期値にする。 */
@Composable
internal fun CalendarEventDialog(target: String, gateway: AgentGateway, onDismiss: () -> Unit, onCreated: (CalendarEvent) -> Unit) {
    val initialStart = remember(target) { defaultEventStart(target) }
    var title by remember(target) { mutableStateOf("") }
    var startsAt by remember(target) { mutableStateOf(initialStart) }
    var endsAt by remember(target) { mutableStateOf(oneHourAfter(initialStart)) }
    var description by remember(target) { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    var saveError by remember { mutableStateOf("") }
    var validationError by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()

    fun save() {
        val missing = calendarEventErrors(title, startsAt, endsAt)
        if (missing.isNotEmpty()) {
            validationError = missing.joinToString("\n")
            return
        }
        saving = true
        saveError = ""
        scope.launch {
            try {
                attempt(onFailure = { e ->
                    saveError = if (e is ApiException && e.status == 400) "入力内容を確認してください。" else "予定を追加できませんでした。もう一度お試しください。"
                }) {
                    onCreated(
                        gateway.createCalendarEvent(
                            NewCalendarEvent(
                                title = title.trim(),
                                startsAt = startsAt,
                                endsAt = endsAt.ifEmpty { null },
                                description = description.trim().ifEmpty { null },
                            ),
                        ),
                    )
                }
            } finally {
                saving = false
            }
        }
    }

    Dialog(onDismissRequest = onDismiss) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(AgentColors.Surface1, RoundedCornerShape(8.dp))
                .verticalScroll(rememberScrollState())
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("予定を追加", fontSize = 18.sp, fontWeight = FontWeight.Bold)
            OutlinedTextField(title, { title = it }, label = { Text("タイトル") }, placeholder = { Text("例: 打ち合わせ") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            DateTimeField("開始", startsAt, { value ->
                startsAt = value
                // 開始を動かしたら、終了が開始より前にならないよう 1 時間後へ寄せる。
                if (endsAt.isEmpty() || endsAt <= value) endsAt = oneHourAfter(value)
            }, Modifier.fillMaxWidth())
            DateTimeField("終了", endsAt, { endsAt = it }, Modifier.fillMaxWidth())
            OutlinedTextField(description, { description = it }, label = { Text("メモ（任意）") }, modifier = Modifier.fillMaxWidth().heightIn(min = 96.dp))
            ErrorText(saveError)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                OutlinedButton(onClick = onDismiss) { Text("キャンセル") }
                Button(onClick = ::save, enabled = !saving) { Text(if (saving) "追加中…" else "追加") }
            }
        }
    }
    AlertModal(validationError, onDismiss = { validationError = "" })
}
