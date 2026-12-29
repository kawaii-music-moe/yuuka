#!/usr/bin/env bash
# リリースの配布物で立てた Yuuka を、対話で新しい版へ更新する（ソースから立てた本番は deploy-develop.sh）。
#
#   新しい版の配布物を展開したディレクトリで:
#     deploy/prod/update.sh [--root <今のインストール先>]           # 更新する
#   今のインストール先で、ダウンロードした配布物を渡して:
#     deploy/prod/update.sh [--root <インストール先>] <yuuka-<版>-linux-x86_64.tar.gz>
#   そのほか:
#     deploy/prod/update.sh check    [--root <インストール先>]       # 止めずに確かめるだけ
#     deploy/prod/update.sh rollback [--root <インストール先>]       # 直前の更新の前へ戻す（DB も戻る）
#
# 流れ: 版を比べる → CHANGELOG の「更新時の注意」を見せる → 新しい版のマイグレーションを DB のコピーに当てて、
#   消えるデータが無いかを確かめる（yuuka upgrade-check。本物の DB には書かない）→ 了承を得てから止める →
#   DB のバックアップ → 前の版を previous/ に残す → 入れ替えて起動 → 確認。失敗したら、その場で戻すかを聞く。
# 消えるデータがあるときは、表と件数を見せて、決まった言葉を入力しない限り先へ進まない。
set -euo pipefail

SERVICE="${YUUKA_SERVICE:-yuuka.service}"
SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

# ---- 表示と入力 ---------------------------------------------------------------------------------
if [ -t 1 ]; then B=$'\033[1m' R=$'\033[31m' Y=$'\033[33m' G=$'\033[32m' N=$'\033[0m'; else B='' R='' Y='' G='' N=''; fi
step() { printf '\n%s== %s%s\n' "$B" "$*" "$N"; }
info() { printf '   %s\n' "$*"; }
warn() { printf '%s⚠️  %s%s\n' "$Y" "$*" "$N"; }
ok() { printf '%s✅ %s%s\n' "$G" "$*" "$N"; }
die() { printf '%s❌ %s%s\n' "$R" "$*" "$N" >&2; exit 1; }

# yes/no を聞く。既定は no（Enter だけなら no）。
confirm() {
  local answer
  read -r -p "$1 [y/N] " answer || return 1
  [[ "$answer" =~ ^([yY]|[yY][eE][sS]|はい)$ ]]
}
# 決まった言葉の入力を求める。違えば中止。
require_phrase() {
  local answer
  printf '%s%s%s\n' "$B" "$1" "$N"
  read -r -p "続けるなら「$2」と入力（中止は Enter）: " answer || answer=''
  [ "$answer" = "$2" ] || die '中止しました。何も変えていません。'
}

