package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.data.ChatReplyTo
import moe.kawaiimusic.agentdesk.data.ChatRole
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.quoteText

/** 返信先の引用（発言の上と、入力欄の上で共通・PWA の `ChatQuote`）。 */
@Composable
fun ChatQuote(quote: ChatReplyTo, agentName: String?, modifier: Modifier = Modifier) {
    Row(modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(AgentColors.Primary, RoundedCornerShape(2.dp)))
        Column {
            Text(
                if (quote.role == ChatRole.Agent) agentName ?: "エージェント" else "あなた",
                fontSize = 11.sp,
                lineHeight = 15.sp,
                fontWeight = FontWeight.Bold,
                color = AgentColors.Primary,
            )
            Text(
                quoteText(quote),
                fontSize = 12.sp,
                lineHeight = 17.sp,
                color = AgentColors.TextMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
