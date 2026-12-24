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

    /** いちばん新しい [load] の番号。 */
    private var latest = 0

    /**
     * [block] で読み込む。読み直すときは前の案内を消し、失敗したら [failureMessage] を出す。
     * 途中で取り消された（表示する日を変えた・画面を離れた）ときは案内を出さない。取り消した読み込みは次の読み込みが
     * 始まった後に終わることもあるので、「読み込み中」を消すのは最新の読み込みだけにする。
     */
    suspend fun load(failureMessage: String, block: suspend () -> Unit) {
        val current = ++latest
        loading = true
        error = ""
        try {
            attempt(onFailure = { error = failureMessage }) { block() }
        } finally {
            if (current == latest) loading = false
        }
    }
}
