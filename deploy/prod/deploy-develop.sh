#!/usr/bin/env bash
# 本番（systemd ユーザーサービス yuuka.service）へ develop の最新版をデプロイする。main には出さない。
#
#   deploy/prod/deploy-develop.sh                  # origin/develop の最新を本番へ
#   deploy/prod/deploy-develop.sh rollback <dir>   # 退避した状態（バイナリ・画面・DB）へ戻す
#   deploy/prod/deploy-develop.sh verify           # 確認だけ
#   （pnpm run deploy / deploy:rollback <dir> / deploy:verify からも呼べる）
#
# 本番は本体のチェックアウト（/home/suki/apps/yuuka・develop）を作業ディレクトリに動いている:
#   バイナリ deploy/prod/bin/yuuka（run-yuuka.sh が起動）・画面 dist/public（管理画面 + pwa/）・
#   DB data/yuuka.db・音声モデル data/tts-models（手で配置・tools/irodori-onnx/README.md）。
#
# 流れ: develop を fast-forward → リリースビルド（Rust・管理画面・PWA）を別の場所に作る →
#   新しいバイナリのマイグレーションを DB のコピーに当てて、消えるデータが無いかを確かめる（yuuka upgrade-check。
#   消えるなら了承を求める・YUUKA_ALLOW_DATA_LOSS=1）→ サービスを止めて、今の状態（バイナリ・画面・DB・設定）を deploy/prod/backups/<時刻>-develop-<sha>/
#   へ退避（直近 3 件だけ残す・KEEP_BACKUPS）→ 入れ替えて起動 → 確認。確認に失敗したら rollback の手順を表示する（自動では戻さない:
#   マイグレーションを当てた後に古いバイナリへ戻すと DB も戻す必要があり、デプロイ後の書き込みが消えるため）。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PROD="$ROOT/deploy/prod"
SERVICE=yuuka.service
# deploy/prod/backups に残すデプロイ時の退避の数（1 件で約 120MB）。
KEEP_BACKUPS=3
PORT="$(grep -E '^PORT:' "$PROD/config.yaml" | grep -oE '[0-9]+' | head -1)"
BASE="http://127.0.0.1:${PORT:-3402}"
cd "$ROOT"

log() { printf '\033[1m== %s\033[0m\n' "$*"; }
die() { printf '❌ %s\n' "$*" >&2; exit 1; }

