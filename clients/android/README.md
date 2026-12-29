# Yuuka for Android

Web クライアント（PWA・[`clients/pwa`](../pwa)）と同じ機能を持つ **ネイティブ Android アプリ**です
（Kotlin + Jetpack Compose・WebView 不使用）。バックエンドは PWA と同じ `/api/client/*`
（[`crates/yuuka-client-api`](../../crates/yuuka-client-api)）を使います。

## 機能（PWA と同じ）

| 画面 | 内容 |
|---|---|
| 全体 | ☰ で開くサイドバー（チャット・タスク・予定・家計・タイムライン・アラーム・設定と、エージェント切り替え・ユーザー名・管理画面・ログアウト）。ホーム画面は無く、開くとチャットを出す。すべての画面は選択中のエージェント（Bot）のデータを扱い、使えるエージェントが無ければ案内を出す。アプリに戻るたびに一覧を取り直し、トークンが失効していればログイン画面へ戻す |
| チャット | 応答待ちの間は入力欄の右端が停止ボタンになり、押すと送信を取り消す（入力欄へ戻る）。今日の発言だけを表示（毎日 0 時に空になる）、ヘッダー右端のアーカイブのアイコンから過去の会話を日付指定で閲覧（読むだけ）、Markdown（GFM・コードハイライト）、Embed、添付（画像プレビュー・音声/動画の再生・ダウンロード。音声と動画は再生を押してから読み込む）、ファイルの添付送信（画像・音声・動画・PDF・テキスト／4 件・合計 7MB まで。入力欄のカメラで写真を撮って添付もできる。画像は長辺 2000px の JPEG に縮小し、縮小した後の大きさで数える）、参照カードから各画面へ移動して「チャットに戻る」（予定のカードはその日、収支のカードはその月を開く）、`202` + 履歴ポーリング、再起動後の応答待ち再開、400/409/413/429 は入力欄へ戻して案内文表示。開いたときは未読の先頭までスクロールする。リマインドなどの通知は「お知らせ」として並ぶ。入力欄のマイクで音声入力（話し終えるとそのまま送信）、長押しでハンズフリー（聞き取り → 送信 → 返事の読み上げを止めるまで繰り返す） |
| 音声で話す | いまはメニューから外してある（音声入力とハンズフリーはチャットの入力欄に統合した）。話す → 送信 → 返答を読み上げる。ハンズフリー、聞き取り中の文字表示、文字での送信（音声入力が無い端末）、エージェントの声での読み上げ（声は管理画面の Bot設定 › 声 で作って選ぶ。選ばれていなければ既定の声）、話す速さ |
| タスク | 追加（期限・リスト）、完了切り替え、完了済みの表示切り替え |
| カレンダー | 日・週・月の表示切り替え（端末に保存）、前へ／今日／次へ、予定の追加（空き枠・日付のタップからも）、日付のタップで日表示。幅 640dp 以上は月・週の格子、狭い画面は日ごとの一覧（日表示は常に時間軸） |
| 家計 | 月の収入・支出・差引、取引の追加（カテゴリ選択）、レシートの読み取り（画像を選ぶ・撮影する → 確認してから登録）、履歴 |
| タイムライン | デイリータイムライン（管理画面から移した）。日付の移動（前後は計画・記録のある日へ）、計画の追加・編集・削除、記録（メモ・支出・完了・写真/動画（選ぶ・撮影する）・場所）の追加・削除 |
| 共有ノート | 設定（またはチャットの「共有ノート」）から開く。タイトルと Markdown 本文の編集・保存（保存すると開いた元に戻る） |
| 設定 | Google 連携（ブラウザで開始）、使用モデル、共有ノート、アプリの更新（サーバーの APK と版を比べて、アプリ内でダウンロード・インストール）、この端末（通知・位置情報。下記） |

PWA との違いはプラットフォーム由来のものだけです。

- **ログイン**: PWA は共有ログイン（`/manage/login`）の Cookie を使いますが、アプリはデスクトップクライアントと
  同じ **デバイスフロー**（`/api/auth/device/*`）で Bearer トークンを取得します。承認はブラウザで同じ共有ログイン
  画面を経由するので、アカウントは共通です。トークンは Android Keystore で暗号化して保存し、ログアウト時は
  `/api/devices/revoke` でサーバー側でも失効させます。端末に残したその人のデータ（画像のキャッシュ・アプリ内で撮った写真・
  声・既読位置・選んだエージェント）も消します。通知・位置情報・アラームなど端末の設定は残します。
