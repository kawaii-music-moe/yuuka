package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import kotlin.math.abs

/** ホイールの 1 行の高さと、見える行数（中央が選択中）。 */
private val WheelItemHeight = 44.dp
private const val WHEEL_VISIBLE_ITEMS = 5

/** 端まで行っても止まらず回り続けるよう、値の並びを何周分並べるか。 */
private const val WHEEL_LOOPS = 1_000

/**
 * iOS の時刻ホイールのような、上下にスワイプして値を選ぶ列。`0 until count` を `"%02d"` で表示し、端は反対側へつながる。
 * 指を離すと中央の行に止まり、中央の行が選択中の値になる。
 */
@Composable
fun WheelPicker(
    count: Int,
    value: Int,
    onValueChange: (Int) -> Unit,
    modifier: Modifier = Modifier,
    contentDescription: String? = null,
) {
    val total = count * WHEEL_LOOPS
    // 真ん中の周から始める（どちらへ回しても端に当たらない）。
    val initialIndex = remember(count) { (WHEEL_LOOPS / 2) * count + value.coerceIn(0, count - 1) }
    val state = rememberLazyListState(initialFirstVisibleItemIndex = initialIndex)
    val fling = rememberSnapFlingBehavior(lazyListState = state, snapPosition = SnapPosition.Center)
    val centerIndex by remember {
        derivedStateOf {
            val info = state.layoutInfo
            val center = (info.viewportStartOffset + info.viewportEndOffset) / 2
            info.visibleItemsInfo.minByOrNull { abs(it.offset + it.size / 2 - center) }?.index ?: initialIndex
        }
    }
    val latest by rememberUpdatedState(onValueChange)
    LaunchedEffect(state, count) {
        snapshotFlow { centerIndex % count }.collect { latest(it) }
    }
    val padding = WheelItemHeight * (WHEEL_VISIBLE_ITEMS / 2)
    val described = if (contentDescription == null) Modifier else Modifier.semantics { stateDescription = "$contentDescription ${centerIndex % count}" }
    Box(modifier.height(WheelItemHeight * WHEEL_VISIBLE_ITEMS).then(described), contentAlignment = Alignment.Center) {
        LazyColumn(
            state = state,
            flingBehavior = fling,
            contentPadding = PaddingValues(vertical = padding),
            horizontalAlignment = Alignment.CenterHorizontally,
            modifier = Modifier.fillMaxWidth(),
        ) {
            items(total) { index ->
                val selected = index == centerIndex
                val distance = abs(index - centerIndex)
                Box(Modifier.height(WheelItemHeight).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    Text(
                        "%02d".format(index % count),
                        fontSize = if (selected) 28.sp else 22.sp,
                        fontWeight = if (selected) FontWeight.Medium else FontWeight.Light,
                        color = when {
                            selected -> AgentColors.TextHigh
                            distance == 1 -> AgentColors.TextMedium
                            else -> AgentColors.TextMedium.copy(alpha = 0.45f)
                        },
                    )
                }
            }
        }
    }
}

/** 24 時間表記の「時 : 分」のホイール。 */
@Composable
fun TimeWheel(hour: Int, minute: Int, onChange: (hour: Int, minute: Int) -> Unit, modifier: Modifier = Modifier) {
    val currentHour by rememberUpdatedState(hour)
    val currentMinute by rememberUpdatedState(minute)
    Box(modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        // 選択中の行の帯（中央）。
        Box(
            Modifier
                .fillMaxWidth()
                .height(WheelItemHeight)
                .background(AgentColors.PrimarySoft, RoundedCornerShape(10.dp)),
        )
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center) {
            WheelPicker(24, hour, { onChange(it, currentMinute) }, Modifier.width(WheelColumnWidth), contentDescription = "時")
            Text(":", fontSize = 26.sp, fontWeight = FontWeight.Medium, color = AgentColors.TextHigh)
            WheelPicker(60, minute, { onChange(currentHour, it) }, Modifier.width(WheelColumnWidth), contentDescription = "分")
        }
    }
}

private val WheelColumnWidth: Dp = 84.dp
