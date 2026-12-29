# Yuuka PWA

Discord エージェント基盤（Yuuka）向けの Web コントロールパネルです。Vue 3 + TypeScript + Vite を使用し、PWA としてインストールできます。Yuuka のバックエンド（Rust・`crates/`）が `/` で配信し、`/api/client/*`（`crates/yuuka-client-api`）を利用します。

## Development commands

実際の dev API（systemd・`127.0.0.1:3403`）で開発する場合は、repo ルートで
`pnpm install --frozen-lockfile` と `npm --prefix clients/pwa ci` を実行し、
`pnpm dev`（前景）または `pnpm dev:start`（常駐）で PWA と管理画面をまとめて起動します。
入口は `http://127.0.0.1:5173/`、管理画面は `/manage/` です。
詳細は [dev 運用手順](../../deploy/README.md) を参照してください。

以下はモック API を使う場合の手順です。

From the repository root:

```bash
pnpm dev:client:mock
```

Starts the Vue Client at `http://localhost:5173`, the mock API at
`http://localhost:8787`, and the shared-login admin dev server (`frontend`)
at `http://localhost:5174` pointed at the same mock API. The Vite proxy is
automatically configured for the mock API, `/manage/...` is proxied to the admin
dev server (the admin SPA is only served under `/manage/`), and `/login`
redirects to `/manage/login`. Everything stays on the Client's origin, so it also
works when the Client is opened through a tunnel hostname. Unauthenticated users
are sent to `/manage/login` with a `returnTo` of the current page and come back
to the Client after signing in. In mock mode the sk-account sign-in button logs you in as `admin` immediately.

```bash
pnpm dev:admin
```

Starts just the shared-login/admin Svelte dev server (`frontend`) on its own,
at `http://localhost:5173/manage/` (see `frontend/vite.config.ts`; the app is
served under the `/manage/` base path). Use this when you
only need the admin UI and don't need the Client mock stack above.

## 起動（`clients/pwa` 単体）

通常は repo ルートの `pnpm dev:client:mock` を使ってください（モック API・PWA・共有ログイン用の管理画面 dev server をまとめて起動します）。個別に起動する場合は、次の 3 つをそれぞれ別のターミナルで起動します。

```bash
# 1. モック API（http://localhost:8787）— clients/pwa で
npm install
npm run mock

# 2. PWA dev server（http://localhost:5173）— clients/pwa で。/api をモックへ向ける
VITE_API_PROXY_TARGET=http://localhost:8787 npm run dev

# 3. 共有ログイン/管理画面 dev server（http://localhost:5174/manage/）— repo ルートで
VITE_API_TARGET=http://localhost:8787 VITE_PWA_DEV_SERVER=http://localhost:5173 \
  pnpm exec vite --config frontend/vite.config.ts --port 5174 --strictPort
```

`http://localhost:5173` を開くと `/manage/login` へ送られ、「OIDC プロバイダーでログイン」を押すと（モックでは外部の認証を経由せず）`admin` でログインして PWA へ戻ります。

開発サーバーは `/api` を `VITE_API_PROXY_TARGET`（未設定時は `http://localhost:3000`。`clients/pwa/vite.config.ts`）へプロキシし、`/manage` 配下を `VITE_ADMIN_DEV_SERVER`（未設定時は `http://localhost:5174`）へプロキシし、`/login` を同一オリジンの `/manage/login` へリダイレクトします。`VITE_API_PROXY_TARGET` を付けない `npm run dev` はモックに接続しません。

- モックに接続する: 上記のとおり `VITE_API_PROXY_TARGET=http://localhost:8787` を指定します（`pnpm dev:client:mock` はこれを自動設定します）。
- ローカルのバックエンド（`cargo run --bin yuuka`）に接続する: `config.yaml` の `PORT` に合わせて指定します（`example.yaml` の既定は 7854）。例: `VITE_API_PROXY_TARGET=http://localhost:7854 npm run dev`。
- 別ホストの実サーバーを検証する: `VITE_API_PROXY_TARGET=https://your-agent.example` を設定します。バックエンドに CORS 設定はなく、Cookie 認証の状態変更リクエストは CSRF チェック（`Origin`/`Referer` のホストが `BASE_URL` 由来の許可ホストと一致すること。`BASE_URL` 未設定時は localhost のみ）を受けます。

型チェックは `npm run check`（`vue-tsc --noEmit`）、本番ビルドは `npm run build`（出力は `clients/pwa/dist`）です。

## API 境界

