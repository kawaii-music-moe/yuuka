package moe.kawaiimusic.agentdesk.util

import kotlinx.coroutines.CancellationException

/**
 * [block] を実行し、失敗したら [onFailure]（案内文を出すなど）の結果を返す。
 * コルーチンのキャンセルだけはそのまま投げる（握りつぶすと止めたはずの処理が続いてしまう）。
 */
inline fun <T> attempt(onFailure: (Exception) -> T, block: () -> T): T = try {
    block()
} catch (e: CancellationException) {
    throw e
} catch (e: Exception) {
    onFailure(e)
}

/** 失敗しても構わない処理（表示のおまけ・後片付け・取れなければ前の値で続けるもの）を実行する。失敗したら null。 */
inline fun <T> ignoringFailure(block: () -> T): T? = attempt(onFailure = { null }, block = block)
