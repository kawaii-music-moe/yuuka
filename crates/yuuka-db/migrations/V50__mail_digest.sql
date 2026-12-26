-- メールの受信・要約・報告（issue #263 の最初の版）。
--
-- データはすべて利用者 × Bot（user_id + bot_id）に属する。利用者か Bot が消えれば一緒に消える。受信したメールと
-- 同期位置は Google アカウントにも紐づき、Google 連携を解除すると消える（Google の利用者データを残さない）。
-- Drive バックアップと Bot のパッケージには入れない（yuuka-google の表の一覧に足さない）。

-- その Google アカウントで Gmail の読み取り（gmail.readonly）を許可したか。トークン応答の scope で毎回決める。
ALTER TABLE user_google_accounts ADD COLUMN gmail_granted INTEGER NOT NULL DEFAULT 0 CHECK (gmail_granted IN (0, 1));

-- 利用者 × Bot の設定。行が無い・enabled = 0 なら何もしない（既定はオフ）。
-- consented_at は、メール本文を Gemini API へ送ることなどの説明に同意した日時。
-- digest_from は、まとめの予定時刻を数える起点（この時刻より後で最初の予定が来たら 1 通にまとめる）。
CREATE TABLE mail_settings (
        user_id TEXT NOT NULL,
        bot_id TEXT NOT NULL,
        enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
        consented_at TEXT,
        digest_cron TEXT NOT NULL DEFAULT '0 8,18 * * *',
        urgent_enabled INTEGER NOT NULL DEFAULT 1 CHECK (urgent_enabled IN (0, 1)),
        retention_days INTEGER NOT NULL DEFAULT 30 CHECK (retention_days BETWEEN 7 AND 365),
        digest_from TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        PRIMARY KEY (user_id, bot_id),
        FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
        FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE
      );

-- Gmail の同期位置。history_id が NULL なら次の同期で現在の位置を起点にする（過去のメールは取り込まない）。
CREATE TABLE mail_sync_states (
        user_id TEXT NOT NULL,
        bot_id TEXT NOT NULL,
        account_id INTEGER NOT NULL,
        history_id TEXT,
        status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'error', 'needs_reauth', 'not_granted')),
        failures INTEGER NOT NULL DEFAULT 0,
        last_error TEXT,
        last_synced_at TEXT,
        next_sync_at TEXT,
        updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        PRIMARY KEY (user_id, bot_id),
        FOREIGN KEY (user_id, bot_id) REFERENCES mail_settings(user_id, bot_id) ON DELETE CASCADE,
        FOREIGN KEY (account_id) REFERENCES user_google_accounts(id) ON DELETE CASCADE
      );
CREATE INDEX idx_mail_sync_states_account ON mail_sync_states(account_id);

-- 除外ルール（Yuuka の内部だけで使う。Gmail のフィルターは変えない）。priority の小さい順・同じなら id の小さい順に
-- 見て、最初に一致したものを使う。conditions は {field, op, value} の JSON 配列。
CREATE TABLE mail_rules (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id TEXT NOT NULL,
        bot_id TEXT NOT NULL,
        name TEXT NOT NULL,
        enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
        priority INTEGER NOT NULL DEFAULT 100,
        effect TEXT NOT NULL DEFAULT 'skip_ai' CHECK (effect IN ('skip_ai', 'process')),
        match_type TEXT NOT NULL DEFAULT 'all' CHECK (match_type IN ('all', 'any')),
        conditions TEXT NOT NULL,
        version INTEGER NOT NULL DEFAULT 1,
        created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        FOREIGN KEY (user_id, bot_id) REFERENCES mail_settings(user_id, bot_id) ON DELETE CASCADE
      );
CREATE INDEX idx_mail_rules_scope ON mail_rules(user_id, bot_id, priority, id);

