package moe.kawaiimusic.agentdesk.ui.screens

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.AddCircle
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.GraphicEq
import androidx.compose.material.icons.outlined.Mic
import androidx.compose.material.icons.outlined.Movie
import androidx.compose.material.icons.outlined.MusicNote
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Stop
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import coil.compose.AsyncImage
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatReference
import moe.kawaiimusic.agentdesk.data.ChatRole
import moe.kawaiimusic.agentdesk.data.describeChatActivity
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.AgentAvatar
import moe.kawaiimusic.agentdesk.ui.components.ChatRichContent
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.MICROPHONE_DENIED_MESSAGE
import moe.kawaiimusic.agentdesk.ui.components.MarkdownContent
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.ReferenceCard
import moe.kawaiimusic.agentdesk.ui.components.rememberWithMicrophone
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.CHAT_ATTACHMENT_MIME_TYPES
import moe.kawaiimusic.agentdesk.util.LocalFile
import moe.kawaiimusic.agentdesk.util.MediaKind
import moe.kawaiimusic.agentdesk.util.describeLocalFile
import moe.kawaiimusic.agentdesk.util.mediaKind
import moe.kawaiimusic.agentdesk.util.time
import moe.kawaiimusic.agentdesk.voice.HandsFreeEvent
import moe.kawaiimusic.agentdesk.voice.HandsFreePhase

@Composable
fun ChatScreen(
    viewModel: ChatViewModel,
    agent: Agent?,
    navigate: (Screen, Boolean) -> Unit,
    resolveUrl: (String) -> String,
    token: () -> String?,
) {
    val listState = rememberLazyListState()
    // 一覧は下端（index 0 = 最新）に固定しているので、最新へ戻すのは先頭への移動。
    LaunchedEffect(viewModel.scrollSignal, viewModel.sending) {
        if (listState.layoutInfo.totalItemsCount > 0) listState.animateScrollToItem(0)
    }
    // 画面に戻るたびに日付を確かめ、0 時を過ぎていれば今日の分（空のチャット欄）にする。
    LifecycleResumeEffect(viewModel) {
        viewModel.refreshIfNewDay()
        // アプリを離れたらハンズフリーを止める。
        onPauseOrDispose { viewModel.handsFree.stop(HandsFreeEvent.Leave) }
    }
    val openReference: (ChatReference) -> Unit = { ref -> Screen.fromHref(ref.href)?.let { navigate(it, true) } }

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 12.dp),
            horizontalArrangement = Arrangement.End,
        ) {
            Text(
                "共有ノート",
                fontSize = 13.sp,
                color = MaterialTheme.colorScheme.primary,
                // チャットから開いたノートは、保存するとチャットへ戻る。
                modifier = Modifier.clickable { navigate(Screen.Notes, true) },
            )
        }
        Divider()
        Box(Modifier.padding(horizontal = 16.dp)) { PageState(viewModel.loading, viewModel.error) }
        ChatMessageList(
            messages = if (viewModel.loading) emptyList() else viewModel.messages,
            agent = agent,
            listState = listState,
            openReference = openReference,
            resolveUrl = resolveUrl,
            token = token,
            modifier = Modifier.weight(1f).fillMaxWidth(),
            bottom = if (!viewModel.loading && viewModel.sending) {
                { Typing(describeChatActivity(agent?.name, viewModel.activity), viewModel.slow) }
            } else {
                null
            },
        )
        Composer(viewModel)
    }
    // 画面を離れたら聞き取りを止める。
    DisposableEffect(viewModel) { onDispose { viewModel.stopListening() } }
}

/**
 * 発言の一覧（チャットと過去の会話で共通）。
 *
 * 最新の発言を下端に固定する（`reverseLayout`・index 0 が最新）。上から順に並べて最後の発言へスクロール
 * していた頃は、Markdown や画像の高さが後から決まるたびに見ている位置がずれ、キーボードの開閉でも跳ねていた。
 * 下端を基準にすると、高さが変わるのは見ている位置より上（画面外）の発言だけになる。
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
            MessageRow(message, agent, openReference, resolveUrl, token)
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
                    Text(runCatching { time(message.createdAt) }.getOrDefault(""), fontSize = 11.sp, color = AgentColors.TextMedium)
                }
            }
            val shape = RoundedCornerShape(if (isAgent) 16.dp else 20.dp)
            Row(
                Modifier
                    .height(IntrinsicSize.Min)
                    .clip(shape)
                    .background(if (isAgent) AgentColors.Surface2 else AgentColors.PrimarySoft),
            ) {
                Column(Modifier.padding(start = 16.dp, end = 16.dp, top = if (isAgent) 10.dp else 9.dp, bottom = if (isAgent) 12.dp else 9.dp)) {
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

/**
 * 入力欄（TextField の最小高 56dp）と 48dp のボタンを下揃えにすると、1 行のときボタンが 4dp 下にずれる。
 * ボタンを持ち上げて 1 行の入力欄と中心を揃える（複数行では下端に揃ったまま）。
 */
