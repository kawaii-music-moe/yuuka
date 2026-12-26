package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.SmartToy
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import coil.compose.SubcomposeAsyncImage
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/** エージェントの丸いアイコン（PWA の `AgentAvatar`）。Discord 連携のアイコンが無い・読めないときはロボットのアイコン。 */
@Composable
fun AgentAvatar(url: String?, size: Dp = 32.dp) {
    val fallback = @Composable {
        Box(Modifier.size(size).background(AgentColors.PrimarySoft, CircleShape), contentAlignment = Alignment.Center) {
            Icon(Icons.Outlined.SmartToy, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(size * 0.6f))
        }
    }
    if (url == null) {
        fallback()
        return
    }
    SubcomposeAsyncImage(
        model = url,
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = Modifier.size(size).clip(CircleShape),
        loading = { fallback() },
        error = { fallback() },
    )
}

/**
 * サイドバーのエージェント選択（PWA の `AgentSelect`）。アイコンと名前のボタンを押すと、その下に候補が開く。
 * 候補はポップアップで下のメニューの上に重ねて出し、サイドバーのレイアウトは動かさない（PWA の `position: absolute` と同じ）。
 * 切り替え先が 1 つなら表示だけにする。
 */
@Composable
fun AgentPicker(agents: List<Agent>, selected: Agent, onSelect: (Agent) -> Unit, modifier: Modifier = Modifier) {
    var expanded by remember { mutableStateOf(false) }
    val switchable = agents.size > 1
    val chevron by animateFloatAsState(if (expanded) 180f else 0f, label = "chevron")
    // 候補の幅と位置をボタンに合わせるため、ボタンの大きさを覚えておく。
    var anchorSize by remember { mutableStateOf(IntSize.Zero) }
    val density = LocalDensity.current
    Column(modifier, verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("エージェント", fontSize = 12.sp, color = AgentColors.TextMedium, modifier = Modifier.padding(start = 4.dp))
        Box {
            Row(
                Modifier
                    .fillMaxWidth()
                    .onSizeChanged { anchorSize = it }
                    .clip(RoundedCornerShape(12.dp))
                    .background(AgentColors.Surface2)
                    .border(1.dp, if (expanded) AgentColors.PrimaryBorder else AgentColors.Field, RoundedCornerShape(12.dp))
                    .clickable(enabled = switchable) { expanded = !expanded }
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                AgentAvatar(selected.avatarUrl)
                Text(selected.name, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                if (switchable) {
                    Icon(
                        Icons.Outlined.ExpandMore,
                        contentDescription = if (expanded) "候補を閉じる" else "エージェントを切り替える",
                        tint = AgentColors.TextMedium,
                        modifier = Modifier.rotate(chevron),
                    )
                }
            }
            if (expanded) {
                Popup(
                    offset = IntOffset(0, anchorSize.height + with(density) { 6.dp.roundToPx() }),
                    onDismissRequest = { expanded = false },
                    properties = PopupProperties(focusable = true),
                ) {
                    Column(
                        Modifier
                            .width(with(density) { anchorSize.width.toDp() })
                            .heightIn(max = 320.dp)
                            .shadow(12.dp, RoundedCornerShape(16.dp))
                            .clip(RoundedCornerShape(16.dp))
                            .background(AgentColors.Surface2)
                            .border(1.dp, AgentColors.Line, RoundedCornerShape(16.dp))
                            .verticalScroll(rememberScrollState())
                            .padding(6.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        agents.forEach { agent ->
                            val isSelected = agent.id == selected.id
                            Row(
                                Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(50))
                                    .background(if (isSelected) MaterialTheme.colorScheme.primary else Color.Transparent)
                                    .clickable {
                                        expanded = false
                                        if (!isSelected) onSelect(agent)
                                    }
                                    .padding(start = 6.dp, end = 10.dp, top = 6.dp, bottom = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                AgentAvatar(agent.avatarUrl)
                                Text(
                                    agent.name,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    color = if (isSelected) Color(0xFF1A1A1A) else AgentColors.TextHigh,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
