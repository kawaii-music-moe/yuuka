-- message_logs.is_notification: リマインド・予定・定期タスクなどの「お知らせ」をチャット画面にも
-- 出すための行（source='pwa'・role='assistant'）。チャットの返信ではないので、応答待ちの完了判定と
-- 取り残された会話の掃除からは外す。LLM コンテキストからは is_notice=1 で外す。
ALTER TABLE message_logs ADD COLUMN is_notification INTEGER NOT NULL DEFAULT 0;
