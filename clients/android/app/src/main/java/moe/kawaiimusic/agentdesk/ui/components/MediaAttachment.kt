package moe.kawaiimusic.agentdesk.ui.components

import android.media.MediaPlayer
import android.net.Uri
import android.widget.MediaController
import android.widget.VideoView
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Pause
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import moe.kawaiimusic.agentdesk.data.ChatFile
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.MediaKind
import moe.kawaiimusic.agentdesk.util.mediaKind

/** 認証必須の添付を読むためのヘッダー（同一オリジンの http(s) の URL のときだけ付ける。端末のファイルには付けない）。 */
private fun authHeaders(url: String, token: String?): Map<String, String> =
    if (token != null && (url.startsWith("http://") || url.startsWith("https://"))) mapOf("Authorization" to "Bearer $token") else emptyMap()

/** チャットの音声・動画の添付をその場で再生する（PWA の `<audio controls>`・`<video controls>`）。 */
@Composable
fun MediaAttachment(file: ChatFile, url: String, token: () -> String?) {
    if (mediaKind(file.mimeType) == MediaKind.Video) VideoAttachment(url, token()) else AudioAttachment(file.name, url, token())
}

@Composable
private fun AudioAttachment(name: String, url: String, token: String?) {
    val context = LocalContext.current
    var player by remember(url) { mutableStateOf<MediaPlayer?>(null) }
    var playing by remember(url) { mutableStateOf(false) }
    DisposableEffect(url) {
        onDispose {
            player?.release()
            player = null
        }
    }
    fun toggle() {
        val current = player
        if (current == null) {
            val created = MediaPlayer()
            runCatching {
                created.setDataSource(context, Uri.parse(url), authHeaders(url, token))
                created.setOnPreparedListener {
                    it.start()
                    playing = true
                }
                created.setOnCompletionListener { playing = false }
                created.setOnErrorListener { _, _, _ ->
                    playing = false
                    true
                }
                created.prepareAsync()
                player = created
            }.onFailure { created.release() }
        } else if (current.isPlaying) {
            current.pause()
            playing = false
        } else {
            current.start()
            playing = true
        }
    }
    Row(
        Modifier
            .widthIn(max = 320.dp)
            .fillMaxWidth()
            .border(1.dp, AgentColors.Line, RoundedCornerShape(20.dp))
            .background(AgentColors.Surface2, RoundedCornerShape(20.dp))
            .padding(end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        IconButton(onClick = ::toggle) {
            Icon(
                if (playing) Icons.Outlined.Pause else Icons.Outlined.PlayArrow,
                contentDescription = if (playing) "一時停止" else "再生",
                tint = MaterialTheme.colorScheme.primary,
            )
        }
        Text(name, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

/** 動画の再生の段階。 */
private enum class VideoPhase { Idle, Preparing, Ready }

/**
 * 動画。[VideoView] は作って URL を渡した時点でダウンロードとデコーダーの確保を始めるので、再生を押すまでは作らず、
 * 黒い枠と再生ボタンだけを出す（一覧に動画が並んでいても、見ない分は読み込まない）。
 */
@Composable
private fun VideoAttachment(url: String, token: String?) {
    var phase by remember(url) { mutableStateOf(VideoPhase.Idle) }
    Box(
        Modifier
            .widthIn(max = 360.dp)
            .fillMaxWidth()
            .height(220.dp)
            .background(Color.Black)
            .border(1.dp, AgentColors.Line, RoundedCornerShape(2.dp)),
        contentAlignment = Alignment.Center,
    ) {
        if (phase == VideoPhase.Idle) {
            IconButton(onClick = { phase = VideoPhase.Preparing }, modifier = Modifier.size(64.dp)) {
                Icon(Icons.Outlined.PlayArrow, contentDescription = "動画を再生", tint = Color.White, modifier = Modifier.size(48.dp))
            }
        } else {
            AndroidView(
                factory = { context ->
                    VideoView(context).apply {
                        val controller = MediaController(context)
                        controller.setAnchorView(this)
                        setMediaController(controller)
                        setOnPreparedListener { phase = VideoPhase.Ready }
                        // 案内のダイアログは VideoView に任せ（false を返す）、押し直せるよう再生ボタンに戻す。
                        setOnErrorListener { _, _, _ ->
                            phase = VideoPhase.Idle
                            false
                        }
                        setVideoURI(Uri.parse(url), authHeaders(url, token))
                        start()
                    }
                },
                onRelease = { it.stopPlayback() },
                modifier = Modifier.fillMaxSize(),
            )
            if (phase == VideoPhase.Preparing) CircularProgressIndicator()
        }
    }
}
