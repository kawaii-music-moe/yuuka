-- Google Drive へのバックアップの、Bot ごとの状態（issue #374）。
--
-- 失敗した Bot だけを、間隔を空けて送り直すために使う。行が無い Bot（まだ 1 度もこの仕組みで送っていない）は、
-- 利用者ごとの users.backup_last_run_at を前回の実行とみなす。
CREATE TABLE bot_backup_state (
    bot_id TEXT PRIMARY KEY,
    last_run_at TEXT,                      -- 最後に送れた回の時刻
    failures INTEGER NOT NULL DEFAULT 0,   -- 続けて失敗した回数
    retry_at TEXT,                         -- 失敗したあと、次に試す時刻
    FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
);