# ---- 版 ----------------------------------------------------------------------------------------
# `yuuka 3.1.0 (abc1234)` → 3.1.0
bin_version() { "$1" --version 2>/dev/null | awk '{print $2}'; }
# $1 > $2 なら真。
version_gt() { [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | tail -1)" = "$1" ]; }

# CHANGELOG のうち、$2 より新しく $3 以下の版の見出しと「更新時の注意」を出す。
changelog_notes() {
  local file="$1" from="$2" to="$3" v found=0
  [ -f "$file" ] || { warn "CHANGELOG.md がありません。リリースのページで「更新時の注意」を読んでください。"; return; }
  while read -r v; do
    if version_gt "$v" "$from" && ! version_gt "$v" "$to"; then
      found=1
      awk -v h="## β$v" '
        $0 == h || index($0, h "（") == 1 { insec = 1; print; next }
        insec && /^## / { exit }
        insec && /^### / { note = ($0 ~ /^### 更新時の注意/); if (note) shown = 1 }
        insec && note { print }
        END { if (insec && !shown) print "（更新時の注意はありません）" }
      ' "$file"
      echo
    fi
  done < <(grep -oE '^## β[0-9]+\.[0-9]+\.[0-9]+' "$file" | sed 's/^## β//' | sort -uV)
  [ "$found" = 1 ] || info "（CHANGELOG に $from より新しい版の記載がありません）"
}

# ---- インストール先 ----------------------------------------------------------------------------
is_install() { [ -x "$1/deploy/prod/bin/yuuka" ] && { [ -e "$1/config.yaml" ] || [ -e "$1/deploy/prod/config.yaml" ]; }; }

resolve_root() {
  local root="${1:-}"
  if [ -z "$root" ]; then
    if [ -d "$SRC/data" ] && is_install "$SRC"; then root="$SRC"
    elif is_install "$HOME/yuuka"; then root="$HOME/yuuka"
    fi
    if [ -n "$root" ]; then
      confirm "インストール先は $root でよいですか？" || root=''
    fi
    if [ -z "$root" ]; then
      read -r -e -p 'インストール先（deploy/prod/bin/yuuka と config.yaml のあるディレクトリ）: ' root
    fi
  fi
  root="${root/#\~/$HOME}"
  [ -d "$root" ] || die "ディレクトリがありません: $root"
  root="$(cd "$root" && pwd)"
  is_install "$root" || die "$root に deploy/prod/bin/yuuka か config.yaml がありません。インストール先を確かめてください。"
  echo "$root"
}

port_of() {
  local cfg port=''
  for cfg in "$1/config.yaml" "$1/deploy/prod/config.yaml"; do
    [ -f "$cfg" ] && port="$(grep -E '^PORT:' "$cfg" | grep -oE '[0-9]+' | head -1 || true)"
    [ -n "$port" ] && break
  done
  echo "${port:-3000}"
}

wait_healthy() {
  local base="http://127.0.0.1:$1"
  for _ in $(seq 1 40); do
    if systemctl --user is-active --quiet "$SERVICE" \
      && [ "$(curl -s -o /dev/null -w '%{http_code}' "$base/" || true)" = 200 ]; then return 0; fi
    sleep 1
  done
  return 1
}

# upgrade-check を実行して、出力を CHECK_OUT・終了コードを CHECK_CODE に入れる。cwd はインストール先
# （サーバーと同じ config.yaml の DB_PATH を読むため）。
run_check() {
  local bin="$1" root="$2"
  set +e
  CHECK_OUT="$(cd "$root" && "$bin" upgrade-check 2>&1)"
  CHECK_CODE=$?
  set -e
}

# ---- 確かめる ----------------------------------------------------------------------------------
# 新しい版（$1 = 配布物のルート）で $2 のインストールを更新してよいかを確かめる。止めない・書かない。
# 結果: FROM / TO（版）・DB（DB のパス）。データが消えるなら了承を得る。駄目なら die。
preflight() {
  local src="$1" root="$2" newbin="$1/deploy/prod/bin/yuuka"
  [ -x "$newbin" ] && [ -f "$src/dist/public/index.html" ] || die "$src は Yuuka の配布物ではありません（deploy/prod/bin/yuuka と dist/public が要ります）。"

  step '版を比べる'
  FROM="$(bin_version "$root/deploy/prod/bin/yuuka")"
  TO="$(bin_version "$newbin")"
  [ -n "$TO" ] || die "新しい版の実行ファイルを起動できません: $newbin"
  [ -n "$FROM" ] || die "今の版の実行ファイルから版を読めません: $root/deploy/prod/bin/yuuka"
  info "今の版:     $FROM（$root）"
  info "新しい版:   $TO（$src）"
  if version_gt "$FROM" "$TO"; then
    die "新しい版（$TO）が今の版（$FROM）より古いです。前の版へ戻すときは「$root/deploy/prod/update.sh rollback --root $root」を使います（DB も戻す必要があるため）。"
  elif [ "$FROM" = "$TO" ]; then
    warn "同じ版（$TO）です。"
    confirm '入れ直しますか？' || die '中止しました。何も変えていません。'
  fi

  step "更新時の注意（$FROM より新しい版）"
  local notes
  notes="$(changelog_notes "$src/CHANGELOG.md" "$FROM" "$TO")"
  printf '%s\n' "$notes" | sed 's/^/   /'
  if grep -q '互換性のない変更' <<<"$notes"; then
    require_phrase '「互換性のない変更」があります。上を読んで、設定やユニットの直しが要るか確かめてください。' '読んだ'
  else
    confirm '上の注意を読みましたか？' || die '中止しました。何も変えていません。'
  fi

  step 'DB を確かめる（コピーに新しい版のマイグレーションを当てる。本物の DB には書きません）'
  run_check "$newbin" "$root"
  printf '%s\n' "$CHECK_OUT" | sed 's/^/   /'
  DB="$(printf '%s\n' "$CHECK_OUT" | sed -n 's/^DB: //p' | head -1)"
  case "$CHECK_CODE" in
    0) ok '消えるデータはありません。' ;;
    10)
      echo
      warn "この更新で、上の「!!」のデータが消えます。"
      info "CHANGELOG の「マイグレーション」に書かれた削除と合っているか確かめてください。合っていなければ更新しないでください。"
      info "続けた場合も、更新の直前の DB はバックアップに残ります（「$root/deploy/prod/update.sh rollback --root $root」で戻せます）。"
      require_phrase 'データが消えることを了承して続けますか？' '消えてよい'
      ;;
    11) die 'DB が新しい版より新しい版で使われています。この版へは更新できません。' ;;
    *)
      if grep -q '不明な引数' <<<"$CHECK_OUT"; then
        warn "新しい版（$TO）には事前の確認（upgrade-check）がありません。消えるデータがあるかを確かめられません。"
        require_phrase '確かめずに続けますか？（CHANGELOG の「マイグレーション」を必ず読んでください）' '確かめずに続ける'
      else
        die 'DB を確かめられませんでした（上の出力）。このまま起動しても同じように失敗します。何も変えていません。'
      fi
      ;;
  esac
  if [ -z "$DB" ]; then
    DB="$(grep -hE '^DB_PATH:' "$root/config.yaml" "$root/deploy/prod/config.yaml" 2>/dev/null | head -1 | sed -E 's/^DB_PATH:[[:space:]]*//; s/^"//; s/"[[:space:]]*$//' || true)"
    DB="${DB:-./data/yuuka.db}"
  fi
  case "$DB" in /*) ;; *) DB="$root/${DB#./}" ;; esac
  [ -f "$DB" ] || die "DB がありません: $DB"
}

# ---- 更新 --------------------------------------------------------------------------------------
do_update() {
  local src="$1" root="$2"
  preflight "$src" "$root"

  local ts db_size avail need was_active=0
  ts="$(date +%Y%m%d-%H%M%S)"
  db_size="$(du -cb "$DB"* 2>/dev/null | tail -1 | cut -f1)"
  avail="$(df -PB1 "$(dirname "$DB")" | awk 'NR==2 {print $4}')"
  need=$(( db_size * 2 + $(du -sb "$src" | cut -f1) ))
  if [ "${avail:-0}" -lt "$need" ]; then
    warn "空きが足りないかもしれません（空き $((avail / 1048576)) MB・目安 $((need / 1048576)) MB）。"
    confirm 'それでも続けますか？' || die '中止しました。何も変えていません。'
  fi
  systemctl --user is-active --quiet "$SERVICE" && was_active=1

  step 'これから行うこと'
  info "1. $SERVICE を止める（止めている間、Bot と画面は使えません。普通は数十秒）"
  info "2. DB のバックアップを $root/data/before-update/ に取る（整合性検査つき）"
  info "3. 今の版（$FROM）の実行ファイルと画面を $root/previous/ に残す（前回の previous/ は消します）"
  info "4. 新しい版（$TO）を置いて起動し、確認する"
  info "config.yaml・secret.key・data/ はそのまま残ります。"
  confirm '始めますか？' || die '中止しました。何も変えていません。'

  step "$SERVICE を止める"
  systemctl --user stop "$SERVICE"

  step 'DB のバックアップ'
  local out backup
  out="$(cd "$root" && "$src/deploy/prod/bin/yuuka" backup --db "$DB" --to "$root/data/before-update" 2>&1)" || {
    printf '%s\n' "$out" | sed 's/^/   /'
    [ "$was_active" = 1 ] && systemctl --user start "$SERVICE"
    die 'バックアップに失敗したので止めました（今の版のまま起動し直しました）。'
  }
  printf '%s\n' "$out" | sed 's/^/   /'
  backup="$(printf '%s\n' "$out" | sed -n 's/^バックアップを保存しました: \(.*\)（.*$/\1/p' | head -1)"
  [ -f "$backup" ] || { [ "$was_active" = 1 ] && systemctl --user start "$SERVICE"; die 'バックアップのファイルが見つかりません（今の版のまま起動し直しました）。'; }
  chmod 600 "$backup"

  step '前の版を previous/ に残して入れ替える'
  local prev="$root/previous"
  rm -rf "$prev.new" && mkdir -p "$prev.new/examples"
  # 設定の雛形とユニットの例を、新しい版との比較のために残す。
  (cd "$root" && cp --parents -t "$prev.new/examples" deploy/prod/config.yaml.example .env.example deploy/systemd/*.example 2>/dev/null || true)
  {
    printf 'FROM_VERSION=%q\n' "$FROM"
    printf 'TO_VERSION=%q\n' "$TO"
    printf 'DB_PATH=%q\n' "$DB"
    printf 'DB_BACKUP=%q\n' "$backup"
    printf 'UPDATED_AT=%q\n' "$ts"
  } > "$prev.new/update.env"
  mv "$root/deploy/prod/bin/yuuka" "$prev.new/yuuka"
  if [ -d "$root/dist/public" ]; then mv "$root/dist/public" "$prev.new/public"; fi
  rm -rf "$prev" && mv "$prev.new" "$prev"
  # 配布物を上書きで置く（config.yaml・secret.key・data/ は配布物に無いので残る）。
  # --no-overwrite-dir: 既にあるディレクトリ（インストール先そのものを含む）の権限は変えない。展開元が mktemp -d（700）
  # などのとき、「.」の権限がインストール先に写ってしまうため。
  (cd "$src" && tar -cf - --exclude=./data --exclude=./previous --exclude=./config.yaml \
     --exclude=./deploy/prod/config.yaml --exclude=./deploy/prod/secret.key --exclude=./deploy/prod/secret.key.new .) \
    | (cd "$root" && tar --no-overwrite-dir -xf -)
  info "前の版: $prev（DB のバックアップ: $backup）"

  step "$SERVICE を起動して確かめる"
  local since port
  since="$(date '+%Y-%m-%d %H:%M:%S')"
  port="$(port_of "$root")"
  systemctl --user start "$SERVICE"
  if wait_healthy "$port"; then
    ok "起動しました（http://127.0.0.1:$port/ → 200）。"
    run_check "$root/deploy/prod/bin/yuuka" "$root"
    if [ "$CHECK_CODE" = 0 ] && grep -q '当たるマイグレーション: なし' <<<"$CHECK_OUT"; then
      ok "マイグレーションは当たり終わっています（$(printf '%s\n' "$CHECK_OUT" | sed -n 's/^スキーマ: .* → //p')）。"
    else
      warn 'マイグレーションの状態を確かめられませんでした:'
      printf '%s\n' "$CHECK_OUT" | sed 's/^/   /'
    fi
  else
    echo
    warn "起動を確認できません（$SERVICE・http://127.0.0.1:$port/）。直近のログ:"
    journalctl --user -u "$SERVICE" --since "$since" --no-pager -n 40 -o cat 2>/dev/null | sed 's/^/   /' || true
    if confirm "前の版（$FROM）と更新前の DB へ戻しますか？"; then
      restore "$root" yes
      exit 1
    fi
    die "戻さずに終わります。あとで戻すなら: $root/deploy/prod/update.sh rollback --root $root"
  fi

  step '設定とユニットの例の変更'
  local f changed=0
  for f in deploy/prod/config.yaml.example .env.example deploy/systemd/yuuka.service.example \
           deploy/systemd/yuuka-redis.service.example deploy/systemd/yuuka-backup.service.example \
           deploy/systemd/yuuka-backup.timer.example; do
    if [ -f "$root/$f" ] && ! cmp -s "$prev/examples/$f" "$root/$f" 2>/dev/null; then
      changed=1
      info "--- $f"
      diff -u "$prev/examples/$f" "$root/$f" 2>/dev/null | tail -n +3 | sed 's/^/     /' || true
    fi
  done
  if [ "$changed" = 1 ]; then
    warn "雛形が変わっています。config.yaml と ~/.config/systemd/user/ のユニットは自動では変わりません。必要なら手で直してください。"
  else
    info '変更はありません。'
  fi

  echo
  ok "$FROM → $TO に更新しました。"
  info "戻すなら: $root/deploy/prod/update.sh rollback --root $root（更新した後の書き込みは消えます）"
  if [ -n "${STAGING:-}" ]; then rm -rf -- "$STAGING"; fi
}

# ---- 戻す --------------------------------------------------------------------------------------
# $2 = yes なら確認を省く（更新に失敗して、その場で戻すと答えたとき）。
restore() {
  local root="$1" asked="${2:-}" prev="$1/previous"
  local FROM_VERSION='' TO_VERSION='' DB_PATH='' DB_BACKUP='' UPDATED_AT=''
  [ -x "$prev/yuuka" ] && [ -d "$prev/public" ] || die "$prev に前の版がありません（更新を 1 度もしていないか、手で消されています）。"
  if [ -f "$prev/update.env" ]; then
    # shellcheck disable=SC1091
    . "$prev/update.env"
  else
    # 手順書（deployment.md）どおりに手で更新したとき: 直前のバックアップを使う。
    DB_PATH="$root/data/yuuka.db"
    DB_BACKUP="$(ls "$root"/data/before-update/yuuka-*.db 2>/dev/null | tail -1 || true)"
    FROM_VERSION="$(bin_version "$prev/yuuka")"
    TO_VERSION="$(bin_version "$root/deploy/prod/bin/yuuka")"
  fi
  [ -f "$DB_BACKUP" ] || die "更新前の DB のバックアップがありません: ${DB_BACKUP:-（記録なし）}"

  step '前の版へ戻す'
  info "版:     ${TO_VERSION:-?} → ${FROM_VERSION:-?}"
  info "DB:     $DB_BACKUP を $DB_PATH に戻す"
  info "今の DB は $root/data/after-update/ に残します。"
  if [ "$asked" != yes ]; then
    require_phrase "更新した後（${UPDATED_AT:-?} 以降）の書き込みは、戻した DB には入りません。" '戻す'
  fi

  local ts port
  ts="$(date +%Y%m%d-%H%M%S)"
  systemctl --user stop "$SERVICE"
  mkdir -p "$root/data/after-update/$ts"
  local f
  for f in "$DB_PATH" "$DB_PATH-wal" "$DB_PATH-shm"; do
    if [ -e "$f" ]; then mv "$f" "$root/data/after-update/$ts/"; fi
  done
  rm -rf "$root/deploy/prod/bin/yuuka" "$root/dist/public"
  cp -a "$prev/yuuka" "$root/deploy/prod/bin/yuuka"
  cp -a "$prev/public" "$root/dist/public"
  cp "$DB_BACKUP" "$DB_PATH" && chmod 600 "$DB_PATH"
  port="$(port_of "$root")"
  systemctl --user start "$SERVICE"
  if wait_healthy "$port"; then
    ok "${FROM_VERSION:-前の版} に戻しました（更新後の DB: $root/data/after-update/$ts/）。"
  else
    die "戻しましたが、起動を確認できません: journalctl --user -u $SERVICE -n 50"
  fi
}

# ---- 入口 --------------------------------------------------------------------------------------
main() {
  local cmd=update root='' archive=''
  while [ $# -gt 0 ]; do
    case "$1" in
      --) ;;
      update|check|rollback) cmd="$1" ;;
      --root) root="${2:-}"; [ -n "$root" ] || die '--root にディレクトリを指定してください'; shift ;;
      -h|--help) sed -n '2,16p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; return 0 ;;
      *.tar.gz) archive="$1" ;;
      *) die "不明な引数: $1（--help で使い方）" ;;
    esac
    shift
  done
  [ -t 0 ] || die '対話で進めます。端末から実行してください。'
  for c in systemctl curl tar sort awk; do command -v "$c" >/dev/null || die "$c がありません"; done
  root="$(resolve_root "$root")"

  # 同じインストール先で 2 つ同時に動かさない。
  if command -v flock >/dev/null; then
    if [ -d "$root/data" ]; then exec 9>"$root/data/.update.lock"; else exec 9>"$root/.update.lock"; fi
    flock -n 9 || die '別の更新か巻き戻しが動いています。'
  fi

  case "$cmd" in
    rollback) restore "$root" ;;
    check|update)
      if [ -n "$archive" ]; then
        # 配布物を展開して、新しい版の update.sh で続ける（新しい版の確認の仕方を使うため）。
        archive="$(cd "$(dirname "$archive")" && pwd)/$(basename "$archive")"
        [ -f "$archive" ] || die "ファイルがありません: $archive"
        step '配布物を確かめて展開する'
        if [ -f "$archive.sha256" ]; then
          (cd "$(dirname "$archive")" && sha256sum -c "$(basename "$archive").sha256") || die 'チェックサムが合いません。ダウンロードし直してください。'
        else
          warn "$(basename "$archive").sha256 がありません。リリースのページのチェックサムと照らせません。"
          confirm 'それでも続けますか？' || die '中止しました。'
        fi
        local staging="$root/.update-staging"
        rm -rf -- "$staging" && mkdir -p "$staging"
        tar -xzf "$archive" -C "$staging" --strip-components=1
        [ -x "$staging/deploy/prod/update.sh" ] || die '配布物に deploy/prod/update.sh がありません（この版はこのスクリプトでは更新できません。docs/guide/deployment.md の手順で更新してください）。'
        exec 9>&-
        STAGING="$staging" exec "$staging/deploy/prod/update.sh" "$cmd" --root "$root"
      fi
      if [ "$SRC" = "$root" ]; then
        die "$root は今のインストール先です。新しい版の配布物（.tar.gz）を引数に渡すか、展開した新しい版のディレクトリから実行してください。"
      fi
      if [ "$cmd" = check ]; then
        preflight "$SRC" "$root"
        echo; ok '確認だけしました。何も変えていません。'
        if [ -n "${STAGING:-}" ]; then rm -rf -- "$STAGING"; fi
      else
        do_update "$SRC" "$root"
      fi
      ;;
  esac
}

# main を読み終えてから実行する（更新の途中でこのファイルが置き換わっても、続きを読み違えないように）。
main "$@"; exit $?
