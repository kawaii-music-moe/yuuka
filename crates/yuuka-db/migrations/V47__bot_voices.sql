-- 読み上げの声（Irodori-TTS の話者条件）を利用者ごとから Bot ごとに移す。声は管理画面の Bot の「声」ページで
-- Bot を管理できる人（作成者・管理者）が作り、その Bot と話す人は誰でも（共有相手も）同じ声で読み上げを聞く。
-- 利用者ごとの声（client_voices・V36）は引き継がずに捨てる（声は管理画面で作り直す）。
--
-- 列の意味は V36 と同じ。speaker_state は f32（リトルエンディアン）の tokens × 768 行列、speaker_mask は長さ
-- tokens の bool の JSON 配列、speaker_model は話者条件を作ったモデルの系統。active = 1 の声がその Bot の
-- 読み上げに使う声で、Bot ごとに高々 1 つ（無ければ PWA・Android は特徴から作る既定の声で読む）。
DROP TABLE IF EXISTS client_voices;

CREATE TABLE bot_voices (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        bot_id TEXT NOT NULL,
        name TEXT NOT NULL,
        caption TEXT NOT NULL DEFAULT '',
        source TEXT NOT NULL CHECK (source IN ('sample', 'design')),
        seconds REAL NOT NULL DEFAULT 0,
        speaker_model TEXT NOT NULL,
        tokens INTEGER NOT NULL CHECK (tokens > 0),
        speaker_state BLOB NOT NULL,
        speaker_mask TEXT NOT NULL,
        active INTEGER NOT NULL DEFAULT 0 CHECK (active IN (0, 1)),
        created_by TEXT NOT NULL DEFAULT '',
        created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
      );
CREATE INDEX idx_bot_voices_bot ON bot_voices(bot_id, id);
CREATE UNIQUE INDEX idx_bot_voices_active ON bot_voices(bot_id) WHERE active = 1;
