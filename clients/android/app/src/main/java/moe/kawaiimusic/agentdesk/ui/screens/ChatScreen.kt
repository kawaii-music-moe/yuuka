package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import java.time.LocalDate
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.data.ChatReference
import moe.kawaiimusic.agentdesk.data.describeChatActivity
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.dayFromKey
import moe.kawaiimusic.agentdesk.voice.HandsFreeEvent

@Composable
fun ChatScreen(
    viewModel: ChatViewModel,
    agent: Agent?,
    navigate: (Screen, Boolean, LocalDate?) -> Unit,
    resolveUrl: (String) -> String,
    token: () -> String?,
) {
    val listState = rememberLazyListState()
    val scope = rememberCoroutineScope()
    // 一覧は下端（index 0 = 最新）に固定しているので、最新へ戻すのは先頭への移動。
    // 開いたとき未読があれば、その先頭を画面の上端に合わせる（応答待ちの再開で最新へ飛ばさない）。
    var anchoredSignal by remember { mutableIntStateOf(-1) }
    LaunchedEffect(viewModel.scrollSignal, viewModel.sending) {
        val unread = viewModel.unreadAnchorId
        val index = viewModel.messages.indexOfFirst { it.id == unread }
        if (unread != null && index >= 0) {
            val typing = if (viewModel.sending) 1 else 0
            listState.scrollItemTopToViewportTop(typing + viewModel.messages.size - 1 - index)
            anchoredSignal = viewModel.scrollSignal
            viewModel.unreadShown()
            return@LaunchedEffect
        }
        viewModel.unreadShown()
        if (anchoredSignal == viewModel.scrollSignal) return@LaunchedEffect
        if (listState.layoutInfo.totalItemsCount > 0) listState.animateScrollToItem(0)
    }
    // 画面を見ている間（RESUMED）、下端まで出た発言を読んだことにする（見ている間に届いた発言も）。
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(viewModel, listState) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            snapshotFlow { seenMessageIds(listState, viewModel) }.collect { viewModel.markRead(it) }
        }
    }
    // 画面に戻るたびに日付を確かめ、0 時を過ぎていれば今日の分（空のチャット欄）にする。
    LifecycleResumeEffect(viewModel) {
        viewModel.refreshIfNewDay()
        // アプリを離れたらハンズフリーを止める。
        onPauseOrDispose { viewModel.handsFree.stop(HandsFreeEvent.Leave) }
    }
    // 予定・収支のカードは、その日（その月）を開く。
    val openReference: (ChatReference) -> Unit = { ref -> Screen.fromHref(ref.href)?.let { navigate(it, true, dayFromKey(ref.date)) } }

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
                modifier = Modifier.clickable { navigate(Screen.Notes, true, null) },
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
            onReply = viewModel::startReply,
            // 引用を押したら返信先の発言を見せる（前の日の発言は今日のチャット欄に無いので何もしない）。
            onQuote = { id ->
                val index = viewModel.messages.indexOfFirst { it.id == id }
                if (index >= 0) {
                    val typing = if (viewModel.sending) 1 else 0
                    scope.launch { listState.scrollItemTopToViewportTop(typing + viewModel.messages.size - 1 - index) }
                }
            },
            bottom = if (!viewModel.loading && viewModel.sending) {
                { Typing(describeChatActivity(agent?.name, viewModel.activity), viewModel.slow) }
            } else {
                null
            },
        )
        ChatComposer(viewModel, agent?.name)
    }
    // 画面を離れたら聞き取りを止める。
    DisposableEffect(viewModel) { onDispose { viewModel.stopListening() } }
}

/**
 * 下端まで画面に出ている発言の id。一覧は下端基準（`reverseLayout`）なので、`offset` は発言の下端の位置。
 * 画面より上へ流れた発言は、一覧が下から積まれる以上もう下端を通り過ぎている（未読の判定は数値の最大で見る）。
 * 読み込み中と、未読の先頭へ合わせる前は空にする。
 */
private fun seenMessageIds(listState: LazyListState, viewModel: ChatViewModel): List<String> {
    if (viewModel.loading || viewModel.unreadAnchorId != null) return emptyList()
    val info = listState.layoutInfo
    return info.visibleItemsInfo
        .filter { it.offset >= info.viewportStartOffset }
        .mapNotNull { it.key as? String }
}

/**
 * index の発言の上端を、一覧の上端（上の余白の内側）に合わせる。`reverseLayout` では [LazyListState.scrollToItem] が
 * 発言の下端を一覧の下端に合わせるので、そこから「一覧の高さ − 発言の高さ」だけ新しい側へ戻す
 * （発言が一覧より高ければ、上端が見えるところまで古い側へ進める）。
 */
private suspend fun LazyListState.scrollItemTopToViewportTop(index: Int) {
    snapshotFlow { layoutInfo.totalItemsCount }.first { it > index }
    scrollToItem(index)
    val item = snapshotFlow { layoutInfo.visibleItemsInfo.firstOrNull { it.index == index } }.filterNotNull().first()
    val info = layoutInfo
    scrollBy((item.offset + item.size - (info.viewportEndOffset - info.afterContentPadding)).toFloat())
}

@Composable
private fun Typing(label: String, slow: Boolean) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            repeat(3) { Box(Modifier.size(5.dp).background(AgentColors.TextMedium, CircleShape)) }
            Text(" $label", fontSize = 12.sp, color = AgentColors.TextMedium)
        }
        // 「時間がかかっています」は入力中表示の下の行に出す（同じ行に詰めると細かく折り返される）。
        if (slow) Text("（時間がかかっています。しばらくお待ちください）", fontSize = 12.sp, color = AgentColors.TextMedium)
    }
}
