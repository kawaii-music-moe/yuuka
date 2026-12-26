package moe.kawaiimusic.agentdesk.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.sp
import com.mikepenz.markdown.compose.components.markdownComponents
import com.mikepenz.markdown.compose.elements.highlightedCodeBlock
import com.mikepenz.markdown.compose.elements.highlightedCodeFence
import com.mikepenz.markdown.m3.Markdown
import com.mikepenz.markdown.m3.markdownColor
import com.mikepenz.markdown.m3.markdownTypography
import com.mikepenz.markdown.model.markdownAnimations
import com.mikepenz.markdown.model.rememberMarkdownState
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/**
 * Markdown 表示（PWA の `MarkdownContent`）。CommonMark / GFM（見出し・表・タスクリスト・リンク・打消し・
 * コードブロックのシンタックスハイライト）をネイティブの Compose で描く。生 HTML は解釈しない
 * （WebView を使わないため、PWA の DOMPurify 相当のサニタイズは不要）。
 *
 * チャットの一覧（LazyColumn）で使うため、高さが後から変わらないようにする。ライブラリの既定は
 * 「バックグラウンドで解析し終えるまで空 → 描画」かつ「大きさの変化をアニメーション」で、スクロールして
 * 発言が画面に入るたびに高さ 0 から伸びて一覧が跳ねていた。解析はその場で行い、アニメーションは切る。
 */
@Composable
fun MarkdownContent(source: String, modifier: Modifier = Modifier, fontSize: Int = 14) {
    val body = TextStyle(fontSize = fontSize.sp, lineHeight = (fontSize * 1.65).sp, color = AgentColors.TextHigh)
    Markdown(
        markdownState = rememberMarkdownState(source, immediate = true),
        modifier = modifier,
        colors = markdownColor(
            text = AgentColors.TextHigh,
            codeBackground = AgentColors.Surface2,
            inlineCodeBackground = AgentColors.Surface2,
            dividerColor = AgentColors.Line,
            tableBackground = AgentColors.Surface1,
        ),
        typography = markdownTypography(
            h1 = body.copy(fontSize = (fontSize * 1.35).sp),
            h2 = body.copy(fontSize = (fontSize * 1.2).sp),
            h3 = body.copy(fontSize = (fontSize * 1.05).sp),
            h4 = body,
            h5 = body,
            h6 = body,
            text = body,
            paragraph = body,
            ordered = body,
            bullet = body,
            list = body,
            code = body.copy(fontFamily = FontFamily.Monospace, fontSize = (fontSize * 0.9).sp),
            inlineCode = body.copy(fontFamily = FontFamily.Monospace, fontSize = (fontSize * 0.9).sp),
            quote = body.copy(color = AgentColors.TextMedium),
        ),
        components = markdownComponents(
            codeBlock = highlightedCodeBlock,
            codeFence = highlightedCodeFence,
        ),
        animations = markdownAnimations(animateTextSize = { this }),
    )
}
