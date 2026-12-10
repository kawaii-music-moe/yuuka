package moe.kawaiimusic.agentdesk.util

import kotlinx.coroutines.CancellationException

/**
 * 失敗しても構わない処理（表示のおまけ・後片付け・取れなければ前の値で続けるもの）を実行する。失敗したら null。
 * コルーチンのキャンセルだけはそのまま投げる（握りつぶすと止めたはずの処理が続いてしまう）。
 */
inline fun <T> ignoringFailure(block: () -> T): T? = try {
    block()
} catch (e: CancellationException) {
    throw e
} catch (_: Exception) {
    null
}
