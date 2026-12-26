package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.animation.core.animate
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Reply
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import kotlin.math.roundToInt

/** 指を離したときに返信になる移動量。 */
private val ReplyDistance = 56.dp

/** 返信になる位置を超えた分は、重くして止まりを伝える。 */
private const val RESISTANCE = 0.25f

/** 指の移動量（左が負・px）から、発言をずらす量（0 以下）を決める。返信になる位置から先は少しだけ動く。 */
internal fun swipeReplyOffset(drag: Float, threshold: Float): Float = when {
    drag >= 0f -> 0f
    drag >= -threshold -> drag
    else -> -threshold + (drag + threshold) * RESISTANCE
}

/**
 * 左へスワイプすると返信になる（PWA の `swipeReply.ts` と同じ操作）。縦スクロールと、発言の中の横スクロール
 * （コードや表）はそのまま使える。スワイプできない利用者には、読み上げの操作メニューに「返信」を出す。
 * [onReply] が null（過去の会話・送信中の発言）なら何もしない。
 */
@Composable
fun SwipeToReply(onReply: (() -> Unit)?, content: @Composable () -> Unit) {
    val haptics = LocalHapticFeedback.current
    val threshold = with(LocalDensity.current) { ReplyDistance.toPx() }
    var drag by remember { mutableFloatStateOf(0f) }
    val state = rememberDraggableState { delta ->
        val before = drag
        // 右へは動かさない（右へ戻しすぎた分をためない）。
        drag = (drag + delta).coerceAtMost(0f)
        if (before > -threshold && drag <= -threshold) haptics.performHapticFeedback(HapticFeedbackType.LongPress)
    }
    Box(
        Modifier
            .fillMaxWidth()
            .draggable(
                state = state,
                orientation = Orientation.Horizontal,
                enabled = onReply != null,
                onDragStopped = {
                    if (drag <= -threshold) onReply?.invoke()
                    animate(drag, 0f) { value, _ -> drag = value }
                },
            )
            .semantics {
                if (onReply != null) {
                    customActions = listOf(
                        CustomAccessibilityAction("返信") {
                            onReply()
                            true
                        },
                    )
                }
            },
    ) {
        if (drag < 0f) {
            val armed = drag <= -threshold
            Box(
                Modifier
                    .align(Alignment.CenterEnd)
                    .graphicsLayer { alpha = (-drag / threshold).coerceIn(0f, 1f) }
                    .size(32.dp)
                    .background(if (armed) AgentColors.Primary else AgentColors.Surface2, CircleShape),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    Icons.AutoMirrored.Outlined.Reply,
                    contentDescription = null,
                    tint = if (armed) Color.Black else AgentColors.TextMedium,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
        Box(Modifier.fillMaxWidth().offset { IntOffset(swipeReplyOffset(drag, threshold).roundToInt(), 0) }) { content() }
    }
}
