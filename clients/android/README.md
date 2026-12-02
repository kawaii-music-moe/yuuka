# Yuuka for Android

Web クライアント（PWA・[`clients/pwa`](../pwa)）と同じ機能を持つ **ネイティブ Android アプリ**です
（Kotlin + Jetpack Compose・WebView 不使用）。バックエンドは PWA と同じ `/api/client/*`
（[`crates/yuuka-client-api`](../../crates/yuuka-client-api)）を使います。

## 機能（PWA と同じ）

| 画面 | 内容 |
|---|---|
| 全体 | ☰ で開くサイドバー（8 項目・エージェント切り替え・ユーザー名・管理画面・ログアウト）。すべての画面は選択中のエージェント（Bot）のデータを扱い、使えるエージェントが無ければ案内を出す。アプリに戻るたびに一覧を取り直す |
| ホーム | 未完了タスク（4 件）・クイックリンク |
| チャット | 応答待ちの間は入力欄の右端が停止ボタンになり、押すと送信を取り消す（入力欄へ戻る）。今日の発言だけを表示（毎日 0 時に空になる）、ヘッダー右端のアーカイブのアイコンから過去の会話を日付指定で閲覧（読むだけ）、Markdown（GFM・コードハイライト）、Embed、添付（画像プレビュー・音声/動画の再生・ダウンロード）、ファイルの添付送信（画像・音声・動画・PDF・テキスト／4 件・合計 7MB まで・画像は長辺 2000px の JPEG に縮小）、参照カードから各画面へ移動して「チャットに戻る」、`202` + 履歴ポーリング、再起動後の応答待ち再開、400/409/413/429 は入力欄へ戻して案内文表示 |
| 音声で話す | 話す → 送信 → 返答を読み上げる。ハンズフリー、聞き取り中の文字表示、文字での送信（音声入力が無い端末）、声の選択（特徴から作る声・保存した声）、声を作る（特徴から／音声ファイルか録音のサンプルから）、保存した声の名前・話し方の変更と削除、話す速さ |
| タスク | 追加（期限・リスト）、完了切り替え、完了済みの表示切り替え |
| カレンダー | 日・週・月の表示切り替え（端末に保存）、前へ／今日／次へ、予定の追加（空き枠・日付のタップからも）、日付のタップで日表示。幅 640dp 以上は月・週の格子、狭い画面は日ごとの一覧（日表示は常に時間軸） |
| 家計 | 月の収入・支出・差引、取引の追加（カテゴリ選択）、レシートの読み取り（画像を選ぶ・撮影する → 確認してから登録）、履歴 |
| タイムライン | デイリータイムライン（管理画面から移した）。日付の移動（前後は計画・記録のある日へ）、計画の追加・編集・削除、記録（メモ・支出・完了・写真/動画・場所）の追加・削除 |
| 共有ノート | 設定（またはチャットの「共有ノート」）から開く。タイトルと Markdown 本文の編集・保存（保存すると開いた元に戻る） |
| 設定 | Google 連携（ブラウザで開始）、使用モデル、共有ノート、ペルソナ、エージェントの切り替え |

PWA との違いはプラットフォーム由来のものだけです。

- **ログイン**: PWA は共有ログイン（`/manage/login`）の Cookie を使いますが、アプリはデスクトップクライアントと
  同じ **デバイスフロー**（`/api/auth/device/*`）で Bearer トークンを取得します。承認はブラウザで同じ共有ログイン
  画面を経由するので、アカウントは共通です。トークンは Android Keystore で暗号化して保存し、ログアウト時は
  `/api/devices/revoke` でサーバー側でも失効させます。
- **音声で話す**: 音声入力は端末の音声認識（SpeechRecognizer）。読み上げはサーバーの Irodori-TTS
  （`/api/client/tts/*`・`TTS_SERVER_URL` が設定されているとき）を使い、無ければ端末標準の読み上げ（TextToSpeech）。
  PWA のように端末の GPU で音声モデルを動かす機能は無いので、声を作る・保存した声で読むにはサーバーでの音声生成が必要です。
- **月の選択**（家計）は `<input type="month">` の代わりに前月 / 次月ボタン。
- **画像の添付**はブラウザの新規タブの代わりに全画面プレビュー。
- Markdown の脚注は未対応（レンダラが非対応）。

## Android だけの機能（端末連携）

FCM（Google のプッシュ）を使わず、アプリがサーバーへのロングポーリング（`GET /api/client/device/events`・
[`crates/yuuka-device`](../../crates/yuuka-device)）をつなぎっぱなしにして、サーバーから端末へイベントを届けます。
前景サービスなので、通知バーに「Yuuka に接続中」が常に出ます（重要度は最小）。設定 → この端末 でオフにできます。

