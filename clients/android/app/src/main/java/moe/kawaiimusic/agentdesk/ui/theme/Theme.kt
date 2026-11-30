package moe.kawaiimusic.agentdesk.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

// client/pwa/src/styles/base.css の配色（ダーク・Material 風）をそのまま使う。
object AgentColors {
    val Primary = Color(0xFFBB86FC)
    val PrimaryHover = Color(0xFFCDA3FF)
    val PrimarySoft = Color(0x1FBB86FC) // rgba(187,134,252,.12)
    val PrimaryBorder = Color(0x6BBB86FC) // rgba(187,134,252,.42)
    val Line = Color(0x1FFFFFFF) // rgba(255,255,255,.12)
    val Field = Color(0x33FFFFFF) // rgba(255,255,255,.2)
    val Background = Color(0xFF121212)
    val Surface1 = Color(0xFF1D1D1D)
    val Surface2 = Color(0xFF212121)
    val TextHigh = Color(0xDEFFFFFF) // .87
    val TextMedium = Color(0x99FFFFFF) // .6
    val Error = Color(0xFFCF6679)
    val Expense = Color(0xFFB42318)
}

private val scheme = darkColorScheme(
    primary = AgentColors.Primary,
    onPrimary = Color.Black,
    primaryContainer = AgentColors.PrimarySoft,
    onPrimaryContainer = AgentColors.Primary,
    secondary = AgentColors.Primary,
    onSecondary = Color.Black,
    secondaryContainer = AgentColors.PrimarySoft,
    onSecondaryContainer = AgentColors.Primary,
    background = AgentColors.Background,
    onBackground = AgentColors.TextHigh,
    surface = AgentColors.Surface1,
    onSurface = AgentColors.TextHigh,
    surfaceVariant = AgentColors.Surface2,
    onSurfaceVariant = AgentColors.TextMedium,
    surfaceContainer = AgentColors.Surface1,
    surfaceContainerHigh = AgentColors.Surface2,
    surfaceContainerHighest = AgentColors.Surface2,
    outline = AgentColors.Field,
    outlineVariant = AgentColors.Line,
    error = AgentColors.Error,
)

@Composable
fun AgentDeskTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = scheme,
        shapes = Shapes(
            extraSmall = RoundedCornerShape(2.dp),
            small = RoundedCornerShape(4.dp),
            medium = RoundedCornerShape(4.dp),
            large = RoundedCornerShape(8.dp),
        ),
        content = content,
    )
}
