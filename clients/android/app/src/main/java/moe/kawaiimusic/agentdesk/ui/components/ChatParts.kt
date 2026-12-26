package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import coil.compose.AsyncImage
import moe.kawaiimusic.agentdesk.data.ChatEmbed
import moe.kawaiimusic.agentdesk.data.ChatFile
import moe.kawaiimusic.agentdesk.data.ChatReference
import moe.kawaiimusic.agentdesk.data.ReferenceType
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.MediaKind
import moe.kawaiimusic.agentdesk.util.mediaKind
import java.time.LocalDate

private val ReferenceType.icon
    get() = when (this) {
        ReferenceType.Todo -> Icons.Outlined.CheckCircle
        ReferenceType.Calendar -> Icons.Outlined.CalendarMonth
        ReferenceType.Finance -> Icons.Outlined.AccountBalanceWallet
        ReferenceType.Note -> Icons.Outlined.Description
    }

private val ReferenceType.color
    get() = when (this) {
        ReferenceType.Todo -> AgentColors.Primary
        ReferenceType.Calendar -> Color(0xFF8AB4F8)
        ReferenceType.Finance -> Color(0xFF81C995)
        ReferenceType.Note -> Color(0xFFFDD663)
    }

/**
 * チャットから TODO・カレンダー・家計・共有ノートを開く参照カード（PWA の `ReferenceCard`）。登録・変更した記録なら、
 * 何をしたか・タイトル・日時や金額が入っている。日付のある予定は、アイコンの代わりに日めくりを出す。
 */
@Composable
fun ReferenceCard(reference: ChatReference, onOpen: (ChatReference) -> Unit) {
    Row(
        modifier = Modifier
            .padding(top = 8.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .border(1.dp, AgentColors.Line, RoundedCornerShape(12.dp))
            .background(AgentColors.Surface1)
            .clickable { onOpen(reference) }
            .padding(start = 12.dp, end = 8.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        val color = reference.type.color
        val day = reference.date
            ?.takeIf { reference.type == ReferenceType.Calendar }
            ?.let { runCatching { LocalDate.parse(it) }.getOrNull() }
        Column(
            Modifier.size(42.dp).background(color.copy(alpha = 0.16f), RoundedCornerShape(10.dp)),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            if (day != null) {
                Text("${day.monthValue}月", fontSize = 10.sp, lineHeight = 12.sp, color = color)
                Text("${day.dayOfMonth}", fontSize = 18.sp, lineHeight = 20.sp, fontWeight = FontWeight.Bold)
            } else {
                Icon(reference.type.icon, contentDescription = null, tint = color)
            }
        }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (!reference.meta.isNullOrEmpty()) {
                Text(reference.meta, fontSize = 11.sp, lineHeight = 15.sp, fontWeight = FontWeight.SemiBold, color = color)
            }
            Text(reference.title, fontSize = 14.sp, lineHeight = 20.sp, fontWeight = FontWeight.SemiBold)
            Text(reference.description, fontSize = 12.sp, lineHeight = 17.sp, color = AgentColors.TextMedium)
        }
        Icon(Icons.Outlined.ChevronRight, contentDescription = null, tint = AgentColors.TextMedium)
    }
}

private fun accent(color: Long?): Color? = color?.let { Color(0xFF000000 or (it and 0xFFFFFF)) }

/**
 * エージェント返信のリッチコンテンツ（Discord Embed 相当の埋め込みとファイル添付・PWA の `ChatRichContent`）。
 * ファイルの実体は認証必須の同一オリジン URL なので、画像は Bearer 付きで読み込み、それ以外はダウンロードする。
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ChatRichContent(
    embeds: List<ChatEmbed>?,
    files: List<ChatFile>?,
    resolveUrl: (String) -> String,
    token: () -> String?,
) {
    if (embeds.isNullOrEmpty() && files.isNullOrEmpty()) return
    val context = LocalContext.current
    var preview by remember { mutableStateOf<ChatFile?>(null) }
    Column(Modifier.padding(top = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        embeds?.forEach { embed ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .height(IntrinsicSize.Min)
                    .border(1.dp, AgentColors.Line, RoundedCornerShape(2.dp))
                    .background(AgentColors.Surface2, RoundedCornerShape(2.dp)),
            ) {
                Box(Modifier.width(4.dp).fillMaxHeight().background(accent(embed.color) ?: MaterialTheme.colorScheme.primary))
                Column(Modifier.padding(horizontal = 12.dp, vertical = 9.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    embed.title?.let { Text(it, fontSize = 14.sp, fontWeight = FontWeight.Bold) }
                    embed.description?.let { MarkdownContent(it, fontSize = 13) }
                    if (!embed.fields.isNullOrEmpty()) {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            embed.fields.forEach { field ->
                                Column(if (field.inline) Modifier.widthIn(min = 130.dp) else Modifier.fillMaxWidth()) {
                                    Text(field.name, fontSize = 12.sp, fontWeight = FontWeight.Bold, color = AgentColors.TextMedium)
                                    MarkdownContent(field.value, fontSize = 13)
                                }
                            }
                        }
                    }
                    embed.footer?.let { Text(it, fontSize = 11.sp, color = AgentColors.TextMedium) }
                }
            }
        }
        if (!files.isNullOrEmpty()) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                files.forEach { file ->
                    if (file.isImage) {
                        AsyncImage(
                            model = resolveUrl(file.url),
                            contentDescription = file.name,
                            contentScale = ContentScale.Fit,
                            modifier = Modifier
                                .heightIn(max = 320.dp)
                                .border(1.dp, AgentColors.Line, RoundedCornerShape(2.dp))
                                .background(Color.White)
                                .clickable { preview = file },
                        )
                    } else if (mediaKind(file.mimeType) == MediaKind.Audio || mediaKind(file.mimeType) == MediaKind.Video) {
                        // 音声・動画はその場で再生する（PWA の <audio>/<video controls>）。
                        MediaAttachment(file, resolveUrl(file.url), token)
                    } else {
                        Row(
                            Modifier
                                .border(BorderStroke(1.dp, AgentColors.PrimaryBorder), RoundedCornerShape(2.dp))
                                .background(AgentColors.PrimarySoft)
                                .clickable { downloadAttachment(context, resolveUrl(file.url), file.name, file.mimeType, token()) }
                                .padding(horizontal = 10.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(Icons.Outlined.Download, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp))
                            Text(file.name, fontSize = 13.sp, color = MaterialTheme.colorScheme.primary)
                        }
                    }
                }
            }
        }
    }
    preview?.let { file ->
        // PWA は画像を新しいタブで開く。ネイティブでは全画面プレビュー + ダウンロード。
        Dialog(onDismissRequest = { preview = null }, properties = DialogProperties(usePlatformDefaultWidth = false)) {
            Column(Modifier.fillMaxSize().background(Color.Black)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { preview = null }) {
                        Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "閉じる", tint = Color.White)
                    }
                    Text(file.name, color = Color.White, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    IconButton(onClick = { downloadAttachment(context, resolveUrl(file.url), file.name, file.mimeType, token()) }) {
                        Icon(Icons.Outlined.Download, contentDescription = "ダウンロード", tint = Color.White)
                    }
                }
                AsyncImage(
                    model = resolveUrl(file.url),
                    contentDescription = file.name,
                    contentScale = ContentScale.Fit,
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }
    }
}
