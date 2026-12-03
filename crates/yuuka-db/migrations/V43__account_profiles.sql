-- 連携サービス画面で、連携中のアカウントを ID だけでなく表示名とアイコンでも見せるための列。
-- 連携（OAuth）のときに取得して保存する。既存の連携には値が無く、画面は ID / メールだけを出す。
ALTER TABLE users ADD COLUMN discord_display_name TEXT;
ALTER TABLE users ADD COLUMN discord_avatar_url TEXT;
ALTER TABLE user_google_accounts ADD COLUMN display_name TEXT;
ALTER TABLE user_google_accounts ADD COLUMN picture_url TEXT;
