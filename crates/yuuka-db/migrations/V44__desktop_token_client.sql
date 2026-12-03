-- 端末トークンがどのクライアントのものか（'android' など）。通知先に「デバイス」を選ぶとき、
-- Android アプリの端末だけを候補に出すために使う。Android アプリが端末連携の常駐接続
-- （/api/client/device/events）をはじめたときに 'android' を書く。既存の行は NULL。
ALTER TABLE desktop_tokens ADD COLUMN client TEXT;
