package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import moe.kawaiimusic.agentdesk.util.attempt

/** 画面の中身の読み込みの状態（`PageState` に渡す）。最初は読み込み中。 */
internal class PageLoad {
    var loading by mutableStateOf(true)
        private set
    var error by mutableStateOf("")
        private set

    /**
     * [block] で読み込む。読み直すときは前の案内を消し、失敗したら [failureMessage] を出す。
     * 途中で取り消された（表示する日を変えた・画面を離れた）ときは案内を出さない。
     */
    suspend fun load(failureMessage: String, block: suspend () -> Unit) {
        loading = true
        error = ""
        try {
            attempt(onFailure = { error = failureMessage }) { block() }
        } finally {
            loading = false
        }
    }
}
