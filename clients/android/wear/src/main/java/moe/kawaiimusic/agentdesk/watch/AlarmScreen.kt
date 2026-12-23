package moe.kawaiimusic.agentdesk.watch

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AlarmOff
import androidx.compose.material.icons.filled.Snooze
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.wear.compose.material.Button
import androidx.wear.compose.material.ButtonDefaults
import androidx.wear.compose.material.Icon
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.material.Text
import moe.kawaiimusic.agentdesk.wear.WatchAlarm

/** 鳴っているアラームの時刻・名前と、「スヌーズ」「停止」のボタン。 */
@Composable
internal fun AlarmScreen(alarm: WatchAlarm, onAction: (AlarmAction) -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
    ) {
        Text(alarm.time, fontSize = 40.sp, fontWeight = FontWeight.Light)
        Text(
            alarm.displayLabel,
            style = MaterialTheme.typography.body2,
            color = MaterialTheme.colors.onSurfaceVariant,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Button(
                onClick = { onAction(AlarmAction.Snooze) },
                colors = ButtonDefaults.secondaryButtonColors(),
                modifier = Modifier.size(ButtonDefaults.DefaultButtonSize),
            ) { Icon(Icons.Filled.Snooze, contentDescription = "スヌーズ（${alarm.snoozeMinutes} 分）") }
            Button(
                onClick = { onAction(AlarmAction.Dismiss) },
                modifier = Modifier.size(ButtonDefaults.LargeButtonSize),
            ) { Icon(Icons.Filled.AlarmOff, contentDescription = "停止") }
        }
        Text("${alarm.snoozeMinutes} 分後にもう一度", style = MaterialTheme.typography.caption3)
    }
}
