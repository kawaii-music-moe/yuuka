-- Bot 単位バックアップの暗号鍵（あらかじめ設定する PIN から導出）。
-- PIN そのものは保存しない。PIN と salt から Argon2id で導いた鍵を、システム鍵で暗号化して持つ
-- （Google Drive への自動バックアップを PIN の入力なしで暗号化するため）。
-- 復元時は PIN を入力してもらい、パッケージに載せた salt から同じ鍵を導いて復号する。
CREATE TABLE user_backup_keys (
    user_id       TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    salt          TEXT NOT NULL,
    key_encrypted TEXT NOT NULL,
    key_iv        TEXT NOT NULL,
    key_tag       TEXT NOT NULL,
    updated_at    TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);
