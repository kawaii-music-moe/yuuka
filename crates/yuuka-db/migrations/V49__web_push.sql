-- PWA の Web Push（issue #277・docs/design/web_push.md）。
--
-- web_push_vapid: サーバーの VAPID 鍵（RFC 8292・P-256 の PKCS#8）。初回起動時に作り、システム鍵で暗号化して
-- 1 行だけ持つ。購読はこの鍵に結び付くので、作り直すと登録済みの端末へは送れなくなる。
CREATE TABLE web_push_vapid (
    id                    INTEGER PRIMARY KEY CHECK (id = 1),
    private_key_encrypted TEXT NOT NULL,
    private_key_iv        TEXT NOT NULL,
    private_key_tag       TEXT NOT NULL,
    created_at            TEXT NOT NULL DEFAULT (datetime('now', 'localtime'))
);

-- 端末（ブラウザ）ごとの購読。endpoint はブラウザのプッシュサービスが発行する宛先で、端末とブラウザに 1 つ。
-- 同じブラウザで別の利用者が登録し直したら、その利用者の行に置き換える。p256dh / auth は通知の暗号化に使う
-- ブラウザ側の公開鍵と共有の値（RFC 8291・base64url）。
CREATE TABLE web_push_subscriptions (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    TEXT NOT NULL,
    endpoint   TEXT NOT NULL UNIQUE,
    p256dh     TEXT NOT NULL,
    auth       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
);
CREATE INDEX idx_web_push_subscriptions_user ON web_push_subscriptions(user_id, id);

-- 利用者の設定。web_push_enabled は NULL なら既定に従う（Discord 未連携はオン、連携済みは二重に届くのを
-- 防ぐためオフ）。web_push_hide_content = 1 なら通知に内容を載せない。
ALTER TABLE users ADD COLUMN web_push_enabled INTEGER;
ALTER TABLE users ADD COLUMN web_push_hide_content INTEGER NOT NULL DEFAULT 0;