private val ButtonLift = 4.dp

@Composable
private fun Typing(label: String, slow: Boolean) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        repeat(3) { Box(Modifier.size(5.dp).background(AgentColors.TextMedium, CircleShape)) }
        Text(" $label", fontSize = 12.sp, color = AgentColors.TextMedium)
        if (slow) Text("（時間がかかっています。しばらくお待ちください）", fontSize = 12.sp, color = AgentColors.TextMedium)
    }
}

/**
 * Discord 風の入力バー（＋で添付・本文・送信）。本文か添付のどちらかがあれば送信できる。
 * どちらも無いときは送信の代わりにマイクを出す（話すと文字起こしして、そのまま送る）。
 */
@Composable
private fun Composer(viewModel: ChatViewModel) {
    val context = LocalContext.current
    val withMicrophone = rememberWithMicrophone { viewModel.onMicDenied(MICROPHONE_DENIED_MESSAGE) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        viewModel.addFiles(uris.map { describeLocalFile(context.contentResolver, it) })
    }
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 8.dp)
            .background(AgentColors.Surface2, RoundedCornerShape(28.dp))
            .border(1.dp, AgentColors.Line, RoundedCornerShape(28.dp))
            .padding(6.dp),
    ) {
        if (viewModel.pendingFiles.isNotEmpty()) {
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.padding(6.dp)) {
                items(viewModel.pendingFiles.size) { index ->
                    val file = viewModel.pendingFiles[index]
                    PendingFile(file) { viewModel.removeFile(file) }
                }
            }
        }
        if (viewModel.composerError.isNotEmpty()) {
            Text(viewModel.composerError, color = AgentColors.Error, fontSize = 12.sp, modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp))
        }
        if (viewModel.handsFree.active) {
            HandsFreeBar(viewModel.handsFree.phase) { viewModel.handsFree.stop() }
        }
        Row(verticalAlignment = Alignment.Bottom) {
            IconButton(onClick = { picker.launch(CHAT_ATTACHMENT_MIME_TYPES) }, enabled = !viewModel.sending, modifier = Modifier.padding(bottom = ButtonLift)) {
                Icon(Icons.Outlined.AddCircle, contentDescription = "ファイルを添付", tint = AgentColors.TextMedium)
            }
            TextField(
                value = viewModel.draft,
                onValueChange = { viewModel.draft = it },
                enabled = !viewModel.sending,
                readOnly = viewModel.listening,
                placeholder = { Text(if (viewModel.listening) "聞いています…" else "メッセージを入力") },
                colors = TextFieldDefaults.colors(
                    focusedContainerColor = Color.Transparent,
                    unfocusedContainerColor = Color.Transparent,
                    disabledContainerColor = Color.Transparent,
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                    disabledIndicatorColor = Color.Transparent,
                ),
                modifier = Modifier
                    .weight(1f)
                    .heightIn(min = 48.dp, max = 200.dp)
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
            if (viewModel.sending && !viewModel.listening) {
                // 応答待ちの間は、マイク・送信の代わりに停止ボタン（間違えて送ったときに止める）。
                IconButton(
                    onClick = viewModel::stop,
                    enabled = !viewModel.stopping,
                    modifier = Modifier
                        .padding(bottom = ButtonLift)
                        .background(AgentColors.TextHigh, CircleShape),
                ) {
                    Icon(Icons.Outlined.Stop, contentDescription = "送信を取り消す", tint = Color.Black)
                }
            } else if (viewModel.listening || (viewModel.canListen && !viewModel.canSend)) {
                MicButton(
                    listening = viewModel.listening,
                    enabled = viewModel.listening || !viewModel.sending,
                    onClick = { if (viewModel.listening) viewModel.onMic() else withMicrophone { viewModel.onMic() } },
                    onLongClick = { withMicrophone { viewModel.startHandsFree() } },
                )
            } else if (viewModel.canSend) {
                IconButton(onClick = viewModel::send, enabled = !viewModel.sending, modifier = Modifier.padding(bottom = ButtonLift)) {
                    Icon(Icons.AutoMirrored.Outlined.Send, contentDescription = "送信", tint = MaterialTheme.colorScheme.primary)
                }
            }
        }
    }
}

