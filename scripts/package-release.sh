#!/usr/bin/env bash
# リリースの配布物（実行ファイルと画面の一式）を作る。ビルドはしない（.github/workflows/release.yml が先に行う）。
#
#   scripts/package-release.sh <出力先>   → <出力先>/yuuka-<版>-linux-x86_64.tar.gz と .sha256
#
# 中の配置はチェックアウトと同じにする。ユニットの例・run-yuuka.sh・手順書のパスをそのまま使えるようにするため。
# 利用者が作るファイル（config.yaml・secret.key・data/）は含めない。更新のときに上書き展開しても消えない。
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
[[ $# == 1 ]] || { echo 'Usage: scripts/package-release.sh <output-dir>' >&2; exit 2; }
mkdir -p "$1"
out="$(cd "$1" && pwd)"
cd "$ROOT"

version="$(node scripts/release.mjs check)"
name="yuuka-$version-linux-x86_64"
binary="${CARGO_TARGET_DIR:-target}/release/yuuka"
for path in "$binary" dist/public/index.html dist/public/pwa/index.html; do
  [[ -f "$path" ]] || { echo "ビルド結果がありません: $path" >&2; exit 1; }
done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
stage="$work/$name"
mkdir -p "$stage/deploy/prod/bin" "$stage/dist"
install -m 755 "$binary" "$stage/deploy/prod/bin/yuuka"
cp -R dist/public "$stage/dist/public"
# 手順書と設定の雛形。開発用（yuuka-dev）と、ソースが要る音声生成サーバー（yuuka-tts）のユニットは入れない。
cp --parents -t "$stage" \
  README.md CHANGELOG.md LICENSE .env.example example.yaml docs/guide/*.md deploy/README.md \
  deploy/prod/run-yuuka.sh deploy/prod/update.sh deploy/prod/redis.conf deploy/prod/config.yaml.example \
  deploy/systemd/yuuka{,-redis,-backup}.service.example deploy/systemd/yuuka-backup.timer.example \
  deploy/systemd/no-userns.conf.example
node scripts/third-party-licenses.mjs > "$stage/THIRD-PARTY-LICENSES.txt"

tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner \
  --mtime="@$(git log -1 --format=%ct)" -czf "$out/$name.tar.gz" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "$out/$name.tar.gz"
