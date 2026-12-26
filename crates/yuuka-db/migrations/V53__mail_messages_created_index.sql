-- 保存期間を過ぎたメールを毎分探すための索引（issue #374）。無いと、保存しているメールを毎回すべて読む。
CREATE INDEX idx_mail_messages_created ON mail_messages(user_id, bot_id, created_at);
