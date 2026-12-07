-- Android アプリを FCM（Google Play 開発者サービス）で起こすための宛先。
-- push_token: その端末の FCM 登録トークン（NULL なら FCM で起こさない）。
-- capabilities: 端末が許可している機能（'location,alarm' のカンマ区切り）。常駐接続をやめたので、
-- コマンドを送れるかの判定に使う（サーバーの再起動後も覚えておく）。
ALTER TABLE desktop_tokens ADD COLUMN push_token TEXT;
ALTER TABLE desktop_tokens ADD COLUMN capabilities TEXT;
