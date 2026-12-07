# Android アプリへの通知（FCM）

Android アプリは常駐接続をしません。サーバーは通知・チャットの返信・位置情報やアラームのコマンドを
端末向けのイベントとして積み、FCM（Firebase Cloud Messaging・Google Play 開発者サービス）で端末を起こします。
起きたアプリは `GET /api/client/device/events` でイベントを読みます。

FCM で送るのは中身の無い「起きて」の合図（`kind=wake`）だけです。通知の本文・位置情報・アラームの内容は
Google を通らず、アプリが Yuuka のサーバーから直接読みます。

FCM を使えないとアプリは通知もコマンドも受け取れないので、設定（下の `FCM_*` 4 つと鍵ファイル）がそろって
いなければ Android アプリ（APK）は作りません。本番デプロイ（`deploy/prod/deploy-develop.sh`）と `pnpm build:android`
はどちらも `scripts/check-fcm-config.sh` で確かめ、足りなければ警告を出して APK なしで続けます（PWA の設定画面は
「配信されていません」になります）。チャット・PWA・Discord への通知はこれまでどおり使えます。

## Firebase の準備

1. [Firebase コンソール](https://console.firebase.google.com/) でプロジェクトを作る（Google アナリティクスは不要）。
2. プロジェクトに Android アプリを追加する。パッケージ名は `moe.kawaiimusic.agentdesk`。
   SHA-1 は不要です。ダウンロードした `google-services.json` から次の値を控えます（ファイル自体はビルドに入れません）。
   - `client[0].client_info.mobilesdk_app_id` → `FCM_ANDROID_APP_ID`
   - `client[0].api_key[0].current_key` → `FCM_API_KEY`
   - `project_info.project_number` → `FCM_SENDER_ID`
3. プロジェクトの設定 → サービス アカウント → 「新しい秘密鍵を生成」で JSON をダウンロードし、サーバーに置く
   （例: `data/fcm-service-account.json`・パーミッションは 600）。この鍵は秘密です。リポジトリに入れないこと。
4. Google Cloud コンソールで「Firebase Cloud Messaging API」が有効になっていることを確かめる
   （新しいプロジェクトは既定で有効）。

## サーバーの設定

`config.yaml` に 4 つ書いて再起動します。

```yaml
FCM_SERVICE_ACCOUNT_FILE: "./data/fcm-service-account.json"
FCM_ANDROID_APP_ID: "1:123456789012:android:0123456789abcdef"
FCM_API_KEY: "AIza..."
FCM_SENDER_ID: "123456789012"
```

起動ログに `FCM で Android アプリへ通知を届けます` と出れば有効です。鍵を読めないときは警告を出して、
FCM なしで起動を続けます。

## アプリ側

Firebase の設定値はビルドに焼き込まず、アプリがログイン後に `GET /api/client/device/push-config` から受け取ります。
そのため、サーバーごとに APK を作り直す必要はありません。

設定画面の「サーバーからの通知を受け取る」がオンなら、アプリを開いたときに FCM のトークンを
`PUT /api/client/device/push` で登録し直します。オフにする・ログアウトすると登録を外します。
アプリを消した端末のトークンは、サーバーが送信時に無効と分かった時点で外します。

## 仕組みの要点

- イベントはサーバーのメモリ（`DeviceHub`）に 24 時間まで残ります。端末がオフラインでも、FCM の合図は
  同じ時間だけ保持され（`collapse_key` で 1 通にまとまる）、つながったときに読みに来ます。
- サーバーを再起動するとイベントは消えますが、FCM の宛先（`desktop_tokens.push_token`）と端末が許可している
  機能（`desktop_tokens.capabilities`）は DB に残るので、再起動直後からコマンドを送れます。
- 位置情報などのコマンドは、起こされたアプリが短い時間（約 18 秒）の中で処理して結果を返します。
  エージェント側の待ち時間を過ぎたら時間切れとして扱います。
