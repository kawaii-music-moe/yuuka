package moe.kawaiimusic.agentdesk.data

/**
 * サーバー（crates/yuuka-gemini/src/client.rs の `ALLOWED_MODELS`）が `PUT /api/client/settings` で
 * 受け付けるモデルの一覧。client/pwa/src/api/models.ts と同じ内容に保つこと。
 */
val GEMINI_MODELS = listOf(
    "gemini-3.5-flash",
    "gemini-3.1-flash-lite",
    "gemini-2.5-pro",
    "gemini-2.5-flash",
    "gemini-2.5-flash-lite",
)

/** サーバー側の既定モデル（`yuuka_gemini::DEFAULT_MODEL`）。 */
const val DEFAULT_GEMINI_MODEL = "gemini-3.1-flash-lite"
