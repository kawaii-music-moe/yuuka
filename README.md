# Yuuka — Discord Gemini Secretary Bot & Admin Dashboard

『Yuuka』は Google の **Gemini API** を活用した Discord 秘書ボットと Web 管理ダッシュボード（＋スマートフォン向け PWA）のハイブリッドな統合管理ソフトウェアです。ログインは OIDC（標準は sk-account）に一本化しています。Discord は任意で、Discord アカウントが無くても Web・PWA・アプリから使えます。全ユーザーデータは **利用者（Yuuka の利用者 ID）単位で完全分離** され、Bot を共有しても会話履歴・家計・パスワード等が他ユーザーから見えることはありません。

タスク管理・予定（Google カレンダー同期）・家計・リマインド・ブラウザ自動操作・パスワードマネージャ・MCP 拡張などを自然な会話から扱えます。Web の PWA からはチャットに加えて、Irodori-TTS による音声での会話もできます。

## 構成

| 部分 | 場所 | 技術 |
|---|---|---|
| バックエンド（API・Discord Bot・cron） | `crates/`（`yuuka` バイナリ） | Rust（toolchain は `rust-toolchain.toml` で固定） |
| 管理画面（`/manage/`） | `frontend/` | Svelte + Vite（pnpm workspace） |
| PWA クライアント（`/`） | `clients/pwa/` | Vue + Vite（npm・pnpm workspace の外） |
| 音声生成サーバー（GPU の無い端末向け） | `clients/pwa/server/tts/` | Node + onnxruntime-node（`yuuka-tts.service`） |
| デスクトップクライアント | `clients/desktop/` | Rust / egui（開発中） |
| Android クライアント（PWA と同じ機能＋通知・アラーム・位置情報の共有。APK は PWA の設定画面か管理画面の「アプリのダウンロード」から DL） | `clients/android/` | Kotlin / Jetpack Compose |
| Wear OS クライアント（Pixel Watch 等。音声での会話・返事の読み上げ・アラームの停止。スマホのアプリ経由で動く） | `clients/android/wear/` | Kotlin / Compose for Wear OS |

- データは SQLite（`data/yuuka.db`）。Redis はセッションとキャッシュだけに使います。
- ログインは OIDC です。標準の認証サーバーは sk-account です。

## ドキュメント

| 目的 | ページ |
|---|---|
| できること一覧（機能） | [docs/guide/features.md](docs/guide/features.md) |
| セットアップ・設定 | [docs/guide/setup.md](docs/guide/setup.md) |
| dev / 本番の運用手順 | [deploy/README.md](deploy/README.md) |
| 本番を立てる・更新する（リリースの配布物 / ソース） | [docs/guide/deployment.md](docs/guide/deployment.md) |
| リリースごとの変更点と、更新時の注意 | [CHANGELOG.md](CHANGELOG.md) |
| 設計・仕様・アーキテクチャ（開発者 / AI 向け） | [docs/index.md](docs/index.md) |
| 開発の流れとルール | [CONTRIBUTING.md](CONTRIBUTING.md) |

## 導入

Linux（x86_64）なら、[リリース](https://github.com/kawaii-music-moe/yuuka/releases)の配布物（実行ファイルと画面の一式）で立てられます。Rust や Node.js は要りません。手順は[リリースから立てる](docs/guide/deployment.md#リリースから立てる)を参照してください。

Android・Wear OS・デスクトップのクライアントは配布していません。使う人が、同じ版のソースから各自でビルドします。

## 開発

Node.js 24、pnpm 9、npm、Rust が必要です。作業ツリーごとに依存をインストールします。

```bash
pnpm install --frozen-lockfile
npm --prefix clients/pwa ci
pnpm dev:start  # dev API（yuuka-dev.service）と PWA・管理画面の Vite を起動
```

入口は `http://127.0.0.1:5173/`、管理画面は `/manage/` です（`/api` は dev API の `127.0.0.1:3403` へ中継）。
API が起動済みなら `pnpm dev` でフロントだけを前景で起動できます。
更新・停止・ログ・OIDC の登録は [dev 運用手順](deploy/README.md#dev) を参照してください。

## 本番

本番も dev も、ユーザー systemd のサービスとしてホストで直接動かします（ユニットの例は `deploy/systemd/`）。

| サービス | 役割 |
|---|---|
| `yuuka.service` | 本番の API・Bot（`deploy/prod/run-yuuka.sh` → `deploy/prod/bin/yuuka`、`127.0.0.1:3402`） |
| `yuuka-dev.service` | dev の API・Bot（`deploy/dev/runtime`、`127.0.0.1:3403`） |
| `yuuka-redis.service` | 本番と dev で共有する Redis |
| `yuuka-tts.service` | 音声生成サーバー（`127.0.0.1:3410`） |

ソースから立てた本番へは、develop の最新版を次のコマンドで反映します（開発者向け）。リリースの配布物で立てた場合は[リリースから更新する](docs/guide/deployment.md#リリースから更新する)を参照してください。

```bash
pnpm run deploy                       # origin/develop を fast-forward して本番へ（deploy/prod/deploy-develop.sh）
pnpm run deploy:verify                # 確認だけ
pnpm run deploy:rollback -- <退避先>  # 退避した状態へ戻す（DB も戻る）
```

退避先・確認の内容・音声モデル（`data/tts-models`）の配置は [deploy/README.md](deploy/README.md)、新しく本番を立てる手順は [docs/guide/deployment.md](docs/guide/deployment.md) を参照してください。

## ライセンス・免責（ファンメイド作品）

本プロジェクトは、株式会社 Yostar および Nexon Games 社のゲーム『ブルーアーカイブ -Blue Archive-』の非公式ファンメイド作品です。キャラクター「早瀬ユウカ」、意匠、世界観等の著作権その他の知的財産権は、すべて原著作者（Nexon Games / Yostar 等）に帰属します。本プロジェクトは非営利目的のファン創作物であり、公式の二次創作ガイドラインに準拠して公開されています（v2 ではペルソナがユーザー設定制となり、デフォルトは汎用アシスタントです）。

プログラムコード自体は [MIT License](LICENSE) の下で公開されています。同梱画像の出典と確認状況は [画像の出典](docs/guide/assets.md) を参照してください。
