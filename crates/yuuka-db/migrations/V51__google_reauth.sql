-- Google の連携が切れている（リフレッシュトークンが失効・取り消された）アカウント（issue #365）。
--
-- 行があるあいだは切れている。連携し直すか、確かめ直して使えたら行を消す（次に切れたら、また 1 回知らせる）。
-- Bot ごとではなくアカウントごとに持つので、同じアカウントを複数の Bot が使っても知らせるのは 1 回になる。
--
-- checked_at は最後に Google へ確かめた日時。しばらくは確かめ直さず、切れているものとして扱う。
-- notice_status は、送る前に sending にし、届いたら sent、届かなければ pending に戻す。sending のまま止まった行
-- （送信中にサーバーが落ちた）は、届いたかもしれないので送り直さない。
CREATE TABLE google_account_reauth (
        account_id INTEGER PRIMARY KEY,
        detected_at TEXT NOT NULL,
        checked_at TEXT NOT NULL,
        notice_status TEXT NOT NULL DEFAULT 'pending' CHECK (notice_status IN ('pending', 'sending', 'sent')),
        notice_attempts INTEGER NOT NULL DEFAULT 0,
        notice_next_at TEXT,
        FOREIGN KEY (account_id) REFERENCES user_google_accounts(id) ON DELETE CASCADE
      );
