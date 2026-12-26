#!/usr/bin/env bash
# Regression tests run no compiler and never take the production build lock.
set -euo pipefail
repo=$(git rev-parse --show-toplevel)
fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
sed "s@/tmp/yuuka-codex-build.lock@$fixture/build.lock@g" \
  "$repo/scripts/run-build.sh" > "$fixture/runner.sh"
git init -q --initial-branch=develop "$fixture/repo"
cd "$fixture/repo"
git -c user.name=Test -c user.email=test@example.invalid commit -qm fixture --allow-empty
sha=$(git rev-parse HEAD)
# Never inherit the surrounding Actions environment for the local scenarios.
unset GITHUB_ACTIONS RUNNER_ENVIRONMENT GITHUB_EVENT_NAME GITHUB_REF GITHUB_SHA
count=0
expect() {
  local expected=$1 actual=0
  shift
  "$@" > "$fixture/output" 2>&1 || actual=$?
  if [[ "$actual" != "$expected" ]]; then
    echo "Expected exit $expected, got $actual: $*" >&2
    cat "$fixture/output" >&2
    exit 1
  fi
  count=$((count + 1))
}
run() { bash "$fixture/runner.sh" "$@"; }
expect 0 run true
# The child shell must observe the environment exported by the runner.
# shellcheck disable=SC2016
expect 0 run bash -c 'test "$CARGO_BUILD_JOBS" = 1'
expect 7 run bash -c 'exit 7'
expect 2 run true --jobs 2
expect 2 run true -j2
expect 2 run true CARGO_BUILD_JOBS=2
expect 2 run
# flock holds an isolated lock around the attempted nested runner invocation.
expect 2 flock -n "$fixture/build.lock" bash "$fixture/runner.sh" true
git switch -qc feature/fixture
expect 2 run true
git checkout -q --detach
expect 2 run true
hosted() {
  env GITHUB_ACTIONS=true RUNNER_ENVIRONMENT=github-hosted \
    GITHUB_EVENT_NAME=pull_request GITHUB_REF=refs/pull/123/merge \
    GITHUB_SHA="$sha" "$@"
}
expect 0 hosted bash "$fixture/runner.sh" true
expect 2 hosted env RUNNER_ENVIRONMENT=self-hosted bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_ACTIONS=false bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_SHA=wrong bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_SHA= bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_REF=refs/pull/123/head bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=pull_request_target bash "$fixture/runner.sh" true
expect 0 hosted env GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/develop bash "$fixture/runner.sh" true
expect 0 hosted env GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/main bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=push GITHUB_REF=refs/heads/feature bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=workflow_dispatch bash "$fixture/runner.sh" true
# リリース（release.yml）は β で始まるタグの push だけで動く。
expect 0 hosted env GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/β2.1.0 bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/v2.1.0 bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/β2.1.0 GITHUB_SHA=wrong bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/β2.1.0 RUNNER_ENVIRONMENT=self-hosted bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF=refs/tags/β2.1.0 bash "$fixture/runner.sh" true
expect 2 hosted env GITHUB_EVENT_NAME=release GITHUB_REF=refs/tags/β2.1.0 bash "$fixture/runner.sh" true
# Exercise the exact inline gate used by Actions, rather than a duplicated copy.
awk '/^  pr-gate:/ { gate=1 } gate && /^        run: \|/ { body=1; next } body { sub(/^          /, ""); print }' \
  "$repo/.github/workflows/ci.yml" > "$fixture/gate.sh"
test -s "$fixture/gate.sh"
expect 0 env VALIDATION_RESULT=success bash -e "$fixture/gate.sh"
for result in failure cancelled skipped '' unknown neutral; do
  expect 1 env VALIDATION_RESULT="$result" bash -e "$fixture/gate.sh"
done
# CI が変更ファイルから選ぶ検証。
scope="$repo/scripts/ci-scope.sh"
selected() { sed -n 's/=true$//p' | paste -sd' '; }
expect_text() {
  if [[ "$2" != "$1" ]]; then
    echo "Expected [$1], got [$2]: $3" >&2
    exit 1
  fi
  count=$((count + 1))
}
expect_scopes() {
  local expected=$1
  shift
  expect_text "$expected" "$(printf '%s\0' "$@" | bash "$scope" classify | selected)" "$*"
}
expect_detect() {
  local expected=$1
  shift
  expect_text "$expected" "$(env "$@" bash "$scope" detect 2> /dev/null | selected)" "$*"
}
all='rust deny schema frontend lint pwa dev'
expect_scopes '' clients/android/wear/src/main/A.kt docs/guide/a.md README.md
expect_scopes 'rust' crates/yuuka-web/src/lib.rs
expect_scopes 'rust pwa' crates/yuuka-web/src/static_files.rs
expect_scopes 'rust' clients/desktop/Cargo.lock
expect_scopes 'rust lint' crates/yuuka-mcp/src/sandbox.html
expect_scopes 'rust schema' crates/yuuka-db/migrations/V99__a.sql
expect_scopes 'rust deny' Cargo.lock
expect_scopes 'rust deny' crates/yuuka-web/Cargo.toml
expect_scopes 'deny' deny.toml
expect_scopes 'lint' docs/design/settings-inventory.json
expect_scopes 'lint' clients/android/a.json
expect_scopes 'lint pwa' clients/pwa/src/App.vue
expect_scopes 'frontend lint' frontend/src/App.svelte
expect_scopes 'rust frontend lint' docs/a.md crates/yuuka-web/src/lib.rs frontend/src/a.ts
expect_scopes "$all" clients/android/A.kt 'docs/日本語 名.md' unknown/file
for path in .github/workflows/ci.yml scripts/ci-scope.sh package.json pnpm-lock.yaml biome.json rust-toolchain.toml; do
  expect_scopes "$all" "$path"
done
# 一覧が空なら、判定の失敗とみなして全部実行する。
expect_text "$all" "$(bash "$scope" classify < /dev/null | selected)" 'empty list'
# 仮マージコミットからの判定。ベース側だけの変更は数えず、移動は移動元も数える。
fixture_git() { git -c user.name=Test -c user.email=test@example.invalid "$@"; }
git checkout -q -b scope-base
mkdir -p docs crates/a
echo moved > crates/a/moved.rs
git add .
fixture_git commit -qm base
git checkout -q -b scope-head
git mv crates/a/moved.rs docs/moved.md
fixture_git commit -qm move
git checkout -q scope-base
echo newer > unclassified-on-base
git add .
fixture_git commit -qm 'base moved on'
fixture_git merge -q --no-ff -m merge scope-head
expect_detect 'rust' GITHUB_EVENT_NAME=pull_request GITHUB_BASE_REF=develop
expect_detect "$all" GITHUB_EVENT_NAME=pull_request GITHUB_BASE_REF=main
expect_detect "$all" GITHUB_EVENT_NAME=push GITHUB_BASE_REF=
git checkout -q scope-head
expect_detect "$all" GITHUB_EVENT_NAME=pull_request GITHUB_BASE_REF=develop
# workflow が参照する名前の書き間違いを防ぐ。
expect_text "$(tr ' ' '\n' <<< "$all" | sort | paste -sd' ')" \
  "$(grep -oE 'steps\.scope\.outputs\.[a-z_]+' "$repo/.github/workflows/ci.yml" | sed 's/.*\.//' | sort -u | paste -sd' ')" \
  'scopes used in ci.yml'
printf '%s regression scenarios passed\n' "$count"
