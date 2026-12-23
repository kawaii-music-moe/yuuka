# PWA のプッシュ通知（Web Push）設計

- ステータス: 実装済み
- 作成日: 2026-12-23
- 関連: [#277](https://github.com/kawaii-music-moe/yuuka/issues/277)、[optional_discord.md](optional_discord.md) §6.1
- 主な対象: `crates/yuuka-device/src/web_push`、`crates/yuuka-services/src/notifier.rs`、`crates/yuuka-db/migrations/V49__web_push.sql`、`clients/pwa/public/sw.js`、`clients/pwa/src/api/push.ts`
- 使い方とサーバーの準備: [setup.md](../guide/setup.md#pwa-のプッシュ通知web-push)

## 1. 目的

Discord を使わない人への通知は、Web の通知一覧とチャットに残る。ただし PWA を閉じていると気づけない。ブラウザのプッシュサービスを通して、閉じていても端末に届くようにする。

## 2. 決めたこと

| 項目 | 内容 |
|---|---|
| 送る通知 | `Notifier` を通るお知らせ（リマインド・予定・定期報告など。Web の通知一覧やチャットの「お知らせ」に残るものと同じ） |
| 送らないもの | 普通の会話の返信。通知先を「Android の端末」にしている人への通知（その端末だけに出す） |
| 既定 | Discord 未連携の人はオン、連携済みの人はオフ（二重に届くのを防ぐ）。どちらも設定で変えられる。オンでも、端末を登録するまでは届かない |
| 文面 | 既定で内容を出す。「通知の内容を隠す」をオンにすると、サーバーが内容を載せずに送る |

## 3. しくみ

1. PWA の設定画面で「この端末で受け取る」を押すと、通知の許可を求め、ブラウザの購読（宛先の URL と鍵）を `POST /api/me/push-subscriptions` で登録する。
2. `DefaultTargetNotifier` は、通知の配信（受信箱への保存か Discord への送信）に成功したら `web_push::notify` を呼ぶ。失敗した通知は次の回に再試行されるので、重ねて送らない。
3. `web_push` が利用者の設定と端末を読み、端末ごとに暗号化して送る。通知の配信は待たせない。
4. `sw.js` が通知を表示する。タップすると、その通知を出した Bot のチャットを開く（`/chat?agent=<Bot の ID>`）。

### API（本人のみ）

| メソッドとパス | 内容 |
|---|---|
| `GET /api/me/push-subscriptions` | 公開鍵・設定・登録済みの端末の宛先 |
| `POST /api/me/push-subscriptions` | 端末の登録（本文は `PushSubscription.toJSON()`） |
| `DELETE /api/me/push-subscriptions` | `{ "endpoint" }` の端末か、`{ "all": true }` ですべてを外す |
| `PUT /api/me/push-settings` | `{ "enabled"?, "hideContent"? }` |

### 暗号化と署名

- 本文は RFC 8291（`aes128gcm`）で暗号化する。プッシュサービスは内容を読めないが、宛先・送信日時・大きさと、署名に入れる `BASE_URL` は伝わる。
- 署名は VAPID（RFC 8292・ES256）。鍵は初回起動時に作り、システム鍵で暗号化して `web_push_vapid` に 1 行だけ持つ（`YUUKA_ENCRYPTION_SECRET_NEW` によるローテーションの対象）。設定ファイルに書かせないのは、購読が鍵に結び付いていて、書き換えると全端末の登録が無効になるため。
- 実装は `ring` だけで行う。既にある依存（rustls と FCM の署名）と同じもので、Web Push 用のクレートを足すと OpenSSL などの依存が増えるため使わない。RFC 8291 付録 A の例をテストにしている。

### 登録の扱い

- 宛先は一意。同じブラウザで別の利用者が登録したら、その利用者のものに置き換える。
- 1 人 20 台まで。超えたら古いものから外す。
- 404 / 410 が返った登録は消す。429・5xx・接続の失敗は、間隔を空けて 2 回まで送り直す。
- ログアウトのときはブラウザの購読を消す。セッション切れのあとに別の人がログインしたときは、PWA の起動時に、その人のものでない購読を消す。
- ブラウザが購読を取り替えたとき（`pushsubscriptionchange`）は、`sw.js` が登録し直す。
- 利用者を削除すると、登録も消える（`ON DELETE CASCADE`）。

### 宛先の URL

宛先は利用者のブラウザが渡してくるので、サーバーから任意の URL へ送らせる手段になりうる。https だけを受け付け、`yuuka-outbound` で内部のアドレスへの接続を拒否し、リダイレクトは追わず、応答の本文は読まない。

## 4. 制限

- iPhone・iPad は、ホーム画面に追加した PWA でしか受け取れない（iOS 16.4 以降）。
- 端末がオフラインのときは、プッシュサービスが最長 24 時間預かる。
- プッシュサービスが受け取っても、端末の省電力や通知の設定で表示されないことがある。確実な記録は Web の通知一覧とチャットにある。
