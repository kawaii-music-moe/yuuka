package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.SmartToy
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatReference
import moe.kawaiimusic.agentdesk.data.ChatRole
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.ChatRichContent
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.MarkdownContent
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.ReferenceCard
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.time

@Composable
fun ChatScreen(
    viewModel: ChatViewModel,
    navigate: (Screen, Boolean) -> Unit,
    resolveUrl: (String) -> String,
    token: () -> String?,
) {
    val listState = rememberLazyListState()
    LaunchedEffect(viewModel.scrollSignal, viewModel.sending) {
        val count = viewModel.messages.size + if (viewModel.sending) 1 else 0
        if (count > 0) listState.animateScrollToItem(count - 1)
    }
    val openReference: (ChatReference) -> Unit = { ref -> Screen.fromHref(ref.href)?.let { navigate(it, true) } }

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 18.dp, bottom = 12.dp),
            verticalAlignment = Alignment.Bottom,
        ) {
            Column(Modifier.weight(1f)) {
                Text("エージェントと話す", fontSize = 19.sp, fontWeight = FontWeight.Bold)
                Text(
                    "送信ボタン（ハードウェアキーボードは Enter）で送信、Shift + Enter で改行。Markdown の入力と表示に対応しています。",
                    fontSize = 12.sp,
                    color = AgentColors.TextMedium,
                    modifier = Modifier.padding(top = 5.dp),
                )
            }
            Text(
                "共有ノート",
                fontSize = 13.sp,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(start = 12.dp).clickable { navigate(Screen.Notes, false) },
            )
        }
        Divider()
        Box(Modifier.padding(horizontal = 16.dp)) { PageState(viewModel.loading, viewModel.error) }
        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(15.dp),
        ) {
            if (!viewModel.loading) {
                items(viewModel.messages, key = { it.id }) { message ->
                    MessageRow(message, openReference, resolveUrl, token)
                }
                if (viewModel.sending) item(key = "typing") { Typing(viewModel.slow) }
            }
        }
        Composer(viewModel)
    }
}

@Composable
private fun MessageRow(
    message: ChatMessage,
    openReference: (ChatReference) -> Unit,
    resolveUrl: (String) -> String,
    token: () -> String?,
) {
    val isAgent = message.role == ChatRole.Agent
    Row(
        Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(10.dp, if (isAgent) Alignment.Start else Alignment.End),
    ) {
        if (isAgent) Avatar(true)
        Column(Modifier.weight(1f, fill = false).widthIn(max = 720.dp)) {
            Row(
                Modifier.fillMaxWidth().padding(bottom = 5.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp, if (isAgent) Alignment.Start else Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(if (isAgent) "Agent Desk" else "あなた", fontSize = 12.sp, fontWeight = FontWeight.Bold)
                Text(runCatching { time(message.createdAt) }.getOrDefault(""), fontSize = 11.sp, color = AgentColors.TextMedium)
            }
            Row(Modifier.height(IntrinsicSize.Min).background(if (isAgent) Color.Transparent else AgentColors.PrimarySoft)) {
                Box(Modifier.width(if (isAgent) 2.dp else 3.dp).fillMaxHeight().background(if (isAgent) AgentColors.Line else MaterialTheme.colorScheme.primary))
                Column(Modifier.padding(start = 12.dp, end = if (isAgent) 0.dp else 12.dp, top = if (isAgent) 3.dp else 10.dp, bottom = if (isAgent) 3.dp else 10.dp)) {
                    MarkdownContent(message.content)
                    ChatRichContent(message.embeds, message.files, resolveUrl, token)
                    message.references?.forEach { ReferenceCard(it, openReference) }
                }
            }
        }
        if (!isAgent) Avatar(false)
    }
}

@Composable
private fun Avatar(agent: Boolean) {
    Box(
        Modifier
            .size(30.dp)
            .background(if (agent) AgentColors.PrimarySoft else AgentColors.Surface2, RoundedCornerShape(2.dp))
            .border(1.dp, if (agent) AgentColors.PrimaryBorder else AgentColors.Field, RoundedCornerShape(2.dp)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            if (agent) Icons.Outlined.SmartToy else Icons.Outlined.Person,
            contentDescription = null,
            tint = if (agent) MaterialTheme.colorScheme.primary else AgentColors.TextMedium,
            modifier = Modifier.size(20.dp),
        )
    }
}

@Composable
private fun Typing(slow: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        repeat(3) { Box(Modifier.size(5.dp).background(AgentColors.TextMedium, CircleShape)) }
        Text(" エージェントが入力中", fontSize = 12.sp, color = AgentColors.TextMedium)
        if (slow) Text("（時間がかかっています。しばらくお待ちください）", fontSize = 12.sp, color = AgentColors.TextMedium)
    }
}

@Composable
private fun Composer(viewModel: ChatViewModel) {
    Column(Modifier.fillMaxWidth().background(AgentColors.Surface1)) {
        Divider()
        TextField(
            value = viewModel.draft,
            onValueChange = { viewModel.draft = it },
            enabled = !viewModel.sending,
            placeholder = { Text("メッセージを入力") },
            colors = TextFieldDefaults.colors(
                focusedContainerColor = Color.Transparent,
                unfocusedContainerColor = Color.Transparent,
                disabledContainerColor = Color.Transparent,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                disabledIndicatorColor = Color.Transparent,
            ),
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 56.dp, max = 200.dp)
                .onPreviewKeyEvent { event ->
                    // ハードウェアキーボード: Enter で送信、Shift + Enter で改行（PWA と同じ操作）。
                    if (event.type == KeyEventType.KeyDown && event.key == Key.Enter && !event.isShiftPressed) {
                        viewModel.send()
                        true
                    } else {
                        false
                    }
                },
        )
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 7.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text("Markdown 対応", fontSize = 11.sp, color = AgentColors.TextMedium)
            Button(
                onClick = viewModel::send,
                enabled = viewModel.draft.isNotBlank() && !viewModel.sending,
                contentPadding = PaddingValues(horizontal = 11.dp),
                modifier = Modifier.height(36.dp),
            ) {
                Icon(Icons.AutoMirrored.Outlined.Send, contentDescription = "送信", modifier = Modifier.size(18.dp))
                Text("送信", modifier = Modifier.padding(start = 5.dp))
            }
        }
    }
}
