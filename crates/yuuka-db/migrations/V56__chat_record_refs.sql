-- message_logs.record_refs: その応答でエージェントが登録・変更した記録（予定・収支・ToDo・ノート）の JSON 配列
-- （`yuuka_core::RecordPart`）。PWA / Android のチャットで、日付やタイトルの入った参照カードとして出す。
-- 発言した時点の内容の控えで、後から記録を直しても変わらない。既存行と、何も登録しなかった応答は NULL。
--
-- PWA の返信先は、既存の message_logs.reply_to_msg_id に `log:<message_logs.id>` で入れる（列の追加は要らない）。
ALTER TABLE message_logs ADD COLUMN record_refs TEXT;
