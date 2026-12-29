#!/usr/bin/env bash
# 配布物だけで新しいインスタンスを立て、更新できることを確かめる（release.yml の smoke ジョブ）。
#
#   scripts/test-release.sh <yuuka-*.tar.gz> <期待する版>
#
# docs/guide/deployment.md の「リリースから立てる」「リリースから更新する」と同じ手順を、ユーザー systemd で実行する。
# ~/yuuka と ~/.config/systemd/user に書き込むので、使い捨ての GitHub-hosted ランナーでだけ動かす。
set -euo pipefail
[[ $# == 2 ]] || { echo 'Usage: scripts/test-release.sh <archive> <version>' >&2; exit 2; }
[[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_ENVIRONMENT:-}" == github-hosted ]] || {
  echo 'GitHub-hosted ランナー専用です。' >&2; exit 2; }
archive="$(realpath "$1")"
expected="yuuka $2"
base=http://127.0.0.1:3402
units="$HOME/.config/systemd/user"

fail() {
  echo "❌ $*" >&2
  systemctl --user status --no-pager yuuka.service yuuka-redis.service yuuka-backup.service >&2 || true
  journalctl --user --no-pager -n 60 >&2 || true
  exit 1
}
check() { # <期待する HTTP コード> <パス>
  local code
  code="$(curl -s -o /dev/null -w '%{http_code}' "$base$2" || true)"
  [[ "$code" == "$1" ]] || fail "$2 → $code（期待 $1）"
  echo "✅ $2 → $code"
}
verify_running() {
  local _
  for _ in $(seq 1 30); do
    curl -sf -o /dev/null "$base/" && break
    sleep 1
  done
  systemctl --user is-active --quiet yuuka.service || fail 'yuuka.service が動いていません'
  check 200 /
  check 200 /voice
  check 200 /manage/
  check 401 /api/me
  systemctl --user is-active --quiet yuuka-redis.service || fail 'yuuka-redis.service が動いていません'
  systemctl --user start yuuka-backup.service || fail 'yuuka-backup.service が失敗しました'
}

echo '== リリースから立てる'
(cd "$(dirname "$archive")" && sha256sum -c "$(basename "$archive").sha256")
mkdir "$HOME/yuuka"
tar -xzf "$archive" -C "$HOME/yuuka" --strip-components=1
cd "$HOME/yuuka"
actual="$(deploy/prod/bin/yuuka --version)"
[[ "$actual" == "$expected" ]] || fail "版が違います: $actual（期待 $expected）"
echo "✅ $actual"

cp deploy/prod/config.yaml.example deploy/prod/config.yaml
ln -s deploy/prod/config.yaml config.yaml
openssl rand -base64 48 | tr -d '\n' > deploy/prod/secret.key
chmod 600 deploy/prod/config.yaml deploy/prod/secret.key
mkdir -p data "$units"
cp deploy/systemd/yuuka.service.example "$units/yuuka.service"
cp deploy/systemd/yuuka-redis.service.example "$units/yuuka-redis.service"
cp deploy/systemd/yuuka-backup.service.example "$units/yuuka-backup.service"
# ランナーは Ubuntu なので、まず「Ubuntu で動かすとき」の設定で確かめる。
for unit in yuuka yuuka-redis yuuka-backup; do
  mkdir -p "$units/$unit.service.d"
  cp deploy/systemd/no-userns.conf.example "$units/$unit.service.d/no-userns.conf"
done
systemctl --user daemon-reload
systemctl --user enable --now yuuka-redis.service
systemctl --user set-environment YUUKA_INIT_DB=1
systemctl --user enable --now yuuka.service
verify_running
systemctl --user unset-environment YUUKA_INIT_DB
[[ -f data/yuuka.db ]] || fail 'data/yuuka.db が作られていません'

echo '== リリースから更新する'
before="$(sha256sum deploy/prod/config.yaml deploy/prod/secret.key)"
systemctl --user stop yuuka.service
deploy/prod/bin/yuuka backup --to data/before-update
rm -rf previous
mkdir previous
mv deploy/prod/bin/yuuka dist/public previous/
tar -xzf "$archive" -C "$HOME/yuuka" --strip-components=1
systemctl --user start yuuka.service
verify_running
[[ "$before" == "$(sha256sum deploy/prod/config.yaml deploy/prod/secret.key)" ]] || fail '設定か鍵が変わりました'

echo '== 前の版へ戻す'
systemctl --user stop yuuka.service
mkdir -p data/after-update
mv data/yuuka.db* data/after-update/
rm -rf deploy/prod/bin/yuuka dist/public
cp -a previous/yuuka deploy/prod/bin/yuuka
cp -a previous/public dist/public
cp "$(find data/before-update -name 'yuuka-*.db' | sort | tail -1)" data/yuuka.db
systemctl --user start yuuka.service
verify_running

echo '== deploy/prod/update.sh で更新する（同じ版の入れ直し）'
# update.sh は対話で進める（端末が要る）ので script で包み、答えを順に渡す:
# 同じ版を入れ直す → 更新時の注意を読んだ → 始める。
unpacked="$(mktemp -d)"
tar -xzf "$archive" -C "$unpacked" --strip-components=1
before="$(sha256sum deploy/prod/config.yaml deploy/prod/secret.key)"
mode="$(stat -c %a "$HOME/yuuka")"
printf 'y\ny\ny\n' | script -qec "$unpacked/deploy/prod/update.sh --root $HOME/yuuka" /dev/null \
  || fail 'update.sh での更新に失敗しました'
verify_running
[[ "$before" == "$(sha256sum deploy/prod/config.yaml deploy/prod/secret.key)" ]] || fail '設定か鍵が変わりました'
[[ -f previous/update.env && -x previous/yuuka ]] || fail 'update.sh が前の版を previous/ に残していません'
[[ "$mode" == "$(stat -c %a "$HOME/yuuka")" ]] || fail "update.sh がインストール先の権限を変えました（$mode → $(stat -c %a "$HOME/yuuka")）"
[[ -z "$(find data -maxdepth 1 -name '.upgrade-check-*')" ]] || fail 'upgrade-check の作業用コピーが残っています'

echo '== deploy/prod/update.sh で戻す'
printf '戻す\n' | script -qec "deploy/prod/update.sh rollback --root $HOME/yuuka" /dev/null \
  || fail 'update.sh での巻き戻しに失敗しました'
verify_running
[[ -n "$(find data/after-update -name yuuka.db)" ]] || fail '戻す前の DB が data/after-update に残っていません'

echo '== 隔離を外さないユニット（Ubuntu 以外の手順）'
sudo sysctl -q kernel.apparmor_restrict_unprivileged_userns=0
rm -r "$units"/yuuka{,-redis,-backup}.service.d
systemctl --user daemon-reload
# ここまでに何度も起動し直しているので、起動の回数の上限（既定 10 秒で 5 回・start-limit-hit）を数え直す。
systemctl --user reset-failed yuuka.service yuuka-redis.service
systemctl --user restart yuuka-redis.service yuuka.service || fail '隔離を外さないユニットで起動できません'
verify_running

echo '✅ 配布物だけで、新規の起動・更新・戻す手順が通りました'