/** 音声入力のボタン。聞き取り中は塗りつぶして止めるアイコンにする（押すとそこまでの文字で送る）。 */
// 長押しでハンズフリーモードにする（長押しを離したときは onClick を呼ばない）。
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MicButton(listening: Boolean, enabled: Boolean, onClick: () -> Unit, onLongClick: () -> Unit) {
    val haptics = LocalHapticFeedback.current
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .padding(bottom = ButtonLift)
            .size(48.dp)
            .clip(CircleShape)
            .then(if (listening) Modifier.background(MaterialTheme.colorScheme.primary, CircleShape) else Modifier)
            .combinedClickable(
                enabled = enabled,
                role = Role.Button,
                onLongClickLabel = "ハンズフリーで話す",
                onLongClick = if (listening) null else {
                    {
                        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                        onLongClick()
                    }
                },
                onClick = onClick,
            ),
    ) {
        Icon(
            if (listening) Icons.Outlined.Stop else Icons.Outlined.Mic,
            contentDescription = if (listening) "話し終えて送信" else "音声で入力（長押しでハンズフリー）",
            tint = if (listening) Color.Black else AgentColors.TextMedium.copy(alpha = if (enabled) 1f else 0.38f),
        )
    }
}

/** ハンズフリーモード中の表示と、止めるボタン。 */
@Composable
private fun HandsFreeBar(phase: HandsFreePhase, onStop: () -> Unit) {
    val label = when (phase) {
        HandsFreePhase.Listening -> "聞いています"
        HandsFreePhase.Sending -> "返事を待っています"
        HandsFreePhase.Speaking -> "読み上げています"
        else -> ""
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 4.dp, vertical = 2.dp)
            .background(Color.White.copy(alpha = 0.06f), RoundedCornerShape(999.dp))
            .padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
    ) {
        Icon(Icons.Outlined.GraphicEq, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp))
        Text(
            "ハンズフリー中・$label",
            color = MaterialTheme.colorScheme.primary,
            fontSize = 13.sp,
            modifier = Modifier.weight(1f).padding(start = 8.dp),
        )
        Text(
            "止める",
            color = Color.Black,
            fontSize = 12.sp,
            modifier = Modifier
                .clip(RoundedCornerShape(999.dp))
                .background(AgentColors.TextHigh)
                .clickable(role = Role.Button, onClick = onStop)
                .padding(horizontal = 12.dp, vertical = 6.dp),
        )
    }
}

/** 送信待ちの添付（画像はサムネイル、それ以外は種類のアイコンと名前）。 */
@Composable
private fun PendingFile(file: LocalFile, onRemove: () -> Unit) {
    Box(Modifier.size(72.dp)) {
        if (mediaKind(file.mimeType) == MediaKind.Image) {
            AsyncImage(
                model = file.uri,
                contentDescription = file.name,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize().border(1.dp, AgentColors.Line, RoundedCornerShape(12.dp)),
            )
        } else {
            Column(
                Modifier.fillMaxSize().background(AgentColors.Surface1, RoundedCornerShape(12.dp)).border(1.dp, AgentColors.Line, RoundedCornerShape(12.dp)).padding(4.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Icon(
                    when (mediaKind(file.mimeType)) {
                        MediaKind.Audio -> Icons.Outlined.MusicNote
                        MediaKind.Video -> Icons.Outlined.Movie
                        else -> Icons.Outlined.Description
                    },
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                )
                Text(file.name, fontSize = 9.sp, maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
            }
        }
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .size(22.dp)
                .background(Color.Black.copy(alpha = 0.7f), CircleShape)
                .clickable(onClick = onRemove),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Outlined.Close, contentDescription = "${file.name} を外す", tint = Color.White, modifier = Modifier.size(14.dp))
        }
    }
}
