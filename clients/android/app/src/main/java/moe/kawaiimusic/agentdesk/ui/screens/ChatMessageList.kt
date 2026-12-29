package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatReference
import moe.kawaiimusic.agentdesk.data.ChatRole
import moe.kawaiimusic.agentdesk.ui.components.AgentAvatar
import moe.kawaiimusic.agentdesk.ui.components.ChatQuote
import moe.kawaiimusic.agentdesk.ui.components.ChatRichContent
import moe.kawaiimusic.agentdesk.ui.components.MarkdownContent
import moe.kawaiimusic.agentdesk.ui.components.ReferenceCard
import moe.kawaiimusic.agentdesk.ui.components.SwipeToReply
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.canReplyTo
import moe.kawaiimusic.agentdesk.util.time

/**
 * 発言の一覧（チャットと過去の会話で共通）。
 *
 * 最新の発言を下端に固定する（`reverseLayout`・index 0 が最新）。上から順に並べて最後の発言へスクロール
 * していた頃は、Markdown や画像の高さが後から決まるたびに見ている位置がずれ、キーボードの開閉でも跳ねていた。
 * 下端を基準にすると、高さが変わるのは見ている位置より上（画面外）の発言だけになる。
 *
 * [onReply] を渡すと、発言を左へスワイプして返信できる（過去の会話では渡さない）。[onQuote] は引用を押したとき
 * （返信先の id）。
 */
@Composable
internal fun ChatMessageList(
    messages: List<ChatMessage>,
    agent: Agent?,
    listState: LazyListState,
    openReference: (ChatReference) -> Unit,
    resolveUrl: (String) -> String,
    token: () -> String?,
    modifier: Modifier = Modifier,
    onReply: ((ChatMessage) -> Unit)? = null,
    onQuote: ((String) -> Unit)? = null,
    bottom: (@Composable () -> Unit)? = null,
) {
    LazyColumn(
        state = listState,
        modifier = modifier,
        reverseLayout = true,
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(15.dp, Alignment.Bottom),
    ) {
        if (bottom != null) item(key = "typing") { bottom() }
        items(messages.asReversed(), key = { it.id }) { message ->
            SwipeToReply(onReply = if (onReply != null && canReplyTo(message)) ({ onReply(message) }) else null) {
                MessageRow(message, agent, openReference, resolveUrl, token, onQuote)
            }
        }
    }
}

@Composable
private fun MessageRow(
    message: ChatMessage,
    agent: Agent?,
    openReference: (ChatReference) -> Unit,
    resolveUrl: (String) -> String,
    token: () -> String?,
    onQuote: ((String) -> Unit)?,
) {
    val isAgent = message.role == ChatRole.Agent
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(10.dp, if (isAgent) Alignment.Start else Alignment.End),
        verticalAlignment = if (isAgent) Alignment.Top else Alignment.CenterVertically,
    ) {
        if (isAgent) AgentAvatar(agent?.avatarUrl, size = 30.dp)
        Column(Modifier.weight(1f, fill = false).widthIn(max = 720.dp)) {
            // 利用者の発言は名前・時刻を出さず、丸いバブルだけにする。
            if (isAgent) {
                Row(
                    Modifier.padding(bottom = 5.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(agent?.name ?: "エージェント", fontSize = 12.sp, fontWeight = FontWeight.Bold)
                    if (message.notification) {
                        Text(
                            "お知らせ",
                            fontSize = 11.sp,
                            color = AgentColors.Primary,
                            modifier = Modifier
                                .border(1.dp, AgentColors.PrimaryBorder, RoundedCornerShape(6.dp))
                                .padding(horizontal = 6.dp, vertical = 1.dp),
                        )
                    }
                    Text(runCatching { time(message.createdAt) }.getOrDefault(""), fontSize = 11.sp, color = AgentColors.TextMedium)
                }
            }
            val shape = RoundedCornerShape(if (isAgent) 16.dp else 20.dp)
            // 高さを IntrinsicSize で決めると、読み込み前の画像は高さ 0 で測られ、Coil が
            // 表示サイズを決められずに読み込みを始めない（添付画像が出ない）。中身の高さに任せる。
            Row(
                Modifier
                    .clip(shape)
                    .background(if (isAgent) AgentColors.Surface2 else AgentColors.PrimarySoft),
            ) {
                Column(Modifier.padding(start = 16.dp, end = 16.dp, top = if (isAgent) 10.dp else 9.dp, bottom = if (isAgent) 12.dp else 9.dp)) {
                    message.replyTo?.let { quote ->
                        ChatQuote(
                            quote,
                            agent?.name,
                            Modifier
                                .then(if (onQuote != null) Modifier.clickable(onClickLabel = "返信先へ移動") { onQuote(quote.id) } else Modifier)
                                .padding(bottom = 6.dp),
                        )
                    }
                    MarkdownContent(message.content)
                    ChatRichContent(message.embeds, message.files, resolveUrl, token)
                    message.references?.forEach { ReferenceCard(it, openReference) }
                }
            }
        }
        if (!isAgent) UserAvatar()
    }
}

@Composable
private fun UserAvatar() {
    Box(
        Modifier
            .size(30.dp)
            .background(AgentColors.Surface2, CircleShape)
            .border(1.dp, AgentColors.Line, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Icon(Icons.Outlined.Person, contentDescription = null, tint = AgentColors.TextMedium, modifier = Modifier.size(20.dp))
    }
}
