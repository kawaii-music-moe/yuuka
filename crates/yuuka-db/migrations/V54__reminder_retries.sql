-- 届かなかったリマインドを送り直す間隔を延ばすための記録（issue #374）。
--
-- *_failures は続けて失敗した回数、*_next_at は次に送り直す時刻（NULL ならすぐ送ってよい）。今ある行は 0 回・NULL。
ALTER TABLE reminders ADD COLUMN send_failures INTEGER NOT NULL DEFAULT 0;
ALTER TABLE reminders ADD COLUMN send_next_at TEXT;
ALTER TABLE todos ADD COLUMN due_remind_failures INTEGER NOT NULL DEFAULT 0;
ALTER TABLE todos ADD COLUMN due_remind_next_at TEXT;