- **音声入力と読み上げ**: 音声入力は端末の音声認識（SpeechRecognizer）。読み上げはサーバーの Irodori-TTS
  （`/api/client/tts/*`・`TTS_SERVER_URL` が設定されているとき）を使い、無ければ端末標準の読み上げ（TextToSpeech）。
  PWA のように端末の GPU で音声モデルを動かす機能は無いので、エージェントの声で読むにはサーバーでの音声生成が必要です。
- **月の選択**（家計）は `<input type="month">` の代わりに前月 / 次月ボタン。
- **画像の添付**はブラウザの新規タブの代わりに全画面プレビュー。
- Markdown の脚注は未対応（レンダラが非対応）。

## Android だけの機能（端末連携）

サーバーは端末向けのイベント（通知・チャットの返信・コマンド）を積み、FCM（Google Play 開発者サービス）の中身の無い合図で
アプリを起こします。起きたアプリが `GET /api/client/device/events`（[`crates/yuuka-device`](../../crates/yuuka-device)）で
イベントを読むので、通知の本文や位置情報は Google を通りません。常駐接続は持ちません。サーバーに FCM の設定が必要です
（[docs/guide/android_fcm.md](../../docs/guide/android_fcm.md)）。設定 → この端末 の「サーバーからの通知を受け取る」でオフにできます。

| 機能 | 内容 |
|---|---|
| 通知 | リマインド・予定・定期タスクの結果など、サーバーの Notifier が届けた通知を端末にも出す。チャットの返信は、アプリが前面にいないときだけ通知する。返信とお知らせは設定で別々にオフにできる。タップでそのエージェントのチャットを開く |
| アラーム | メニューの「アラーム」で一覧・オン/オフ。ヘッダーの＋で追加、行を押して編集（時刻は 24 時間表記のホイール・曜日の繰り返し・名前・バイブ・スヌーズ）、左へスワイプで削除。`setAlarmClock` で定刻に鳴り、ロック画面の上に停止／スヌーズの画面を出す。再起動・時刻変更のあとに登録し直す。エージェントもツール（`setDeviceAlarm` / `listDeviceAlarms` / `deleteDeviceAlarm`）で登録・削除できる |
| 位置情報の共有 | 設定でオンにし、位置情報を「常に許可」にすると、エージェントがツール（`getDeviceLocation`）で必要なときに現在地を取得できる。端末の LocationManager で測り（Play 開発者サービス不要）、結果をその場で返すだけで、端末にもサーバーにも保存しない |

- サーバーのイベントはプロセス内メモリのリングバッファ（利用者ごとに 200 件・24 時間）で、少しの間オフラインでも取りこぼしません。
  サーバーの再起動で消えます（届いた通知はチャットの「お知らせ」に、通知先が Web か端末の利用者は受信箱にも残ります）。
- Google Play 開発者サービスの無い端末では、通知もコマンドも受け取れません（設定 → この端末 にその旨が出ます）。
- アラームが鳴らないときは、アラーム画面に出る案内（通知・「アラームとリマインダー」・全画面通知の許可）を確認してください。

## 時計（Wear OS・Pixel Watch 3 など）

[`wear/`](wear) は Wear OS 用のクライアントです（Kotlin + Compose for Wear OS・Wear OS 3 以降）。時計はサーバーに直接つながず、
トークンも持ちません。スマホのこのアプリと **Wearable Data Layer**（`MessageClient`）でやり取りし、ログイン・エージェントの選択・
API の呼び出しはすべてスマホ側で行います（Data Layer は同じパッケージ名・同じ署名鍵のアプリ同士にしか届かない）。
メッセージの形と JSON の変換は [`wear-protocol/`](wear-protocol) の 1 つのソースにあり、スマホと時計の両方のアプリがそのままコンパイルします。

