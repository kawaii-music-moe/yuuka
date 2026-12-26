package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/** PWA の `PageTitle`。 */
@Composable
fun PageTitle(title: String, description: String? = null, actions: (@Composable RowScope.() -> Unit)? = null) {
    Row(
        modifier = Modifier.fillMaxWidth().padding(bottom = 18.dp),
        verticalAlignment = Alignment.Top,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, fontSize = 21.sp, fontWeight = FontWeight.Bold)
            if (description != null) {
                Text(description, fontSize = 13.sp, color = AgentColors.TextMedium, modifier = Modifier.padding(top = 4.dp))
            }
        }
        if (actions != null) Row(horizontalArrangement = Arrangement.spacedBy(8.dp), content = actions)
    }
}

/** PWA の `PageState`（読み込み中 / エラー）。 */
@Composable
fun PageState(loading: Boolean, error: String?) {
    when {
        loading -> StateText("読み込み中です。")
        !error.isNullOrEmpty() -> StateText(error, color = AgentColors.Error)
    }
}

@Composable
fun StateText(text: String, color: Color = AgentColors.TextMedium) {
    Text(text, color = color, fontSize = 14.sp, modifier = Modifier.padding(vertical = 20.dp))
}

@Composable
fun ErrorText(text: String?, modifier: Modifier = Modifier) {
    if (!text.isNullOrEmpty()) Text(text, color = AgentColors.Error, fontSize = 13.sp, modifier = modifier)
}

@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier) {
    Text(text, fontSize = 14.sp, fontWeight = FontWeight.Bold, modifier = modifier.padding(bottom = 8.dp))
}

@Composable
fun Divider() = HorizontalDivider(color = AgentColors.Line, thickness = 1.dp)

/** 左に紫の帯がある強調ボックス（health-line / notice / integration）。 */
@Composable
fun AccentBox(modifier: Modifier = Modifier, accent: Color = MaterialTheme.colorScheme.primary, content: @Composable RowScope.() -> Unit) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .height(IntrinsicSize.Min)
            .background(AgentColors.PrimarySoft),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(accent))
        Spacer(Modifier.width(12.dp))
        Row(
            modifier = Modifier.weight(1f).padding(vertical = 10.dp).padding(end = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            content = content,
        )
    }
}

/** 一定時間だけ true になる「保存しました」表示（PWA の `useSavedNotice`）。 */
class SavedNotice {
    var visible by mutableStateOf(false)
        private set
    internal var serial by mutableStateOf(0)
        private set

    fun show() {
        visible = true
        serial++
    }

    internal fun hide() {
        visible = false
    }
}

@Composable
fun rememberSavedNotice(durationMs: Long = 2_500): SavedNotice {
    val notice = remember { SavedNotice() }
    LaunchedEffect(notice.serial) {
        if (notice.visible) {
            delay(durationMs)
            notice.hide()
        }
    }
    return notice
}
