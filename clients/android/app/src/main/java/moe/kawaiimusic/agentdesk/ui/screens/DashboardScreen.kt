package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Error
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.HealthStatus
import moe.kawaiimusic.agentdesk.data.Todo
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.AccentBox
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.PageTitle
import moe.kawaiimusic.agentdesk.ui.components.SectionTitle
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.shortDate

@Composable
fun DashboardScreen(gateway: AgentGateway, navigate: (Screen) -> Unit) {
    var health by remember { mutableStateOf<HealthStatus?>(null) }
    var todos by remember { mutableStateOf<List<Todo>>(emptyList()) }
    var error by remember { mutableStateOf("") }
    LaunchedEffect(Unit) {
        try {
            coroutineScope {
                val h = async { gateway.getHealth() }
                val t = async { gateway.listTodos() }
                todos = t.await()
                health = h.await()
            }
        } catch (e: Exception) {
            if (e is kotlinx.coroutines.CancellationException) throw e
            error = "エージェントサーバーに接続できません。"
        }
    }

    ScreenColumn {
        PageTitle("おはようございます", "今日の状況を確認しましょう") {
            OutlinedButton(onClick = { navigate(Screen.Settings) }) { Text("設定") }
        }
        PageState(loading = health == null && error.isEmpty(), error = error)
        val h = health ?: return@ScreenColumn
        AccentBox(Modifier.padding(bottom = 25.dp)) {
            Icon(if (h.ok) Icons.Outlined.CheckCircle else Icons.Outlined.Error, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
            Text("エージェント接続: ${if (h.ok) "正常" else "異常"}", fontSize = 13.sp, modifier = Modifier.weight(1f))
            Text(h.service, fontSize = 12.sp, color = AgentColors.TextMedium)
        }

        SectionTitle("未完了のタスク")
        Column(
            Modifier
                .fillMaxWidth()
                .border(1.dp, AgentColors.Line, RoundedCornerShape(4.dp)),
        ) {
            todos.filter { !it.completed }.take(4).forEach { todo ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 52.dp)
                        .clickable { navigate(Screen.Todo) }
                        .padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(11.dp),
                ) {
                    Box(Modifier.size(18.dp).border(1.dp, AgentColors.TextMedium, RoundedCornerShape(2.dp)))
                    Text(todo.title, fontSize = 14.sp, modifier = Modifier.weight(1f))
                    todo.dueDate?.let { Text(shortDate(it), fontSize = 12.sp, color = AgentColors.TextMedium) }
                }
                Divider()
            }
            Text(
                "すべてのタスクを見る",
                color = MaterialTheme.colorScheme.primary,
                fontSize = 13.sp,
                modifier = Modifier.fillMaxWidth().clickable { navigate(Screen.Todo) }.padding(14.dp, 12.dp),
            )
        }

        Spacer(Modifier.padding(top = 24.dp))
        SectionTitle("すぐ使う")
        Divider()
        QuickLink(Icons.Outlined.CalendarMonth, "予定を確認") { navigate(Screen.Calendar) }
        QuickLink(Icons.Outlined.AccountBalanceWallet, "支出を記録") { navigate(Screen.Finance) }
        QuickLink(Icons.Outlined.Description, "共有ノート") { navigate(Screen.Notes) }
    }
}

@Composable
private fun QuickLink(icon: ImageVector, label: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 4.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
        Text(label, fontSize = 14.sp)
    }
    Divider()
}
