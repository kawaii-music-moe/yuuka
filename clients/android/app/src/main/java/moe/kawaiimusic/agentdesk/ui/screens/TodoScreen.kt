package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.CheckBox
import androidx.compose.material.icons.outlined.CheckBoxOutlineBlank
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.Todo
import moe.kawaiimusic.agentdesk.data.TodoInput
import moe.kawaiimusic.agentdesk.data.TodoPatch
import moe.kawaiimusic.agentdesk.ui.components.AlertModal
import moe.kawaiimusic.agentdesk.ui.components.DateField
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.PageTitle
import moe.kawaiimusic.agentdesk.ui.components.SelectField
import moe.kawaiimusic.agentdesk.ui.components.StateText
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.shortDate

private val TODO_LISTS = listOf("個人", "仕事")

@Composable
fun TodoScreen(gateway: AgentGateway) {
    val todos = remember { mutableStateListOf<Todo>() }
    var title by rememberSaveable { mutableStateOf("") }
    var dueDate by rememberSaveable { mutableStateOf("") }
    var list by rememberSaveable { mutableStateOf(TODO_LISTS.first()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf("") }
    var showDone by rememberSaveable { mutableStateOf(false) }
    var actionError by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()

    LaunchedEffect(Unit) {
        try {
            todos.clear()
            todos.addAll(gateway.listTodos())
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = "タスクを取得できません。"
        } finally {
            loading = false
        }
    }

    var validationError by remember { mutableStateOf("") }

    fun add() {
        if (title.isBlank()) {
            validationError = "タスク名を入力してください。"
            return
        }
        actionError = ""
        scope.launch {
            try {
                val item = gateway.createTodo(TodoInput(title = title, dueDate = dueDate.ifEmpty { null }, list = list))
                todos.add(0, item)
                title = ""
                dueDate = ""
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                actionError = "タスクを追加できませんでした。もう一度お試しください。"
            }
        }
    }

    fun toggle(todo: Todo) {
        actionError = ""
        scope.launch {
            try {
                val updated = gateway.updateTodo(todo.id, TodoPatch(completed = !todo.completed))
                val index = todos.indexOfFirst { it.id == todo.id }
                if (index >= 0) todos[index] = updated
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                actionError = "タスクを更新できませんでした。もう一度お試しください。"
            }
        }
    }

    ScreenColumn {
        PageTitle("タスク", "やることを整理して、完了まで追跡します")
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedTextField(
                value = title,
                onValueChange = { title = it },
                placeholder = { Text("タスクを追加") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { add() }),
                modifier = Modifier.weight(1f),
            )
            FilledIconButton(onClick = ::add, modifier = Modifier.size(48.dp)) {
                Icon(Icons.Outlined.Add, contentDescription = "追加")
            }
        }
        Row(Modifier.padding(top = 8.dp, bottom = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DateField("期限", dueDate, { dueDate = it }, Modifier.weight(1f), clearable = true)
            SelectField("リスト", list, TODO_LISTS, { list = it }, Modifier.weight(1f))
        }
        Divider()
        ErrorText(actionError, Modifier.padding(top = 10.dp))
        Row(
            Modifier.fillMaxWidth().padding(vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text("${todos.count { !it.completed }} 件の未完了", fontSize = 13.sp, color = AgentColors.TextMedium)
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked = showDone, onCheckedChange = { showDone = it })
                Text("完了済みを表示", fontSize = 13.sp, color = AgentColors.TextMedium)
            }
        }
        PageState(loading, error)
        if (loading) return@ScreenColumn
        val visible = todos.filter { showDone || !it.completed }
        Divider()
        visible.forEach { todo ->
            Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                IconButton(onClick = { toggle(todo) }) {
                    Icon(
                        if (todo.completed) Icons.Outlined.CheckBox else Icons.Outlined.CheckBoxOutlineBlank,
                        contentDescription = if (todo.completed) "未完了にする" else "完了にする",
                        tint = MaterialTheme.colorScheme.primary,
                    )
                }
                Column(Modifier.padding(top = 12.dp)) {
                    Text(
                        todo.title,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Bold,
                        textDecoration = if (todo.completed) TextDecoration.LineThrough else null,
                        color = if (todo.completed) AgentColors.TextMedium else AgentColors.TextHigh,
                    )
                    Row(Modifier.padding(top = 5.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text(todo.list, fontSize = 12.sp, color = MaterialTheme.colorScheme.primary)
                        todo.dueDate?.let { Text(shortDate(it), fontSize = 12.sp, color = AgentColors.TextMedium) }
                    }
                }
            }
            Divider()
        }
        if (visible.isEmpty()) StateText("表示するタスクはありません。")
    }
    AlertModal(validationError, onDismiss = { validationError = "" })
}
