package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.EditNote
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Event
import androidx.compose.material.icons.outlined.Checklist
import androidx.compose.material.icons.outlined.Payments
import androidx.compose.material.icons.outlined.PhotoCamera
import androidx.compose.material.icons.outlined.Place
import androidx.compose.material.icons.outlined.SelfImprovement
import androidx.compose.material.icons.outlined.Train
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ChatFile
import moe.kawaiimusic.agentdesk.data.TimelinePlanBlock
import moe.kawaiimusic.agentdesk.data.TimelinePlanType
import moe.kawaiimusic.agentdesk.data.TimelineRecord
import moe.kawaiimusic.agentdesk.data.TimelineRecordType
import moe.kawaiimusic.agentdesk.ui.components.MediaAttachment
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.planTimeRange
import moe.kawaiimusic.agentdesk.util.recordTime
import moe.kawaiimusic.agentdesk.util.transitText

@Composable
private fun Card(onClick: (() -> Unit)? = null, content: @Composable RowScope.() -> Unit) {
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

/** 計画のカード（押すと編集）。 */
@Composable
internal fun TimelinePlanCard(block: TimelinePlanBlock, onClick: () -> Unit) {
    Card(onClick = onClick) {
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

/** 記録のカード（写真・動画・場所を含む）。 */
@Composable
internal fun TimelineRecordCard(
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
