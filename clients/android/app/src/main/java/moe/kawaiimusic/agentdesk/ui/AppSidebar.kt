package moe.kawaiimusic.agentdesk.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.outlined.AdminPanelSettings
import androidx.compose.material.icons.outlined.AccountCircle
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.NavigationDrawerItemDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.R
import moe.kawaiimusic.agentdesk.data.AgentStore
import moe.kawaiimusic.agentdesk.data.SessionUser
import moe.kawaiimusic.agentdesk.ui.components.AgentPicker
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/** サイドバーの中身（PWA の `AppSidebar`）。 */
@Composable
internal fun AppSidebar(
    current: Screen,
    user: SessionUser,
    agents: AgentStore,
    onNavigate: (Screen) -> Unit,
    onAgentChange: (String) -> Unit,
    onAdmin: () -> Unit,
    onLogout: () -> Unit,
) {
    // メニューはスクロールし、アカウント欄は常に一番下に置く（PWA の `user-panel` と同じ）。
    Column(Modifier.fillMaxSize().padding(vertical = 12.dp)) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            Row(
                Modifier.fillMaxWidth().clickable { onNavigate(Screen.Chat) }.padding(horizontal = 20.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Image(painterResource(R.drawable.ic_yuuka), contentDescription = null, modifier = Modifier.size(28.dp).clip(RoundedCornerShape(8.dp)))
                Text("Yuuka", fontWeight = FontWeight.Bold, color = AgentColors.TextHigh, fontSize = 18.sp)
            }
            agents.selected?.let { selected ->
                AgentPicker(
                    agents.agents,
                    selected,
                    { onAgentChange(it.id) },
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                )
            }
            MenuItems.forEach { item ->
                NavigationDrawerItem(
                    label = { Text(item.label) },
                    icon = { Icon(item.icon, contentDescription = null) },
                    selected = current == item.screen,
                    onClick = { onNavigate(item.screen) },
                    colors = NavigationDrawerItemDefaults.colors(
                        selectedContainerColor = AgentColors.PrimarySoft,
                        selectedIconColor = MaterialTheme.colorScheme.primary,
                        selectedTextColor = MaterialTheme.colorScheme.primary,
                        unselectedIconColor = AgentColors.TextMedium,
                        unselectedTextColor = AgentColors.TextHigh,
                    ),
                    modifier = Modifier.padding(horizontal = 12.dp),
                )
            }
        }
        HorizontalDivider(Modifier.padding(horizontal = 16.dp), color = AgentColors.Line)
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.AccountCircle, contentDescription = null, tint = AgentColors.TextMedium, modifier = Modifier.size(26.dp))
            Text(user.username, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(start = 8.dp))
            if (user.isAdmin) {
                IconButton(onClick = onAdmin) {
                    Icon(Icons.Outlined.AdminPanelSettings, contentDescription = "管理画面を開く", tint = MaterialTheme.colorScheme.primary)
                }
            }
            IconButton(onClick = onLogout) {
                Icon(Icons.AutoMirrored.Outlined.Logout, contentDescription = "ログアウト", tint = MaterialTheme.colorScheme.primary)
            }
        }
    }
}