画面は `src/api/gateway.ts` の `AgentGateway` だけに依存します。HTTP の URL、リクエスト、レスポンスの詳細は `src/api/httpAdapter.ts` に閉じ込めています。実 API は主に `/api/client/*`（バックエンド: `crates/yuuka-client-api`）で、Google 連携の開始のみ `/api/settings/google/oauth/url` を使います。API が変わったらこのアダプタのみを変更してください。

`mock/server.ts` は同じ Gateway 契約を検証するためのインメモリ API です。状態はプロセス停止時に破棄されます。

## チャットと Markdown

チャットは `ChatMessage` と `ChatReference` を契約に持ちます。`references` を返すことで、メッセージから TODO、カレンダー、家計、共有ノートを参照カードとして開けます。登録・変更した記録のカードには、`meta`（「予定を登録」など）・`title`・`description`（日時や金額）と、開く日付の `date`（`YYYY-MM-DD`）が入ります。返信は `replyToId` で返信先の発言を指定し、履歴では `replyTo` に引用が入ります。

表示は CommonMark / GFM の見出し、表、タスクリスト、リンク、打消し、脚注、コードブロックとシンタックスハイライトに対応しています。HTML は無効化し、レンダリング結果もサニタイズしています。シンタックスハイライト（highlight.js）は、言語付きのコードブロックが出てきたときに読み込みます。

- チャット欄は毎日 0 時に空になります。前の日の会話は、ヘッダー右端のアーカイブのアイコン（`/chat/archive`）から日付を選んで読めます。
- リマインドや定期報告などの通知は「お知らせ」としてチャットに並びます（エージェントの返信とは扱いません）。
- 入力欄のマイクで音声入力し、長押しでハンズフリー（聞き取り → 送信 → 返事の読み上げの繰り返し）になります（`src/voice/`）。読み上げは選択中のエージェントの声を使い、声は管理画面の Bot設定 › 声 で作ります。「音声で話す」画面（`/voice`）は残していますが、メニューには出していません。

## 画面とアイコンの追加

- 画面は `src/routes.ts` に足します。URL を直接開いても表示されるよう、サーバーの一覧（`crates/yuuka-web/src/static_files.rs` の `PWA_SHELL_ROUTES`）にも同じパスを足してください。食い違うとテストが失敗します。
- アイコン（Material Symbols）は `src/icons.ts` の一覧に足します。フォントはこの一覧にあるものだけを読み込み、一覧に無い名前は型検査で止まります。

## Service Worker

`public/sw.js` はハッシュ付きの `/assets/` を cache-first、manifest とアイコンを stale-while-revalidate で扱い、画面の HTML は常にネットワークを優先します。キャッシュ名には本番ビルド時に Vite プラグインが求めたビルド ID が入り、新しいビルドが有効になると古いキャッシュを消します。`.wasm` は Cache Storage に入れません。

プッシュ通知（Web Push）も `sw.js` で表示します。通知をタップすると、開いている PWA があればその画面を、無ければ新しい画面を、通知を出したエージェントのチャットで開きます。登録と設定は `src/api/push.ts` と設定画面の「プッシュ通知」（`src/components/PushSettings.vue`）です。サーバー側は [docs/design/web_push.md](../../docs/design/web_push.md) を参照してください。モックは登録の API だけを返し、通知は送りません。

## ビルドと配信

repo ルートで `pnpm build:pwa` を実行すると、`clients/pwa` をビルド（依存が無ければ `npm ci` を先に実行）し、出力を `dist/public/pwa` へ配置します。`assets/` には圧縮したもの（`.br`・`.gz`）も並べ（`scripts/precompress.mjs`）、サーバーがブラウザに合わせて返します。バックエンドは `dist/public/pwa` があれば PWA を `/` で配信します（`crates/yuuka-supervisor/src/main.rs`）。本番は `deploy/prod/deploy-develop.sh` が同じ場所へ配置します。

## Android アプリ

同じ機能のネイティブ Android アプリが [`clients/android`](../../clients/android) にあります。設定画面の「Android アプリ」から APK（`/android/agent-desk.apk`）をダウンロードできます（本番デプロイ時に `deploy/prod/deploy-develop.sh` が生成。無ければその旨を表示）。`src/api/contracts.ts`・`models.ts` を変更したら Android 側の `data/Contracts.kt`・`data/Models.kt` も揃えてください。

## Git 運用

ブランチ運用はリポジトリ共通（[CONTRIBUTING.md](../../CONTRIBUTING.md)）に従います。日常の変更は `develop` から切った作業ブランチにコミットし、`develop` 向けに PR を出します。`main` は旧リリースブランチで、いまは更新していません（本番も `develop` から反映します）。機能単位で `develop` からブランチを切り、1 機能 1 コミットを目安にします。
