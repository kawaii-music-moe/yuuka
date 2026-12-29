# 本番デプロイ（systemd）

Yuuka の本番を、ユーザー systemd のサービスとしてホストで直接動かす手順です。立て方は 2 つあります。

| 立て方 | 向いている人 | 更新 |
|---|---|---|
| [リリースから立てる](#リリースから立てる) | 使うだけの人（標準）。ビルド環境は要りません | [リリースから更新する](#リリースから更新する) |
| [ソースから立てる](#ソースから立てる) | コードを変える人、develop の最新版を追う人 | [デプロイ・更新](#デプロイ更新ソースから立てた場合) |

どちらもディレクトリの配置は同じで、バックアップや外部公開などの説明は共通です。dev や日々のデプロイの細かい挙動は
[deploy/README.md](../../deploy/README.md)、ローカルで試すだけなら [setup.md](setup.md) を参照してください。

---

## 前提

- Linux（ユーザー systemd が使えること。ログアウト後も動かすなら `loginctl enable-linger "$USER"`）
- Redis（`redis-server`）、Chromium（ブラウザ操作を使う場合）、fonts-noto-cjk（グラフの日本語）
- ログインに使う OIDC プロバイダー（Google・Keycloak・Authentik など）
- 外部公開する場合はトンネル（Cloudflare Tunnel 等）かリバースプロキシ
- **リリースから立てる場合**: x86_64 で、glibc 2.39 以降の Linux（Ubuntu 24.04・Debian 13 以降など。`ldd --version` で確認できます）。
  NixOS や Alpine（musl）、ARM では動かないので、ソースから立ててください
- **ソースから立てる場合**: Rust（`rust-toolchain.toml` の版）、Node.js 24 + pnpm 9、npm

> パッケージで入れた Redis が自動で起動している場合（Ubuntu・Debian の `redis-server` など）は、下の `yuuka-redis.service` と
> ポート 6379 が重なります。`sudo systemctl disable --now redis-server` で止めるか、`yuuka-redis.service` を使わず、
> `yuuka.service` の `Requires=` と `After=` から `yuuka-redis.service` を外してください。

---

## リリースから立てる

`~/yuuka` に置く例です（別の場所に置くなら、ユニットの例の `%h/yuuka` を書き換えます）。

### 1. ダウンロードして展開する

[リリースの一覧](https://github.com/kawaii-music-moe/yuuka/releases)で版を選び、`yuuka-<版>-linux-x86_64.tar.gz` と
`.sha256` をダウンロードします。同じディレクトリで次を実行します。

```bash
VERSION=<版>                                            # 例: β2.0.0 なら 2.0.0
sha256sum -c "yuuka-$VERSION-linux-x86_64.tar.gz.sha256"   # OK と出ることを確かめる
mkdir ~/yuuka
tar -xzf "yuuka-$VERSION-linux-x86_64.tar.gz" -C ~/yuuka --strip-components=1
cd ~/yuuka
deploy/prod/bin/yuuka --version
```

入っているのは、実行ファイル（`deploy/prod/bin/yuuka`）、画面（管理画面と PWA。`dist/public`）、設定とユニットの雛形、手順書です。
次のものは入っていません。使う場合は、同じ版のタグのソースから各自でビルドします。

- Android・Wear OS（[clients/android](https://github.com/kawaii-music-moe/yuuka/blob/main/clients/android/README.md)）と、デスクトップ（`clients/desktop`）のクライアント
- 音声モデルと音声生成サーバー（[deploy/README.md](../../deploy/README.md#音声モデルpwa-の音声チャット)）。無ければ、読み上げは端末の標準の声になります

### 2. 設定する

```bash
cp deploy/prod/config.yaml.example deploy/prod/config.yaml
ln -s deploy/prod/config.yaml config.yaml                     # yuuka は作業ディレクトリの config.yaml を読む
openssl rand -base64 48 | tr -d '\n' > deploy/prod/secret.key
chmod 600 deploy/prod/config.yaml deploy/prod/secret.key
mkdir -p data
```

`deploy/prod/config.yaml` を編集します。ログインするまでに必要なのは次の項目です。

1. `BASE_URL`: ブラウザで開く URL（[外部公開](#外部公開リバースプロキシ--cloudflare-tunnel)）。
2. `OIDC_ISSUER`・`OIDC_CLIENT_ID`・`OIDC_CLIENT_SECRET`: プロバイダーにクライアントを登録し、戻り先を
   `{BASE_URL}/api/auth/oidc/callback` にします（[設定の例](setup.md#discord-を使わずに立てる最小構成)）。
3. `ADMIN_EMAILS`・`ADMIN_OIDC_SUBJECTS`・`ADMIN_DISCORD_IDS` のどれか: 最初の管理者です。既定は招待制なので、
   指定しないと誰も登録できません。

`secret.key` は、失くすと保存済みのトークンや API キーを読めなくなります。別の場所にも控えてください。

### 3. 起動する

日本以外で使う場合は、先に `yuuka.service` の `TZ` を書き換えます。使い始めてからの変更には注意が要ります
（[タイムゾーン](setup.md#タイムゾーン)）。`YUUKA_INIT_DB=1` は、DB を新しく作る初回だけ渡します。

```bash
mkdir -p ~/.config/systemd/user
cp deploy/systemd/yuuka.service.example       ~/.config/systemd/user/yuuka.service
cp deploy/systemd/yuuka-redis.service.example ~/.config/systemd/user/yuuka-redis.service
# Ubuntu 23.10 以降だけ: 下の「Ubuntu で動かすとき」のコマンドを、ここで実行する
systemctl --user daemon-reload
systemctl --user enable --now yuuka-redis.service
systemctl --user set-environment YUUKA_INIT_DB=1
systemctl --user enable --now yuuka.service
curl -s -o /dev/null -w '%{http_code}\n' --retry 10 --retry-connrefused http://127.0.0.1:3402/   # 200 なら起動している
systemctl --user unset-environment YUUKA_INIT_DB
```

起動しないときは `journalctl --user -u yuuka.service -n 100` を見ます。`{BASE_URL}/manage/` を開き、管理者に指定した
アカウントでログインしたら完了です。ほかの人は、管理画面「招待コード」で発行したリンクから登録します。
毎日の[バックアップ](#db-のバックアップ)も設定してください。

### Ubuntu で動かすとき

Ubuntu 23.10 以降は、一般ユーザーが名前空間を作ることを制限しています（`sysctl kernel.apparmor_restrict_unprivileged_userns`
が `1`）。ユニットの隔離の設定がこれに当たり、`status=218/CAPABILITIES` か `226/NAMESPACE` で起動しません。
名前空間が要る隔離だけを外す追加の設定を置きます。

```bash
for unit in yuuka yuuka-redis yuuka-backup; do
  mkdir -p ~/.config/systemd/user/$unit.service.d
  cp deploy/systemd/no-userns.conf.example ~/.config/systemd/user/$unit.service.d/no-userns.conf
done
systemctl --user daemon-reload
```

外すと、yuuka は実行ユーザーのホーム全体を読み書きできます。ほかの用途のファイルを置いていない、yuuka 専用の OS ユーザーで
動かしてください。隔離を残したい場合は、代わりにホスト側の制限を外す方法もあります
（`kernel.apparmor_restrict_unprivileged_userns=0`）。ただし、ホストのすべてのプログラムに影響します。

---

## リリースから更新する

新しい版の配布物に入っている `deploy/prod/update.sh` で、聞かれたことに答えながら更新します。今の版に
`update.sh` が無くても使えます。新しい版を展開したディレクトリから、今のインストール先を指定して実行します。

```bash
cd /path/to/download                                    # 新しい版をダウンロードした場所
sha256sum -c yuuka-<版>-linux-x86_64.tar.gz.sha256
mkdir yuuka-new && tar -xzf yuuka-<版>-linux-x86_64.tar.gz -C yuuka-new --strip-components=1
yuuka-new/deploy/prod/update.sh --root ~/yuuka
```

`update.sh` は次の順に進め、止める前に一度、了承を求めます。

1. 今の版と新しい版を比べる（新しい版の方が古ければ止める）。
2. CHANGELOG のうち、今の版より新しいすべての版の「更新時の注意」を見せる。
3. 新しい版のマイグレーションを DB の**コピー**に当て、消える表・行が減る表・消える列を数える（`yuuka upgrade-check`。
   サービスを止めず、本物の DB には書かない）。消えるデータがあれば、表と件数を見せて、「消えてよい」と入力しない限り先へ進まない。
4. サービスを止め、DB のバックアップを `data/before-update/` に取り、今の版の実行ファイルと画面を `previous/` に残す。
5. 新しい版を置いて起動し、応答とマイグレーションを確かめる。起動を確かめられなければ、その場で前の版へ戻すかを聞く。
6. 設定の雛形とユニットの例のうち、変わったものの差分を見せる。

- `update.sh` を持つ版からは、`~/yuuka/deploy/prod/update.sh <tar.gz>` と配布物を渡しても更新できます（チェックサムの照合と
  展開もします）。
- 止めずに確かめるだけなら `update.sh check --root ~/yuuka` です。
- `config.yaml`・`secret.key`・`data/` は配布物に入っていないので、そのまま残ります。

### 手で更新する

先に [CHANGELOG.md](https://github.com/kawaii-music-moe/yuuka/blob/main/CHANGELOG.md) かリリースのページで、今の版（`deploy/prod/bin/yuuka --version`）より
新しいすべての版の「更新時の注意」を読みます。マイグレーションは前方専用で、起動時に自動で当たります。
新しい版の実行ファイルで、消えるデータが無いかを先に確かめられます。新しい版を別の場所に展開し、`~/yuuka` で
`<展開先>/deploy/prod/bin/yuuka upgrade-check` を実行します（終了コード 0 なら消えるデータなし、10 なら消えるデータあり、11 なら DB の方が新しい）。

新しい版をダウンロードしたディレクトリで `sha256sum -c` まで済ませ、`ARCHIVE` に tar.gz の絶対パスを入れて実行します。

```bash
ARCHIVE=/path/to/yuuka-<版>-linux-x86_64.tar.gz
cd ~/yuuka
systemctl --user stop yuuka.service
deploy/prod/bin/yuuka backup --to data/before-update        # 失敗したら、ここで止める
rm -rf previous && mkdir previous
mv deploy/prod/bin/yuuka dist/public previous/               # 前の版を残す
tar -xzf "$ARCHIVE" -C ~/yuuka --strip-components=1
systemctl --user start yuuka.service
curl -s -o /dev/null -w '%{http_code}\n' --retry 10 --retry-connrefused http://127.0.0.1:3402/   # 200 なら起動している
```

- `config.yaml`・`secret.key`・`data/` は配布物に入っていないので、そのまま残ります。`run-yuuka.sh` と `redis.conf`、
  雛形、手順書は新しい版で上書きされます。
- 設定キーやユニットが変わった版では、`config.yaml` と `~/.config/systemd/user/` のユニットを手で直します（自動では変わりません）。

### 前の版へ戻す

マイグレーションが当たった DB は、前の版では開けません。DB も更新前に戻すので、**更新した後の書き込みは消えます。**

`update.sh` で更新したときは `deploy/prod/update.sh rollback --root ~/yuuka` で戻せます。今の DB は `data/after-update/` に残ります。
手で戻すときは次のとおりです。

```bash
cd ~/yuuka
systemctl --user stop yuuka.service
mkdir -p data/after-update && mv data/yuuka.db* data/after-update/   # 今の DB を残す
rm -rf deploy/prod/bin/yuuka dist/public
cp -a previous/yuuka deploy/prod/bin/yuuka && cp -a previous/public dist/public
cp "$(ls data/before-update/yuuka-*.db | tail -1)" data/yuuka.db   # 更新の直前のバックアップ
systemctl --user start yuuka.service
```

---

## ソースから立てる

チェックアウトを `~/yuuka` に置く例です（ユニットの例の `%h/yuuka` を、置いた場所に合わせて書き換えます）。

```bash
git clone https://github.com/kawaii-music-moe/yuuka.git ~/yuuka && cd ~/yuuka
git switch develop

# 設定とシークレット（どちらも git 管理外）
cp deploy/prod/config.yaml.example deploy/prod/config.yaml   # BASE_URL・OIDC・Google 等を編集
ln -s deploy/prod/config.yaml config.yaml                     # yuuka は作業ディレクトリの config.yaml を読む
openssl rand -base64 48 | tr -d '\n' > deploy/prod/secret.key
chmod 600 deploy/prod/config.yaml deploy/prod/secret.key

# ユニット
mkdir -p ~/.config/systemd/user
cp deploy/systemd/yuuka.service.example       ~/.config/systemd/user/yuuka.service
cp deploy/systemd/yuuka-redis.service.example ~/.config/systemd/user/yuuka-redis.service
systemctl --user daemon-reload
systemctl --user enable --now yuuka-redis.service
systemctl --user enable yuuka.service
```

- `secret.key` — 暗号化シークレット（`YUUKA_ENCRYPTION_SECRET`）。生値のみを 1 行で保存。失くすと保存済みのトークン・
  API キー等を読めなくなるので、別の場所にも控えておきます。
- `config.yaml` — キーの一覧は [.env.example](../../.env.example)。
- Android アプリも配るなら、JDK 17・Android SDK と FCM の設定（[android_fcm.md](android_fcm.md)）を用意します。無ければ APK なしでデプロイします
  （[clients/android/README.md](../../clients/android/README.md#配布pwa-からダウンロード)）。
- サーバーでの音声生成を使うなら `deploy/systemd/yuuka-tts.service.example` も置きます（[deploy/README.md](../../deploy/README.md#音声モデルpwa-の音声チャット)）。
- ユニットの例はメモリの上限（`MemoryHigh` / `MemoryMax`、Chromium も含む）と隔離を設定しています。ホームは空に見え、
  チェックアウトは読み取りのみで、書き込めるのは `data/` だけです（無いと起動しないので先に作ります）。メモリの上限は
  ホストに合わせて変えてください。Chromium の同時起動数は `YUUKA_BROWSER_MAX_PROCESSES` で制限できます（未設定なら上限なし）。

### 初回のデプロイ

DB がまだ無いので、初回だけ `YUUKA_INIT_DB=1` を渡して新規作成させます。

```bash
mkdir -p data
systemctl --user set-environment YUUKA_INIT_DB=1
pnpm run deploy            # ビルド → deploy/prod/bin/yuuka と dist/public を置いて起動 → 確認
systemctl --user unset-environment YUUKA_INIT_DB
```

初回ログイン前に `ADMIN_DISCORD_IDS` に管理者の Discord ID を設定してください。指定した ID の新規利用者だけが管理者になります。未設定なら、最初のログイン者も一般利用者になります。既存の権限は維持され、設定を後から追加しても既存利用者は自動昇格しません。既存の一般利用者を管理者にする場合は、既存管理者が管理画面から権限を変更してください。

> **既存の DB を持ってくるとき**: `data/yuuka.db` に置きます。V22 以前の DB は V25 で sk-account に紐付いていない利用者が
> 所有データごと削除されるので、[setup.md](setup.md) の「既存 DB を新しい版で開くとき」を先に確認してください。

---

## デプロイ・更新（ソースから立てた場合）

```bash
pnpm run deploy                       # origin/develop を fast-forward → ビルド → 退避 → 入れ替え → 確認
pnpm run deploy:verify                # 確認だけ
pnpm run deploy:rollback -- <退避先>  # 退避した状態（バイナリ・画面・DB）へ戻す
pnpm run deploy:logs                  # journal を追う
```

- 止めている数秒の間にバイナリ・画面・DB・設定を `deploy/prod/backups/` へ退避します（直近 3 件を残す）。
- DB マイグレーションは起動時に自動で当たります。前方専用なので、古い版へ戻すときは DB ごと戻ります（`rollback`）。
- 止める前に、新しいバイナリのマイグレーションを DB のコピーに当てて、消えるデータが無いかを確かめます（`yuuka upgrade-check`）。
  消えるデータがあれば、「消えてよい」と入力しない限り止まります（端末でなければ `YUUKA_ALLOW_DATA_LOSS=1` が要ります）。
- 入れ替えの間は数秒止まり、Bot は自動で再ログインします。

> `pnpm deploy`（`run` 無し）は pnpm 組込みコマンドと衝突するため、必ず `pnpm run deploy` を使います。

---

## 暗号化シークレットのローテーション

1. `deploy/prod/secret.key.new` に新しい鍵を置く（`run-yuuka.sh` が `YUUKA_ENCRYPTION_SECRET_NEW` として渡す）。
2. `systemctl --user restart yuuka.service` → 起動時に全暗号化データが新しい鍵で再暗号化される。
3. 完了後 `secret.key` を新しい鍵に置き換え、`secret.key.new` を削除して再起動。

---

## DB のバックアップ

サーバー全体のデータは `data/yuuka.db` の 1 ファイルにある（利用者ごとの Google Drive バックアップとは別）。
`yuuka backup` が、稼働中のサービスを止めずに一貫したコピーを書く。

```bash
deploy/prod/bin/yuuka backup                      # data/backups/yuuka-<日時>.db に書き、新しい 14 件を残す
deploy/prod/bin/yuuka backup --to /mnt/backup/yuuka --keep 30
```

- `VACUUM INTO` で WAL の内容も含めた読み取りスナップショットを取り、`PRAGMA integrity_check` を通してから保存する。
  検査に失敗したコピーは残さない。保存したファイルは持ち主だけが読める（0600）。
- DB のパスは `--db` か、サーバーと同じ `config.yaml` / 環境変数の `DB_PATH` から読む（作業ディレクトリで実行する）。
- 定期実行は `deploy/systemd/yuuka-backup.service.example` と `yuuka-backup.timer.example`（毎日 04:00）を
  `~/.config/systemd/user/` に置いて `systemctl --user enable --now yuuka-backup.timer`。
- **`deploy/prod/secret.key` は一緒に控える。** 暗号化された値（Gemini キー・Discord トークン・Google の
  リフレッシュトークン・Webhook シークレット等）は、同じ鍵が無いと戻しても読めない。鍵は DB とは別の場所に
  保管し、`yuuka backup` はコピーしない。
- 保存先を同じディスクに置くなら、別のホストやオブジェクトストレージへも写す（`rsync` など）。`data/backups/`
  は `data/` ごと git 管理外。

### 戻し方

1. `systemctl --user stop yuuka.service`
2. 今の DB を退避する: `mv data/yuuka.db data/yuuka.db.broken`（`data/yuuka.db-wal` / `-shm` があれば一緒に）
3. 戻したい世代をコピーする: `cp data/backups/yuuka-<日時>.db data/yuuka.db`
4. `systemctl --user start yuuka.service`。バックアップより新しいバイナリで起動すると、不足分のマイグレーションが
   起動時に当たる（前方専用。古いバイナリへ戻すときは、そのバイナリの時点のバックアップを使う）。
5. 別のホストへ移すときは `secret.key` と `config.yaml` も同じ内容で置く。鍵が違うと保存済みのトークン類は読めない
   （利用者に再登録してもらう）。

## 外部公開（リバースプロキシ / Cloudflare Tunnel）

yuuka は `config.yaml` の `HOST` / `PORT`（例: `127.0.0.1:3402`）で待ち受けます。トンネル / プロキシはこのポートへ
向け、`BASE_URL` をブラウザで開く公開 URL（`https://...`）にします（OAuth の戻り先・Cookie・CSRF 判定に使います）。

### 信頼するプロキシ（`TRUSTED_PROXIES`）

プロキシ経由では、yuuka から見た直前の接続元はプロキシになります。`X-Forwarded-For` から実クライアント IP を
取り出すには、そのプロキシの IP を `TRUSTED_PROXIES`（カンマ区切り）に設定します。同じホストで動かすなら
`127.0.0.1` です（未設定だと X-Forwarded-For を信頼せず、デバイスフロー等のレート制限がプロキシの IP 単位になります）。

### WebSocket（`/ws/chat`）の透過設定

デスクトップクライアント（`docs/design/desktop_client/`）は同一ポートの HTTP `upgrade` で `/ws/chat` を張ります。リバースプロキシは WebSocket upgrade を透過する必要があります。

- **nginx**: 対象 location（または `/`）に以下を付与します。

  ```nginx
  location /ws/chat {
      proxy_pass http://127.0.0.1:3402;
      proxy_http_version 1.1;
      proxy_set_header Upgrade $http_upgrade;
      proxy_set_header Connection "upgrade";
      proxy_set_header Host $host;
      proxy_read_timeout 3600s;   # アイドル接続をプッシュ受信のため長めに保持
  }
  ```

- **Cloudflare Tunnel**: WebSocket は既定で透過されます（追加設定不要）。
- 認証は `Authorization: Bearer <desktop token>`（Cookie 非依存）。プロキシで Authorization ヘッダを削らないこと。

---

## AI プロバイダとモデル

プロセスの作業ディレクトリにある `.env` に次の既定値を指定できます。
現在対応するプロバイダは `gemini` のみです。

```dotenv
LLM_PROVIDER=gemini
LLM_MODEL=gemini-3.5-flash-lite
```

この2項目だけは起動時に自動読込され、同名の環境変数がある場合は環境変数を優先します。
不正なプロバイダ・モデルは起動時に拒否します。本番では作業ディレクトリ（チェックアウト）の `.env` に書きます。
既定値の変更には再起動が必要です。

汎用モードの Bot は、「Bot設定」→「LLM機能」で Bot ごとのプロバイダ・モデルを保存できます。
画面で保存した値を優先し、「既定値に戻す」で環境の既定値を再び使います。
画面での変更は次のメッセージから有効になり、APIキーは変更・削除されません。
秘書モードは「あなたの設定」→「AI モデル」で指定した個人モデルを使います。
既存の個人モデルは維持し、NULL/空の場合だけ環境の既定値へフォールバックします。
モデルの無料枠・利用上限はGoogle AI Studioで確認してください。

## 外部サービスを使う運営者の確認事項

各インスタンスの運営者が、自分の Google Cloud プロジェクト・API キー・Discord アプリについて確認します。以下は 2026-11-11 に公式資料を確認した内容です。公開前や規模が変わる際はリンク先と各管理コンソールの最新案内を確認してください。

### 規約とプライバシーポリシーの用意

ほかの人に使ってもらう前に、利用規約とプライバシーポリシーを用意してください。組み込みのページ（`/manage/terms`・`/manage/privacy`）は、Yuuka の機能に合わせたテンプレートです。法的な確認を受けたものではありません。

- **テンプレートを使う**: 内容が自分の運営に合うかを読んで確かめ、`OPERATOR_NAME`（運営者名）と `OPERATOR_CONTACT`（連絡先の URL・メールアドレスなど）を設定します。未設定の項目は「未設定」と表示されます。どちらも未ログインの人に見えます。
- **自分のページを使う**: `TERMS_URL` と `PRIVACY_POLICY_URL` に URL を設定します。ログイン画面のリンクがそのページに変わり、組み込みのページを開いた人も移ります。管理画面の「全体設定」で保存した値があれば、そちらを優先します。

次の点は運営者ごとに違うため、テンプレートには書いていません。必要なら自分のページに書いてください。

- 利用できる年齢の条件（下の「Gemini API」の条件も確認してください）
- 準拠法と、争いになったときの裁判所
- ログの保存期間、リバースプロキシやアクセス解析など、Yuuka の外で使っているサービス

テンプレートには、会話の記録に保存期限が無いことと、アカウントを削除しても残るもの（操作の記録、自動操作ブラウザの画面の画像、サーバーのバックアップなど）を書いています。アカウントを登録していない Discord の利用者の発言は、その Bot の持ち主がアカウントを削除するまで残ります。利用者から削除を頼まれたときは、運営者が対応します。

### Google OAuth（カレンダー・Drive）

Yuuka は `calendar` と `drive.file` に加えてプロフィール用のスコープを要求します（`crates/yuuka-google/src/http.rs` の `OAUTH_SCOPES`）。Gmail の読み取りは、「メールの要約」を使う利用者にだけ追加で求めます（下の「Gmail」）。公開するプロジェクトには同意画面の運営者情報・ドメイン・規約・プライバシーポリシーと、実際に要求するスコープを登録し、必要な審査を受けてください。

- External / Testing は登録済みのテストユーザー最大 100 人に限られ、認可とリフレッシュトークンは原則 7 日で失効します。Yuuka の Calendar / Drive スコープは基本プロフィールだけの例外に該当しません。継続運用で Testing のままにすると同期やバックアップが止まり、再連携が必要になります。
- 連携が切れると、利用者本人へ 1 度だけ通知します（`YUUKA_RUST_CRON=1` のとき）。管理画面の「連携サービス › 外部アカウント連携」にも表示され、そこから連携し直せます。切れているあいだは、Google へ確かめ直すのは 1 日 1 回です。通信エラーなどの一時的な失敗では通知しません。
- In production への公開と、機密・制限付きスコープの審査完了は別です。未承認スコープで未確認アプリの警告が出る場合は、プロジェクトの累計新規利用者数にも上限があります。

公式: [利用対象・公開状態・上限](https://support.google.com/cloud/answer/15549945?hl=en)、[OAuth 2.0 のトークン失効条件](https://developers.google.com/identity/protocols/oauth2/)、[本番公開と審査](https://developers.google.com/identity/protocols/oauth2/production-readiness/overview)。

### Gmail（メールの要約）

「メールの要約」は既定で無効です。使わせる場合だけ、次を準備します。準備しなくても、カレンダーと Drive の連携には影響しません。以下は 2026-12-23 に公式資料を確認した内容です。

1. OAuth クライアントと同じ Google Cloud プロジェクトで Gmail API を有効にする。
2. 同意画面のスコープに `https://www.googleapis.com/auth/gmail.readonly` を加える。戻り先の URL は、いまの連携と同じです。
3. 利用者が管理画面の Bot設定 › 自動化 › メールの要約 で Gmail の読み取りを許可し、説明に同意して有効にする。Gmail の権限を求めるのは、この操作をした利用者だけです。

定期処理なので、`YUUKA_RUST_CRON=1` のときだけ動きます。Pub/Sub の設定は要りません。

- **審査**: `gmail.readonly` は制限付きスコープです。サーバーに保存して扱う公開アプリには、審査に加えて第三者によるセキュリティ評価が毎年必要です。個人利用や、知り合いだけの少人数（100 人未満）の利用などは審査の例外ですが、その場合も [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy) は適用されます。
- **連携の失効**: External / Testing のままだと、リフレッシュトークンは 7 日で失効します。Gmail の権限を含むトークンは、利用者が Google のパスワードを変えたときにも失効します。失効すると、上の「Google OAuth」のとおり利用者へ 1 度だけ通知します。管理画面から連携し直すと、止まっていた間のメールから続けます（長く止まったときは直近 7 日分まで）。
- **Gemini の無料枠**: 無料枠に送った内容は、製品の改善と人によるレビューに使われることがあり、規約は個人情報や機密情報を送らないよう求めています。メール本文を無料枠へ送ると、上のポリシーの制限（人による閲覧やモデルの学習への利用の禁止）に合わないおそれがあります。有効にする画面でも警告しますが、Yuuka は API キーが無料枠かどうかを判定できません。有料の API キーだけで使うよう案内してください。
- **保存**: メールの本文は、`data/yuuka.db` に暗号化せずに保存します。保存日数（はじめは 30 日）が過ぎるか、Google の連携を解除すると消えます。Bot 単位のバックアップにメールは入りませんが、届いた通知の文面は会話の記録として入ります。サーバー全体のバックアップには、メールも通知も入ります。

公式: [Gmail API のスコープ](https://developers.google.com/workspace/gmail/api/auth/scopes)、[制限付きスコープの審査](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification)。

### Gemini API（入力データ・年齢・地域）

API キーは利用者が登録しますが、運営者は、会話、予定・タスク、家計やレシート、連絡先、音声・画像などが、利用する機能に応じて Google に送信されることを利用者に説明してください。

無料サービスでは入力・出力が製品改善や人によるレビューに使われる場合があり、規約は機微情報・機密情報・個人情報を送らないよう求めています。家計・連絡先などを扱う運用は無料枠を前提にせず、課金状態とデータ取扱条件を確認してください。有料サービスにも不正利用監視等の取扱いがあり、「保存されない」とは案内しないでください。

Gemini API の規約には 18 歳以上という条件、18 歳未満がアクセスしうる API クライアントへの制限、提供地域・用途の条件があります。EEA・スイス・英国の利用者向け提供は有料サービスの条件も確認してください。用途と対象者が条件に適合するか、公開前に判断してください。

公式: [Gemini API 追加利用規約](https://ai.google.dev/gemini-api/terms)、[提供地域](https://ai.google.dev/gemini-api/docs/available-regions)。

### Discord（アプリ認証と特権 Intent は別）

Discord は任意です。Discord を使わない構成（Bot を動かさない・`YUUKA_RUST_DISCORD` を設定しない）は、[セットアップの最小構成](setup.md#discord-を使わずに立てる最小構成)を参照してください。以下は Discord の Bot を動かす場合の注意です。

Yuuka の Gateway 接続は `MESSAGE_CONTENT` を要求します（`crates/yuuka-discord/src/tenant.rs`）。Developer Portal の Bot 設定でも必要な Intent を有効にしてください。未設定・未承認なら接続が拒否される場合があります。

- **アプリ認証**: 100 サーバーを超えて Bot を導入するには認証が必要です。Developer Portal の App Verification の要件を満たしてください。
- **特権 Intent の審査**: 2026-06-10 から、サーバー数ではなく、導入先全体で Bot にアクセスできるユニークユーザー数が基準です。10,000 人のしきい値に近づいたら Portal の通知と申請案内を確認してください。承認済みでも毎年の再申請が必要です。

公式: [アプリ認証](https://support-dev.discord.com/hc/en-us/articles/23926564536471-How-Do-I-Get-My-App-Verified)、[特権 Intent の審査](https://docs.discord.com/developers/gateway/getting-started-with-privileged-intent-review)、[特権 Intent の申請案内](https://support-dev.discord.com/hc/en-us/articles/6205754771351-How-do-I-get-Privileged-Intents-for-my-bot)。