| 機能 | 内容 |
|---|---|
| 話しかける | 開くとすぐ音声入力。言ったことをスマホが選択中のエージェントのチャットへ送り、返事を時計に表示する。画面を閉じたあとに届いた返事は時計の通知に出す。時計に届けられなかった返事はスマホに通知する |
| 読み上げ（オン／オフ） | オンなら、返事を時計の読み上げ（端末標準の TextToSpeech）でも聞ける。読み終えると続けて聞き取る（「続けて聞き取る」でオフにできる・画面が消えていれば止まる）。オフなら画面に出すだけで、画面が消えているときは時計の通知でも知らせる。ホームと話しかける画面で切り替え、時計に保存する（既定はオン） |
| アラーム | スマホのアラームが鳴ると時計も振動し、停止／スヌーズの画面を出す（通知のボタンからも操作できる）。時計で止めるとスマホのアラームも止まり、スマホで止めると時計の画面も閉じる。止まった知らせが届かなくても、10 分で時計の画面と通知は消える |

- 時計からの指示はスマホの `PhoneWearService` が受け、`WatchChatWorker`（WorkManager の急ぎの作業）が送信と応答待ちを続けます
  （再実行されても同じ指示を二重に送らない）。送った発言と返事はスマホのチャット履歴にも残ります。
  返事はサーバーからの通知（FCM）でも届くので、どちらが知らせるかは `device/WatchReplies` が決めます。
- 時計は「スマホのアプリが入っていて、つながっている」ときだけ使えます。スマホが見つからない・返事が無い・ログインしていない
  ときは時計のホームに案内が出て、「もう一度確認」で問い合わせ直せます。
- 話しかける相手は、スマホで選択中のエージェントです（時計では切り替えられません）。スマホで切り替えると、時計に出ている名前もすぐ変わります。
- 時計の APK は PWA からは配布していません。開発者モードの時計へ `adb` で入れます（下記）。スマホと同じ署名鍵でないと
  メッセージが届かないので、スマホが配布 APK（release 鍵）なら時計も同じ鍵で、debug 同士なら同じ PC の debug 鍵でビルドします。

```sh
# 時計: 設定 → システム → 情報 → ビルド番号を 7 回 → 開発者向けオプション → ワイヤレス デバッグ をオン
adb pair <時計の IP>:<ペア設定ポート>     # 時計に出るコードを入力
adb connect <時計の IP>:<ポート>
scripts/run-build.sh clients/android/gradlew -p clients/android :wear:assembleDebug   # develop 上で（AGENTS.md）
adb -s <時計の IP>:<ポート> install -r clients/android/wear/build/outputs/apk/debug/wear-debug.apk
```

## 配布（PWA からダウンロード）

本番デプロイ（`pnpm run deploy` = [`deploy/prod/deploy-develop.sh`](../../deploy/prod/deploy-develop.sh)）が APK もビルドして
`dist/public/pwa/android/` に置き、PWA の **設定 → Android アプリ** か、管理画面の **あなたの設定 → アプリのダウンロード** からダウンロードできます（バックエンドが
`/android/agent-desk.apk` と `/android/version.json` を配信。
[`crates/yuuka-web/src/static_files.rs`](../../crates/yuuka-web/src/static_files.rs) の `serve_android`）。

- 本番ホストに **JDK 17 と Android SDK**（`platforms;android-35`・`build-tools;35.0.0`。`ANDROID_HOME` か
  `clients/android/local.properties` の `sdk.dir`）、それに **FCM の設定**（[android_fcm.md](../../docs/guide/android_fcm.md)）が必要です。無いとき・ビルドに失敗したときは警告を出して
  APK なしでデプロイを続けます（PWA には「配信されていません」と出ます）。
- **署名鍵**は初回のデプロイで `deploy/prod/android-release.jks` とパスワード（`deploy/prod/android-keystore.env`）を
  作り、以後同じ鍵で署名します（git 管理外）。**無くすと既存のインストールを上書き更新できなくなる**ので、別の場所にも
  保管してください。
- 接続先はビルド時に焼き込み、アプリでは入力・変更できません（ログイン画面にサーバー欄は無い）。デプロイでは
  `deploy/prod/config.yaml` の `BASE_URL` を使います。release ビルドに既定の接続先は無く、指定しないとビルドが止まります。versionCode は develop のコミット数です
  （デプロイのたびに増えるので、端末で上書き更新できます）。

