# 変更履歴

リリースごとの変更点と、更新するときの注意です。更新する前に、今の版より新しいすべての版の「更新時の注意」を読んでください。
手順は[リリースから更新する](docs/guide/deployment.md#リリースから更新する)にあります。

- 版はリポジトリ全体で 1 つです。タグは `β2.0.0`、`yuuka --version` やファイル名では `2.0.0` と書きます。
- 開発では、利用者や運営者に影響する変更を「未リリース」に足します（[CONTRIBUTING.md](CONTRIBUTING.md#変更履歴)）。

## 未リリース

### 新機能

- 時計（Wear OS）のアプリの「話しかける」と「会話する」を、「話しかける」の 1 つにまとめました。返事はいつも時計に表示し、声でも聞くかを「読み上げ」のオン・オフで選べます（既定はオン）。前の「話しかける」のように、返事を毎回スマホに通知することはなくなりました。時計に届けられなかった返事は、スマホに通知します。
- スマホの Android アプリでエージェントを切り替えると、時計に出ている名前もすぐ変わるようにしました。話しかける画面にも、話しかける相手の名前を出します。スマホと時計の両方のアプリの更新が必要です。
- Android アプリのカレンダーで、日表示に現在時刻の線を出し、週・月表示で今日の日付を目立たせました。月の一覧には、予定が無くても今日を出します。

### 修正

- Android アプリのチャットで、画面上のキーボードの改行を押すと送信されることがありました。改行が入るようにしました。物理キーボードでは、これまでどおり Enter で送信、Shift + Enter で改行です。

## β3.0.0（2026-12-26）

### 更新時の注意

#### 互換性のない変更

- **β2.0.0 からデータを引き継ぐ更新には対応していません。** β2.0.0 の `data/yuuka.db` をこの版で開くと、起動に失敗するか、利用者と所有データが削除されます。新しいディレクトリに、新しい DB で立ててください。前の DB は消さずに保管してください。
- バックエンドを Node.js から Rust に作り直しました。1 つの実行ファイル `yuuka` で動き、実行に Node.js は要りません。
- `.env` は自動では読み込みません（`LLM_PROVIDER` と `LLM_MODEL` を除く）。`config.yaml` かプロセスの環境変数で渡します。
- パスワードでのログインと `INVITE_CODES` を廃止しました。ログインには OIDC プロバイダーが必要です（`OIDC_ISSUER`・`OIDC_CLIENT_ID`・`OIDC_CLIENT_SECRET`）。
- 新しい利用者の登録は、既定で招待制です（`REGISTRATION_MODE`）。最初の管理者は `ADMIN_EMAILS`・`ADMIN_OIDC_SUBJECTS`・`ADMIN_DISCORD_IDS` のどれかで、初回ログインの前に指定します。最初にログインした人が自動で管理者になることはありません。
- DB のファイルが無いと起動しません。新しく立てるときの初回だけ `YUUKA_INIT_DB=1` を渡します。
- 管理画面の URL が `/manage/` になりました。`/` は PWA です。
- 日時はサーバー全体で 1 つのタイムゾーン（環境変数 `TZ`、無ければホストの設定）で扱います。使い始める前に決めてください。
- 汎用モードを Bot の選択肢から外しました。

#### マイグレーション

- スキーマは V55 です。起動時に自動で適用されます。前方専用なので、前の版へ戻すときは更新前の DB も一緒に戻します。
- V22 以前の DB を開くと、V25 で sk-account に紐付いていない利用者が所有データごと削除されます（[詳細](docs/guide/setup.md#環境変数機密設定)）。
- V47 で、利用者ごとに作った読み上げの声を削除します。管理画面の Bot の「声」ページで作り直してください。
- V50 で、「メールの要約」の表を追加します。今あるデータは変わりません。
- V51 で、Google の連携が切れているアカウントを記録する表を追加します。今あるデータは変わりません。
- V52〜V55 で、定期報告とマクロの予定を数え始める時刻・メールの索引・リマインドの送り直し・Bot ごとのバックアップの状態を追加します。今あるデータは変わりません。

#### 動作の変更

- Bot 単位のバックアップのファイル形式が版 3 になりました。版 2 のファイルはこれまでどおり取り込めます。版 3 のファイルは、これより前のサーバーでは取り込めません。
- 調査用の記録（ツールの実行結果・Webhook の受信記録・マクロの実行履歴）を、90 日で自動的に消すようになりました。最初の起動の直後に、90 日より古い分が消えます。監査ログと Web の通知一覧は消しません。
- 使われていない自動操作ブラウザは、5 分たつと誰も操作しなくても閉じます。ログイン状態は残ります。

#### 設定キーの追加

どれも `config.yaml` と環境変数の両方で指定できます（「環境変数のみ」を除く）。説明は [.env.example](.env.example) と [example.yaml](example.yaml) にあります。

- ログイン: `OIDC_ISSUER`・`OIDC_INTERNAL_URL`・`OIDC_CLIENT_ID`・`OIDC_CLIENT_SECRET`・`OIDC_SCOPE`・`OIDC_DISCORD_ID_CLAIM`・`OIDC_LABEL`
- 登録と管理者: `REGISTRATION_MODE`・`ADMIN_OIDC_SUBJECTS`・`ADMIN_EMAILS`
- Discord の後付け連携: `DISCORD_OAUTH_CLIENT_ID`・`DISCORD_OAUTH_CLIENT_SECRET`
- 運営者の表示: `OPERATOR_NAME`・`OPERATOR_CONTACT`
- 利用者ごとの上限: `YUUKA_LIMIT_BOTS`・`YUUKA_LIMIT_WEBHOOKS`・`YUUKA_LIMIT_PLAYBOOK_SCHEDULES`・`YUUKA_LIMIT_REMINDERS`・`YUUKA_LIMIT_PERSONAS`・`YUUKA_SCHEDULE_MIN_INTERVAL_MINUTES`
- 記憶: `SYNAPSE_RECALL_K`・`SYNAPSE_RECENCY_WEIGHT`・`SYNAPSE_RECENCY_HALFLIFE_HOURS`
- 音声生成サーバー: `TTS_SERVER_URL`・`TTS_SIGNING_KEY`
- MCP Apps: `MCP_SANDBOX_ORIGIN`
- Android への通知: `FCM_SERVICE_ACCOUNT_FILE`・`FCM_ANDROID_APP_ID`・`FCM_API_KEY`・`FCM_SENDER_ID`
- デスクトップ（開発中）: `DESKTOP_TOKEN_TTL_DAYS`・`DESKTOP_DEVICE_CODE_TTL_SEC`・`DESKTOP_MAX_UPLOAD_MB`・`DESKTOP_DOWNLOAD_DIR`（環境変数のみ）
- 環境変数のみ: `YUUKA_INIT_DB`・`YUUKA_RUST_CRON`・`YUUKA_RUST_DISCORD`・`YUUKA_BROWSER_MAX_PROCESSES`・`YUUKA_BROWSER_NO_SANDBOX`・`YUUKA_CHART_FONT`・`LLM_PROVIDER`・`LLM_MODEL`

### 新機能

- ソースからビルドしなくても使える配布物（Linux x86_64 の実行ファイルと画面の一式）を、リリースに添付するようにしました。
- `yuuka --version` と `GET /api/status` で、動いている版とリビジョンが分かります。
- スマートフォン向けの PWA を追加しました。チャット・ToDo・カレンダー・家計・タイムラインと、音声での会話が使えます。
- Android・Wear OS のクライアントを追加しました。配布物には含みません。使う人が各自でビルドします。デスクトップのクライアントは開発中です。
- Discord のアカウントが無くても使えるようにしました。通知は Web の通知一覧に届きます。
- PWA を閉じていても、リマインド・予定・定期報告などのお知らせが端末に届くプッシュ通知（Web Push）を追加しました。PWA の設定画面で端末ごとに登録します。Discord を連携している人は既定でオフです。設定キーの追加はありませんが、`BASE_URL` を https の URL にしておく必要があります（[手順](docs/guide/setup.md#pwa-のプッシュ通知web-push)）。
- 会話の記憶を評価して必要なものだけ残し、利用者が一覧で見て消せるようにしました。
- 朝報・日報・週報を「定期報告」にまとめ、内容と時刻を選んで複数登録できるようにしました。
- レシートの画像から家計の下書きを読み取れるようにしました。
- MCP の認可（OAuth 2.1）と画面（MCP Apps）に対応しました。
- Gmail に届いたメールを AI で分類・要約し、決まった時刻にまとめて知らせる「メールの要約」を追加しました。既定は無効で、設定キーの追加はありません。使わせるには、運営者が Google Cloud で Gmail API とスコープを準備します（[手順と注意](docs/guide/deployment.md#gmailメールの要約)）。
- Google の連携が切れたら、本人に 1 回だけ通知するようにしました。管理画面の「外部アカウント連携」に「連携が切れています」と出て、そこから連携し直せます。
- `yuuka backup` で、サービスを止めずに DB のバックアップを取れるようにしました。Bot 単位のバックアップと移行にも対応しました。

### 修正

- Google Drive へのバックアップが、データが大きいと必ず失敗していました。分けて送り、途中で切れても続きから送ります。1 つの Bot が失敗しても残りは続け、失敗した Bot だけを間隔を空けて送り直します。手動のバックアップでは、失敗した Bot の名前が出ます。
- サーバーが止まっていた間や、ほかの人の処理が長引いた間に時刻が来た定期報告が、届かないままになっていました。1 時間以内の遅れなら、後から 1 回だけ届きます。
- 1 人の処理の遅れが、ほかの人の定期報告・マクロ・メールの要約を止めないようにしました。
- 届かないリマインドと ToDo の期限の通知を、毎分ずっと送り続けていました。間隔を空けて送り直し、それでも届かなければ Web の通知一覧に入れます。
- Google カレンダーの応答が遅いと、返事や画面の表示も遅れていました。一覧は裏で取り直します。連携し直したときは、すぐ新しい一覧になります。
- チャットの添付とタイムラインの動画・音声が、iPhone などで再生できない・途中から再生できないことがありました。

## β2.0.0（2026-06-22）

変更点と更新の手順は[リリースのページ](https://github.com/kawaii-music-moe/yuuka/releases/tag/%CE%B22.0.0)にあります。これより前の版も[リリースの一覧](https://github.com/kawaii-music-moe/yuuka/releases)を参照してください。