# Android アプリ（clients/android）の APK を作り、$1（PWA の配信元の android/）へ置く。バックエンドが
# /android/agent-desk.apk・/android/version.json で配信し、PWA の設定画面からダウンロードできる。
# 任意: FCM の設定（config.yaml の FCM_*・docs/guide/android_fcm.md）がそろっていない、JDK 17 と Android SDK
# （ANDROID_HOME か clients/android/local.properties）が無い、またはビルドに失敗したときは警告だけ出して APK なしで
# 続ける（本番のデプロイは止めない）。
#   - 署名鍵は初回に deploy/prod/android-release.jks を作り、以後同じ鍵で署名する（端末で上書き更新できる）。
#     鍵とパスワード（android-keystore.env）は git 管理外。無くすと既存のインストールを更新できなくなる。
#   - ログイン画面のサーバー欄の初期値は config.yaml の BASE_URL、versionCode は develop のコミット数。
build_android() {
  local out="$1" keystore="$PROD/android-release.jks" keyenv="$PROD/android-keystore.env" base dist
  # アプリは FCM で起こされて通知を受け取るので、FCM を使えない設定では作らない（作っても使えない）。
  if ! "$ROOT/scripts/check-fcm-config.sh" "$PROD/config.yaml"; then
    echo "  ⚠ FCM の設定が無いため Android アプリ（APK）は作りません（docs/guide/android_fcm.md・PWA の設定画面は「配信されていません」になります）"
    return 0
  fi
  if ! command -v java >/dev/null || ! command -v keytool >/dev/null \
    || { [ -z "${ANDROID_HOME:-}" ] && [ ! -f "$ROOT/clients/android/local.properties" ]; }; then
    echo "  ⚠ JDK か Android SDK が無いため Android アプリ（APK）は作りません（PWA の設定画面は「配信されていません」になります）"
    return 0
  fi
  if [ ! -f "$keystore" ]; then
    local pass
    pass="$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')"
    ( umask 077
      keytool -genkeypair -keystore "$keystore" -storetype PKCS12 -alias agentdesk -keyalg RSA -keysize 4096 \
        -validity 10000 -storepass "$pass" -keypass "$pass" -dname "CN=Agent Desk" >/dev/null
      printf 'export ANDROID_KEYSTORE_PASSWORD=%s\nexport ANDROID_KEY_ALIAS=agentdesk\n' "$pass" > "$keyenv" )
    echo "  Android の署名鍵を作りました: $keystore（$keyenv と一緒に別の場所へも保管してください）"
  fi
  base="$(sed -nE 's/^BASE_URL:[[:space:]]*"?([^"#[:space:]]*)"?.*/\1/p' "$PROD/config.yaml" | head -1)"
  dist="$ROOT/clients/android/app/build/dist"
  if ( set -a; . "$keyenv"; set +a
       ANDROID_KEYSTORE_FILE="$keystore" YUUKA_API_BASE="$base" ANDROID_VERSION_CODE="$(git rev-list --count HEAD)" \
         "$ROOT/clients/android/gradlew" -p "$ROOT/clients/android" --no-daemon --console=plain -q :app:exportApk ); then
    mkdir -p "$out" && cp "$dist/agent-desk.apk" "$dist/version.json" "$out/"
  else
    echo "  ⚠ Android アプリ（APK）のビルドに失敗しました。APK なしでデプロイを続けます"
  fi
}

# 今の本番の状態（バイナリ・画面・DB・設定・記録）を $1 へ退避する。DB はサービス停止中に呼ぶこと。
snapshot() {
  local dest="$1"
  mkdir -p "$dest/data"
  # 初回（まだ何も置いていない）でも止まらないよう、在るものだけ写す。
  [ -e "$PROD/bin/yuuka" ] && cp -a "$PROD/bin/yuuka" "$dest/yuuka"
  [ -d "$ROOT/dist/public" ] && cp -a "$ROOT/dist/public" "$dest/public"
  cp -a "$PROD/config.yaml" "$PROD/run-yuuka.sh" "$dest/"
  cp -a "$PROD"/deployed-revision "$PROD"/deployed-frontend-revision "$dest/" 2>/dev/null || true
  for f in yuuka.db yuuka.db-wal yuuka.db-shm; do
    [ -e "$ROOT/data/$f" ] && cp -a "$ROOT/data/$f" "$dest/data/"
  done
  chmod 700 "$dest/data"
}

# 退避を新しい順に $KEEP_BACKUPS 件だけ残す（フォルダ名の先頭は UTC の時刻なので名前順＝時刻順）。
prune_backups() {
  local old
  old="$(find "$PROD/backups" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' | sort | head -n -"$KEEP_BACKUPS")"
  [ -n "$old" ] || return 0
  while IFS= read -r name; do
    rm -rf -- "${PROD:?}/backups/$name"
    echo "  古い退避を削除: $name"
  done <<< "$old"
}

wait_healthy() {
  for _ in $(seq 1 30); do
    if [ "$(curl -s -o /dev/null -w '%{http_code}' "$BASE/")" = 200 ]; then return 0; fi
    sleep 1
  done
  return 1
}

# 起動後の確認。失敗したら非 0。
verify() {
  local since="$1" ok=1 code
  systemctl --user is-active --quiet "$SERVICE" || { echo "❌ $SERVICE が動いていません"; return 1; }
  wait_healthy || { echo "❌ $BASE/ が 200 を返しません"; return 1; }
  check() { # <説明> <期待する HTTP コード> <パス>
    code="$(curl -s -o /dev/null -w '%{http_code}' "$BASE$3")"
    if [ "$code" = "$2" ]; then echo "  ✅ $1（$3 → $code）"; else echo "  ❌ $1（$3 → $code、期待 $2）"; ok=0; fi
  }
  check 'PWA のシェル' 200 /
  check '音声画面' 200 /voice
  check '管理画面' 200 /manage/
  check '未ログインの API は 401' 401 /api/me
  local model="" dir
  for dir in "$ROOT"/data/tts-models/*/; do
    [ -d "$dir" ] && [ "${dir%.partial/}" = "$dir" ] && model="$(basename "$dir")"
  done
  if [ -n "$model" ]; then check "音声モデル（$model）" 200 "/tts-models/$model/manifest.json"
  else echo "  ⚠️  data/tts-models に音声モデルがありません（音声画面は標準の読み上げになります）"; fi
  if curl -sI "$BASE/" | grep -qi "content-security-policy:.*script-src 'self' 'wasm-unsafe-eval'"; then echo "  ✅ CSP（wasm-unsafe-eval）"
  else echo "  ❌ CSP に wasm-unsafe-eval がありません"; ok=0; fi
  local logs
  # Discord のログインは HTTP が応答し始めてから数秒後になる。最大 20 秒待ってから数える。
  for _ in $(seq 1 20); do
    logs="$(journalctl --user -u "$SERVICE" --since "$since" --no-pager -o cat 2>/dev/null || true)"
    echo "$logs" | grep -q 'Discord ログイン成功' && break
    sleep 1
  done
  sleep 3
  logs="$(journalctl --user -u "$SERVICE" --since "$since" --no-pager -o cat 2>/dev/null || true)"
  if echo "$logs" | grep -q 'db migrations applied successfully'; then
    echo "  ✅ マイグレーション: $(echo "$logs" | grep -oE 'applying migration: V[0-9]+__[a-z_]+' | sed 's/applying migration: //' | paste -sd ' ' - | sed 's/^$/なし/')"
  else echo "  ❌ マイグレーションの完了ログがありません"; ok=0; fi
  echo "  ・Discord ログイン: $(echo "$logs" | grep -c 'Discord ログイン成功' || true) 件 / ERROR: $(echo "$logs" | grep -c ' ERROR ' || true) 件"
  [ "$ok" = 1 ]
}

rollback() {
  local dir="${1:-}"
  [ -n "$dir" ] && [ -x "$dir/yuuka" ] && [ -d "$dir/public" ] || die "usage: $0 rollback <deploy/prod/backups/...>（yuuka と public を含む退避フォルダ）"
  [ -f "$dir/data/yuuka.db" ] || die "$dir/data/yuuka.db がありません"
  echo "⚠️  $dir の状態へ戻します。DB も退避時点に戻るため、それ以降の書き込みは消えます。"
  read -r -p '続けるなら yes と入力: ' answer
  [ "$answer" = yes ] || die '中止しました'
  local ts; ts="$(date -u +%Y%m%dT%H%M%SZ)"
  local since; since="$(date '+%Y-%m-%d %H:%M:%S')"
  systemctl --user stop "$SERVICE"
  snapshot "$PROD/backups/${ts}-before-rollback"
  install -m 755 "$dir/yuuka" "$PROD/bin/yuuka.new" && mv "$PROD/bin/yuuka.new" "$PROD/bin/yuuka"
  rm -rf "$ROOT/dist/public.old" && mv "$ROOT/dist/public" "$ROOT/dist/public.old" && cp -a "$dir/public" "$ROOT/dist/public" && rm -rf "$ROOT/dist/public.old"
  rm -f "$ROOT/data/yuuka.db-wal" "$ROOT/data/yuuka.db-shm"
  cp -a "$dir/data/." "$ROOT/data/"
  cp -a "$dir"/deployed-revision "$dir"/deployed-frontend-revision "$PROD/" 2>/dev/null || true
  systemctl --user start "$SERVICE"
  wait_healthy && echo "✅ 戻しました（今の状態は $PROD/backups/${ts}-before-rollback に退避）" || die "起動を確認できません: journalctl --user -u $SERVICE --since '$since'"
}

# 新しいバイナリ（$1/yuuka）で、マイグレーションによって消えるデータが無いかを確かめる（yuuka upgrade-check）。
# 消えるデータがあれば、端末では「消えてよい」の入力を求め、端末でなければ YUUKA_ALLOW_DATA_LOSS=1 が無い限り止める。
check_db() {
  local stage="$1" code=0 answer
  "$stage/yuuka" upgrade-check | sed 's/^/  /' || code="${PIPESTATUS[0]}"
  case "$code" in
    0) ;;
    10)
      if [ "${YUUKA_ALLOW_DATA_LOSS:-}" = 1 ]; then
        echo '⚠️  YUUKA_ALLOW_DATA_LOSS=1 なので、データが消えるまま続けます'
      elif [ -t 0 ]; then
        echo '⚠️  上の「!!」のデータが消えます。CHANGELOG の「マイグレーション」と合っているか確かめてください。'
        read -r -p '続けるなら「消えてよい」と入力（中止は Enter）: ' answer || answer=''
        [ "$answer" = 消えてよい ] || { rm -rf "$stage"; die '中止しました（本番は変えていません）'; }
      else
        rm -rf "$stage"
        die 'マイグレーションで消えるデータがあります。確かめてから YUUKA_ALLOW_DATA_LOSS=1 で実行し直してください（本番は変えていません）'
      fi
      ;;
    *) rm -rf "$stage"; die "DB を確かめられません（upgrade-check の終了コード $code・本番は変えていません）" ;;
  esac
}

deploy() {
  [ "$(git branch --show-current)" = develop ] || die '本体のチェックアウトが develop ではありません'
  git diff --quiet HEAD -- || die '追跡中のファイルに未コミットの変更があります'
  # ログイン先に既定値は無い。書き忘れたまま入れ替えると、本番でログインできなくなる。
  if grep -qE '^OIDC_CLIENT_SECRET:' "$PROD/config.yaml" && ! grep -qE '^OIDC_ISSUER:[[:space:]]*"?https?://' "$PROD/config.yaml"; then
    die "$PROD/config.yaml に OIDC_ISSUER がありません（deploy/README.md のログインの節）"
  fi
  log 'develop を最新にする'
  git fetch -q origin develop
  git merge -q --ff-only origin/develop
  local rev prev short ts stage
  rev="$(git rev-parse HEAD)"
  prev="$(cat "$PROD/deployed-revision" 2>/dev/null || echo unknown)"
  short="$(git rev-parse --short HEAD)"
  ts="$(date -u +%Y%m%dT%H%M%SZ)"
  if [ "$rev" = "$prev" ]; then echo "本番は既に $short です（何もしません）"; return 0; fi
  echo "  $prev → $rev"
  git log --oneline "${prev}..${rev}" 2>/dev/null | head -20 || true

  log 'ビルド（Rust・管理画面・PWA・Android）'
  pnpm install --frozen-lockfile --silent
  # dev の Vite も同じ node_modules を使っているので、消さずに lock に合わせる（ci は消してから入れ直す）。
  # --no-save: npm の版の違いで package-lock.json が書き換わり、次のデプロイが「未コミットの変更」で止まるのを防ぐ。
  npm --prefix clients/pwa install --no-audit --no-fund --silent --no-save
  git diff --quiet -- clients/pwa/package-lock.json || die 'clients/pwa/package-lock.json が書き換わりました'
  YUUKA_GIT_SHA="$short" cargo build --release --bin yuuka
  # 本番が配信中の dist/public には書かず、別の場所に作ってから入れ替える。
  stage="$ROOT/target/prod-stage-$ts"
  rm -rf "$stage" && mkdir -p "$stage"
  pnpm exec vite build --config frontend/vite.config.ts --outDir "$stage/public" --emptyOutDir --logLevel warn
  npm --prefix clients/pwa run build --silent
  cp -a "$ROOT/clients/pwa/dist" "$stage/public/pwa"
  build_android "$stage/public/pwa/android"
  install -m 755 "${CARGO_TARGET_DIR:-$ROOT/target}/release/yuuka" "$stage/yuuka"
  [ -f "$stage/public/index.html" ] && [ -f "$stage/public/pwa/index.html" ] || die '画面のビルド結果が足りません'

  log 'DB を確かめる（新しいバイナリのマイグレーションを DB のコピーに当てる・本番は止めない）'
  check_db "$stage"

  log '本番を止めて退避・入れ替え'
  local backup="$PROD/backups/${ts}-develop-${short}" since
  since="$(date '+%Y-%m-%d %H:%M:%S')"
  systemctl --user stop "$SERVICE"
  snapshot "$backup"
  mkdir -p "$PROD/bin" "$ROOT/dist"
  mv "$stage/yuuka" "$PROD/bin/yuuka.new" && mv "$PROD/bin/yuuka.new" "$PROD/bin/yuuka"
  rm -rf "$ROOT/dist/public.old"
  if [ -d "$ROOT/dist/public" ]; then mv "$ROOT/dist/public" "$ROOT/dist/public.old"; fi
  mv "$stage/public" "$ROOT/dist/public" && rm -rf "$ROOT/dist/public.old"
  rm -rf "$stage"
  echo "$rev" > "$PROD/deployed-revision"
  echo "$rev" > "$PROD/deployed-frontend-revision"
  systemctl --user start "$SERVICE"

  log '確認'
  local result=ok
  verify "$since" || result=failed
  cat > "$backup/deployment.json" <<JSON
{
  "revision": "$rev",
  "previousRevision": "$prev",
  "source": "$ROOT (develop)",
  "deployedAt": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "binarySha256": "$(sha256sum "$PROD/bin/yuuka" | cut -d' ' -f1)",
  "script": "deploy/prod/deploy-develop.sh",
  "verification": "$result"
}
JSON
  if [ "$result" = ok ]; then
    prune_backups
    echo "✅ $short を本番へデプロイしました（直前の状態: $backup）"
  else
    echo "❌ 確認に失敗しました。ログ: journalctl --user -u $SERVICE --since '$since'"
    echo "   戻すなら: $0 rollback $backup"
    exit 1
  fi
}

# pnpm 10+ は `pnpm run deploy:rollback -- <dir>` の `--` もそのまま渡すので読み飛ばす。
[ "${1:-}" = -- ] && shift
[ "${2:-}" = -- ] && set -- "$1" "${@:3}"
case "${1:-deploy}" in
  deploy) deploy ;;
  rollback) rollback "${2:-}" ;;
  verify) verify "$(date -d '-10 min' '+%Y-%m-%d %H:%M:%S')" ;;
  *) die "usage: $0 [deploy | rollback <backup-dir> | verify]" ;;
esac
