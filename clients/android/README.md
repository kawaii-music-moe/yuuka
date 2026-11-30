# Agent Desk for Android

Web クライアント（PWA・[`client/pwa`](../../client/pwa)）と同じ機能を持つ **ネイティブ Android アプリ**です
（Kotlin + Jetpack Compose・WebView 不使用）。バックエンドは PWA と同じ `/api/client/*`
（[`crates/yuuka-client-api`](../../crates/yuuka-client-api)）を使います。

## 機能（PWA と同じ）

| 画面 | 内容 |
|---|---|
| ホーム | エージェント接続状態・未完了タスク（4 件）・クイックリンク |
| チャット | Markdown（GFM・コードハイライト）表示、Embed・添付ファイル（画像プレビュー / ダウンロード）、参照カードから各画面へ移動して「チャットへ戻る」、`202` + 履歴ポーリング（指数バックオフ・最大 240 秒・20 秒で「時間がかかっています」）、再起動後の応答待ち再開、400/409/429 は下書きへ戻して案内文表示 |
| タスク | 追加（期限・リスト）、完了切り替え、完了済みの表示切り替え |
| カレンダー | 月送り。幅 640dp 以上は月グリッド、狭い画面は予定一覧（PWA と同じ出し分け） |
| 家計 | 月の収入・支出・差引、取引の追加、履歴 |
| 共有ノート | タイトルと Markdown 本文の編集・保存 |
| 設定 | Google 連携（ブラウザで開始）、使用モデル、ペルソナ、エージェント（Bot）の切り替え |
| ヘッダー | 管理画面（admin のみ・ブラウザで開く）、設定、ログアウト |

PWA との違いはプラットフォーム由来のものだけです。
（develop の PWA で追加された音声チャット・予定の追加・レシート読み取り・チャットへの添付・カレンダーの日/週表示は未対応）

- **ログイン**: PWA は共有ログイン（`/admin/login`）の Cookie を使いますが、アプリはデスクトップクライアントと
  同じ **デバイスフロー**（`/api/auth/device/*`）で Bearer トークンを取得します。承認はブラウザで同じ共有ログイン
  画面を経由するので、アカウントは共通です。トークンは Android Keystore で暗号化して保存し、ログアウト時は
  `/api/devices/revoke` でサーバー側でも失効させます。
- **月の選択**（家計）は `<input type="month">` の代わりに前月 / 次月ボタン。
- **画像添付**はブラウザの新規タブの代わりに全画面プレビュー。
- Markdown の脚注は未対応（レンダラが非対応）。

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
- ログイン画面のサーバー欄の初期値は `deploy/prod/config.yaml` の `BASE_URL`、versionCode は develop のコミット数です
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
├─ data/         API 契約（Contracts.kt = PWA の contracts.ts）、AgentGateway（= gateway.ts / httpAdapter.ts）、
│                ChatPolling（= chatPolling.ts）、DeviceAuth（デバイスフロー）、TokenStore（Keystore 暗号化）
├─ ui/           AppRoot（= App.vue のセッション確認）、LoginScreen、AppShell（ヘッダー + 下部ナビ）、Navigation
├─ ui/screens/   各画面（= client/pwa/src/pages/*）
├─ ui/components/ 共通部品（Markdown・参照カード・Embed/添付・入力欄）
└─ util/Format.kt 表示形式（= utils/format.ts）
```

PWA 側の API 契約（`client/pwa/src/api/contracts.ts`・`models.ts`）を変更したら、`data/Contracts.kt`・`data/Models.kt`
も揃えてください。
