package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MenuAnchorType
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.runtime.LaunchedEffect
import moe.kawaiimusic.agentdesk.util.dayToEpochMillis
import moe.kawaiimusic.agentdesk.util.epochMillisToDay
import java.time.LocalDate

/** 押すと選択のダイアログを開く入力欄（日付・時刻で共通）。`clearable` で値があれば、右端を消すボタンにする。 */
@Composable
private fun PickerField(
    label: String,
    value: String,
    icon: ImageVector,
    onOpen: () -> Unit,
    onClear: () -> Unit,
    clearable: Boolean,
    modifier: Modifier,
) {
    val currentOnOpen by rememberUpdatedState(onOpen)
    // readOnly の TextField はクリックを onClick で受けられないため、押下の解放を監視して開く。
    val interaction = remember { MutableInteractionSource() }
    LaunchedEffect(interaction) {
        interaction.interactions.collect { if (it is PressInteraction.Release) currentOnOpen() }
    }
    OutlinedTextField(
        value = value,
        onValueChange = {},
        readOnly = true,
        singleLine = true,
        label = { Text(label) },
        trailingIcon = {
            if (clearable && value.isNotEmpty()) {
                IconButton(onClick = onClear) { Icon(Icons.Outlined.Close, contentDescription = "クリア") }
            } else {
                Icon(icon, contentDescription = null)
            }
        },
        interactionSource = interaction,
        modifier = modifier,
    )
}

/** `YYYY-MM-DD` の日付を 1 つ選ぶダイアログ。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DayPickerDialog(initialDay: String, onDismiss: () -> Unit, onPick: (String) -> Unit) {
    val state = rememberDatePickerState(initialSelectedDateMillis = dayToEpochMillis(initialDay))
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(onClick = {
                state.selectedDateMillis?.let { onPick(epochMillisToDay(it)) }
                onDismiss()
            }) { Text("OK") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("キャンセル") } },
    ) { DatePicker(state = state) }
}

/**
 * `YYYY-MM-DD` を選ぶ入力欄（PWA の `<input type="date">`）。`value` が空なら未選択。
 * `clearable` なら未選択へ戻せる（タスクの期限など任意項目用）。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DateField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    clearable: Boolean = false,
) {
    var open by remember { mutableStateOf(false) }
    PickerField(label, value, Icons.Outlined.CalendarMonth, onOpen = { open = true }, onClear = { onValueChange("") }, clearable, modifier)
    if (open) {
        val initial = runCatching { LocalDate.parse(value) }.getOrNull() ?: LocalDate.now()
        DayPickerDialog(initial.toString(), onDismiss = { open = false }, onPick = onValueChange)
    }
}

/** 選択肢から 1 つ選ぶ入力欄（PWA の `<select>`）。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun <T> SelectField(
    label: String,
    value: T,
    options: List<T>,
    onValueChange: (T) -> Unit,
    modifier: Modifier = Modifier,
    display: (T) -> String = { it.toString() },
    enabled: Boolean = true,
) {
    var expanded by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(expanded = expanded, onExpandedChange = { expanded = enabled && it }, modifier = modifier) {
        OutlinedTextField(
            value = display(value),
            onValueChange = {},
            readOnly = true,
            enabled = enabled,
            singleLine = true,
            label = { Text(label) },
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded) },
            modifier = Modifier.fillMaxWidth().menuAnchor(MenuAnchorType.PrimaryNotEditable),
        )
        ExposedDropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            options.forEach { option ->
                DropdownMenuItem(text = { Text(display(option)) }, onClick = {
                    onValueChange(option)
                    expanded = false
                })
            }
        }
    }
}

/** `HH:MM` を選ぶ入力欄（PWA の `datetime-local` の時刻部分）。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TimeField(label: String, value: String, onValueChange: (String) -> Unit, modifier: Modifier = Modifier, clearable: Boolean = false) {
    var open by remember { mutableStateOf(false) }
    PickerField(label, value, Icons.Outlined.Schedule, onOpen = { open = true }, onClear = { onValueChange("") }, clearable, modifier)
    if (open) {
        val hour = value.substringBefore(':').toIntOrNull() ?: 9
        val minute = value.substringAfter(':', "").toIntOrNull() ?: 0
        val state = rememberTimePickerState(initialHour = hour, initialMinute = minute, is24Hour = true)
        AlertDialog(
            onDismissRequest = { open = false },
            confirmButton = {
                TextButton(onClick = {
                    onValueChange("%02d:%02d".format(state.hour, state.minute))
                    open = false
                }) { Text("OK") }
            },
            dismissButton = { TextButton(onClick = { open = false }) { Text("キャンセル") } },
            text = { TimePicker(state = state) },
        )
    }
}

/**
 * ローカル暦の `YYYY-MM-DDTHH:MM`（PWA の `<input type="datetime-local">`）を日付と時刻に分けて選ぶ。
 * 日付が空のまま時刻だけ選んだときは今日の日付を使う。
 */
@Composable
fun DateTimeField(label: String, value: String, onValueChange: (String) -> Unit, modifier: Modifier = Modifier) {
    val date = value.substringBefore('T', "")
    val time = value.substringAfter('T', "")
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        DateField(label, date, { onValueChange("${it}T${time.ifEmpty { "09:00" }}") }, Modifier.weight(1.2f))
        TimeField("時刻", time, { onValueChange("${date.ifEmpty { LocalDate.now().toString() }}T$it") }, Modifier.weight(1f))
    }
}