本番以外で APK を置くには、repo ルートで `pnpm build:pwa` の後に、環境変数 `YUUKA_API_BASE` で接続先を指定して
`pnpm build:android` を実行します
（`dist/public/pwa/android/` に置かれます。署名鍵を渡さなければ debug 鍵で署名）。

## 開発

必要なもの: JDK 17、Android SDK（`platforms;android-35`・`build-tools;35.0.0`）。SDK は `ANDROID_HOME` か
`local.properties` の `sdk.dir` で指定します。

```sh
# コンパイルは repo ルートから scripts/run-build.sh 経由で、develop ブランチ上でのみ実行する（AGENTS.md）。
scripts/run-build.sh clients/android/gradlew -p clients/android :app:testDebugUnitTest  # ユニットテスト（JVM）
scripts/run-build.sh clients/android/gradlew -p clients/android :app:assembleDebug      # app/build/outputs/apk/debug/
scripts/run-build.sh clients/android/gradlew -p clients/android :app:exportApk -PyuukaApiBase=https://yuuka.example.com  # 配布用 APK + version.json → app/build/dist/
```

- debug ビルドの既定の接続先は `http://10.0.2.2:7854`（エミュレータからホストのローカル backend）。
  `-PyuukaApiBase=https://...` か環境変数 `YUUKA_API_BASE` で変更できます。平文 HTTP は debug ビルドのみ許可。
- ローカル backend でデバイスフローを承認するには、ブラウザで開かれる承認ページ（サーバーの `BASE_URL` 由来）と
  アプリの接続先が同じサーバーである必要があります。

### 構成

```
app/src/main/java/moe/kawaiimusic/agentdesk/
├─ Account        ログイン中の人のトークンと、その人のデータの片付け（端末に人ごとのデータを置くときは、ここで消す）
├─ data/          API 契約（Contracts.kt = PWA の contracts.ts、Models.kt = models.ts）、AgentGateway（= gateway.ts / httpAdapter.ts）、
│                 ChatPolling（= chatPolling.ts）、Agents（エージェントの一覧と選択）、AppUpdate（アプリ内アップデート）、
│                 DeviceAuth（デバイスフロー）、TokenStore（Keystore 暗号化）
├─ device/        端末連携（FCM の受信 PushService・宛先の登録 PushRegistration・イベントの処理・通知・位置情報）
├─ alarm/         アラーム（保存と登録・鳴動サービス・停止／スヌーズの画面）
├─ voice/         読み上げ文の整形・サーバー TTS・端末の読み上げ・音声認識・ハンズフリーの状態遷移
├─ wear/          時計との通信（PhoneWearService・WatchChatWorker・WatchLink）
├─ ui/            AppRoot・SessionViewModel（= App.vue のセッション確認）、LoginScreen、AppShell（ヘッダー + サイドバー AppSidebar）、
│                 AgentNavHost / Navigation（画面の一覧と遷移）
├─ ui/screens/    各画面（= clients/pwa/src/pages/*）。大きい画面は状態と部品をファイルに分ける
│                 （Chat: Screen / ViewModel / MessageList / Composer / HandsFree、Calendar: Screen / Views / EventDialog、
│                 Timeline: Screen / Cards / Editors、Finance: Screen / ReceiptScanner）
├─ ui/components/ 共通部品（Markdown・参照カード・Embed/添付・入力欄・日付と時刻の入力・ダイアログ）
└─ util/          表示形式（Format.kt = utils/format.ts）、カレンダーの計算、失敗処理の共通化（Failures.kt の attempt）など

wear/src/main/java/moe/kawaiimusic/agentdesk/watch/
├─ MainActivity・HomeScreen・ChatScreen・AlarmScreen  画面
├─ WatchChatViewModel・ChatState                      会話の状態
├─ WatchBus・WatchListenerService・PhoneLink          スマホとの通信（受け取った返事を画面か通知へ振り分ける）
└─ WatchAlarms・AlarmVibrator・WatchNotifications     アラーム・振動・通知

wear-protocol/src/main/java/moe/kawaiimusic/agentdesk/wear/
└─ WearProtocol・WearCodec  スマホと時計のメッセージの形と JSON の変換（:app と :wear の両方がコンパイルする）
```

PWA 側の API 契約（`clients/pwa/src/api/contracts.ts`・`models.ts`）を変更したら、`data/Contracts.kt`・`data/Models.kt`
も揃えてください。
