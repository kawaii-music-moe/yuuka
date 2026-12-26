#!/usr/bin/env bash
# CI の validate ジョブで、変更ファイルに関係する検証だけを選ぶ。
#
#   scripts/ci-scope.sh detect            GitHub Actions の実行内容から判定する
#   scripts/ci-scope.sh classify < list   NUL 区切りのパス一覧から判定する（テスト用）
#
# 出力は `<検証名>=true|false`。省略するのは「関係ない」と言い切れるときだけで、
# 分類に無いパス・差分を取れない場合・develop への PR 以外は、すべて実行する。
set -euo pipefail

scopes=(rust deny schema frontend lint pwa dev)
declare -A run

set_all() {
  local scope
  for scope in "${scopes[@]}"; do run[$scope]=$1; done
}

print_scopes() {
  local scope
  for scope in "${scopes[@]}"; do printf '%s=%s\n' "$scope" "${run[$scope]}"; done
}

need() {
  local scope
  for scope in "$@"; do run[$scope]=true; done
}

classify_path() {
  local path=$1

  # Biome はリポジトリ全体を見るので、置き場所によらず拡張子で決める。
  case "$path" in
    *.js|*.mjs|*.cjs|*.jsx|*.ts|*.mts|*.cts|*.tsx|*.json|*.jsonc|*.css|*.html|*.vue|*.svelte|*.astro|*.graphql|*.gql|*.grit)
      need lint ;;
    .gitignore|*/.gitignore)
      need lint ;; # Biome は .gitignore を対象の除外に使う
  esac

  case "$path" in
    # ルートのワークスペースの依存と、そのポリシー。
    Cargo.toml|Cargo.lock|crates/*/Cargo.toml|xtask/Cargo.toml)
      need rust deny ;;
    deny.toml)
      need deny ;;
    crates/yuuka-db/*)
      need rust schema ;;
    # マイグレーションの置き場所が変わっても見落とさない。
    *.sql)
      need rust schema ;;
    # PWA のテスト（routes.test.ts）が、このファイルの画面の一覧を読む。
    crates/yuuka-web/src/static_files.rs)
      need rust pwa ;;
    crates/*|xtask/*|clients/desktop/*)
      need rust ;;
    clients/pwa/*)
      need pwa ;;
    frontend/*)
      need frontend ;;
    # CI に検証が無いもの。
    clients/android/*|docs/*|LICENSE) ;;
    # ルートと各ディレクトリの説明書き。
    *.md) ;;
    *)
      set_all true ;;
  esac
}

classify() {
  local path count=0
  set_all false
  while IFS= read -r -d '' path; do
    classify_path "$path"
    count=$((count + 1))
  done
  # 変更が一つも無いのは判定の失敗とみなす。
  if (( count == 0 )); then set_all true; fi
  print_scopes
}

run_everything() {
  echo "すべての検証を実行します: $1" >&2
  set_all true
  print_scopes
}

detect() {
  if [[ "${GITHUB_EVENT_NAME:-}" != pull_request || "${GITHUB_BASE_REF:-}" != develop ]]; then
    run_everything 'develop への PR ではない'
    return
  fi
  # PR の仮マージコミットは、第1親がベースブランチ、第2親が PR の先端。
  if ! git rev-parse -q --verify 'HEAD^2^{commit}' > /dev/null; then
    run_everything 'PR の仮マージコミットではない'
    return
  fi
  local list
  list=$(mktemp)
  # --no-renames で移動元も一覧に含める。-z は日本語のファイル名を崩さないため。
  if ! git diff --name-only --no-renames -z 'HEAD^1' HEAD > "$list"; then
    rm -f "$list"
    run_everything '差分を取得できない'
    return
  fi
  classify < "$list"
  rm -f "$list"
}

case "${1:-}" in
  detect) detect ;;
  classify) classify ;;
  *)
    echo 'Usage: scripts/ci-scope.sh detect|classify' >&2
    exit 2 ;;
esac