-- 通知の予定と結果。送る前に sending にし、結果が分かったら sent / pending（再試行）/ failed にする。
-- sending のまま止まった行（送信中にサーバーが落ちた）は unknown にして、自動では送り直さない。
CREATE TABLE mail_deliveries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id TEXT NOT NULL,
        bot_id TEXT NOT NULL,
        kind TEXT NOT NULL CHECK (kind IN ('digest', 'urgent', 'reauth')),
        dedupe_key TEXT NOT NULL,
        status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'sending', 'sent', 'failed', 'unknown')),
        skipped_count INTEGER NOT NULL DEFAULT 0,
        attempts INTEGER NOT NULL DEFAULT 0,
        next_attempt_at TEXT,
        created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        sent_at TEXT,
        UNIQUE (user_id, bot_id, dedupe_key),
        FOREIGN KEY (user_id, bot_id) REFERENCES mail_settings(user_id, bot_id) ON DELETE CASCADE
      );
CREATE INDEX idx_mail_deliveries_open ON mail_deliveries(user_id, bot_id, status);

-- 受信したメール。status の意味:
--   new     … 届いたことだけ記録した（これから Gmail から内容を取る）
--   pending … 内容を保存した（これから分類・要約する）
--   done    … 分類・要約ができた
--   skipped … 除外ルールに一致した（内容と理由は残し、後から処理し直せる）
--   review  … 取得か要約が上限まで失敗した（要確認）
--   ignored … 新着として扱わない（送信済み・下書き・迷惑メール・取得前に消えたメール。内容は持たない）
CREATE TABLE mail_messages (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        user_id TEXT NOT NULL,
        bot_id TEXT NOT NULL,
        account_id INTEGER NOT NULL,
        provider_message_id TEXT NOT NULL,
        thread_id TEXT,
        status TEXT NOT NULL DEFAULT 'new' CHECK (status IN ('new', 'pending', 'done', 'skipped', 'review', 'ignored')),
        rfc_message_id TEXT,
        sender_name TEXT,
        sender_address TEXT,
        recipients TEXT NOT NULL DEFAULT '[]',
        list_id TEXT,
        subject TEXT,
        received_at TEXT,
        label_ids TEXT NOT NULL DEFAULT '[]',
        attachments TEXT NOT NULL DEFAULT '[]',
        body_text TEXT,
        body_truncated INTEGER NOT NULL DEFAULT 0 CHECK (body_truncated IN (0, 1)),
        rule_id INTEGER,
        rule_version INTEGER,
        skip_reason TEXT,
        rule_bypass INTEGER NOT NULL DEFAULT 0 CHECK (rule_bypass IN (0, 1)),
        category TEXT,
        urgent INTEGER NOT NULL DEFAULT 0 CHECK (urgent IN (0, 1)),
        summary TEXT,
        analysis TEXT,
        analyzed_at TEXT,
        attempts INTEGER NOT NULL DEFAULT 0,
        next_attempt_at TEXT,
        last_error TEXT,
        urgent_delivery_id INTEGER,
        digest_delivery_id INTEGER,
        created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        updated_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
        UNIQUE (user_id, bot_id, account_id, provider_message_id),
        FOREIGN KEY (user_id, bot_id) REFERENCES mail_settings(user_id, bot_id) ON DELETE CASCADE,
        FOREIGN KEY (account_id) REFERENCES user_google_accounts(id) ON DELETE CASCADE,
        FOREIGN KEY (urgent_delivery_id) REFERENCES mail_deliveries(id),
        FOREIGN KEY (digest_delivery_id) REFERENCES mail_deliveries(id)
      );
CREATE INDEX idx_mail_messages_status ON mail_messages(user_id, bot_id, status, next_attempt_at);
CREATE INDEX idx_mail_messages_account ON mail_messages(account_id);
CREATE INDEX idx_mail_messages_urgent ON mail_messages(urgent_delivery_id);
CREATE INDEX idx_mail_messages_digest ON mail_messages(digest_delivery_id);