| 機能 | 内容 |
|---|---|
| 通知 | リマインド・予定・定期タスクの結果など、サーバーの Notifier が届けた通知を端末にも出す。チャットの返信は、アプリが前面にいないときだけ通知する。タップでそのエージェントのチャットを開く |
| アラーム | メニューの「アラーム」で一覧・オン/オフ。ヘッダーの＋で追加、行を押して編集（時刻は 24 時間表記のホイール・曜日の繰り返し・名前・バイブ・スヌーズ）、左へスワイプで削除。`setAlarmClock` で定刻に鳴り、ロック画面の上に停止／スヌーズの画面を出す。再起動・時刻変更のあとに登録し直す。エージェントもツール（`setDeviceAlarm` / `listDeviceAlarms` / `deleteDeviceAlarm`）で登録・削除できる |
| 位置情報の共有 | 設定でオンにし、位置情報を「常に許可」にすると、エージェントがツール（`getDeviceLocation`）で必要なときに現在地を取得できる。端末の LocationManager で測り（Play 開発者サービス不要）、結果をその場で返すだけで、端末にもサーバーにも保存しない |

- サーバーのイベントはプロセス内メモリのリングバッファ（利用者ごとに 200 件・24 時間）で、少しの間オフラインでも取りこぼしません。
  サーバーの再起動で消えます（通知先が Web の利用者は受信箱にも残ります）。
- 電池の最適化で接続が止められる端末では、設定 → この端末 の「制限を外す」から除外してください。
- アラームが鳴らないときは、アラーム画面に出る案内（通知・「アラームとリマインダー」・全画面通知の許可）を確認してください。

## 配布（PWA からダウンロード）

本番デプロイ（`pnpm run deploy` = [`deploy/prod/deploy-develop.sh`](../../deploy/prod/deploy-develop.sh)）が APK もビルドして
`dist/public/pwa/android/` に置き、PWA の **設定 → Android アプリ** からダウンロードできます（バックエンドが
`/android/agent-desk.apk` と `/android/version.json` を配信。
[`crates/yuuka-web/src/static_files.rs`](../../crates/yuuka-web/src/static_files.rs) の `serve_android`）。

- 本番ホストに **JDK 17 と Android SDK**（`platforms;android-35`・`build-tools;35.0.0`。`ANDROID_HOME` か
  `clients/android/local.properties` の `sdk.dir`）が必要です。無いとき・ビルドに失敗したときは警告を出して
  APK なしでデプロイを続けます（PWA には「配信されていません」と出ます）。
- **署名鍵**は初回のデプロイで `deploy/prod/android-release.jks` とパスワード（`deploy/prod/android-keystore.env`）を
  作り、以後同じ鍵で署名します（git 管理外）。**無くすと既存のインストールを上書き更新できなくなる**ので、別の場所にも
  保管してください。
- 接続先はビルド時に焼き込み、アプリでは入力・変更できません（ログイン画面にサーバー欄は無い）。デプロイでは
  `deploy/prod/config.yaml` の `BASE_URL`、指定の無い release ビルドは `https://yuuka.sk-9.net`。versionCode は develop のコミット数です
  （デプロイのたびに増えるので、端末で上書き更新できます）。

本番以外で APK を置くには、repo ルートで `pnpm build:pwa` の後に `pnpm build:android` を実行します
（`dist/public/pwa/android/` に置かれます。署名鍵を渡さなければ debug 鍵で署名）。

## 開発

必要なもの: JDK 17、Android SDK（`platforms;android-35`・`build-tools;35.0.0`）。SDK は `ANDROID_HOME` か
`local.properties` の `sdk.dir` で指定します。

```sh
# コンパイルは repo ルートから scripts/run-build.sh 経由で、develop ブランチ上でのみ実行する（AGENTS.md）。
scripts/run-build.sh clients/android/gradlew -p clients/android :app:testDebugUnitTest  # ユニットテスト（JVM）
scripts/run-build.sh clients/android/gradlew -p clients/android :app:assembleDebug      # app/build/outputs/apk/debug/
scripts/run-build.sh clients/android/gradlew -p clients/android :app:exportApk          # 配布用 APK + version.json → app/build/dist/
```

- debug ビルドの既定の接続先は `http://10.0.2.2:7854`（エミュレータからホストのローカル backend）。
  `-PyuukaApiBase=https://...` か環境変数 `YUUKA_API_BASE` で変更できます。平文 HTTP は debug ビルドのみ許可。
- ローカル backend でデバイスフローを承認するには、ブラウザで開かれる承認ページ（サーバーの `BASE_URL` 由来）と
  アプリの接続先が同じサーバーである必要があります。

### 構成

```
app/src/main/java/moe/kawaiimusic/agentdesk/
├─ voice/        音声で話す（読み上げ文の整形・サーバー TTS・端末の読み上げ・音声認識・録音・声の保存）
├─ data/         API 契約（Contracts.kt = PWA の contracts.ts）、AgentGateway（= gateway.ts / httpAdapter.ts）、
│                ChatPolling（= chatPolling.ts）、DeviceAuth（デバイスフロー）、TokenStore（Keystore 暗号化）
├─ ui/           AppRoot（= App.vue のセッション確認）、LoginScreen、AppShell（ヘッダー + 下部ナビ）、Navigation
├─ ui/screens/   各画面（= client/pwa/src/pages/*）
├─ ui/components/ 共通部品（Markdown・参照カード・Embed/添付・入力欄）
└─ util/Format.kt 表示形式（= utils/format.ts）
```

PWA 側の API 契約（`client/pwa/src/api/contracts.ts`・`models.ts`）を変更したら、`data/Contracts.kt`・`data/Models.kt`
も揃えてください。
