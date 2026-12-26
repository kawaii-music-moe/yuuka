#!/usr/bin/env bash
# Android アプリ（APK）を作ってよいか: サーバーの FCM の設定（docs/guide/android_fcm.md）がそろっているか確かめる。
#
#   scripts/check-fcm-config.sh [config.yaml]   # 既定はリポジトリ直下の config.yaml
#
# Android アプリは FCM で起こされて通知・コマンドを受け取るので、FCM を使えないサーバー向けに作っても使えない。
# サーバーと同じく config.yaml の値を優先し、無ければ環境変数を見る。サービスアカウント鍵の相対パスは
# サーバーの作業ディレクトリ（リポジトリ直下）から解決する。
# そろっていれば 0、足りなければ足りないものを標準エラーに出して 1 を返す。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CONFIG="${1:-$ROOT/config.yaml}"

# config.yaml の `KEY: "value"`（コメントアウトされた行は読まない）。無ければ環境変数。
setting() {
  local key="$1" value=""
  if [ -f "$CONFIG" ]; then
    value="$(sed -nE "s/^${key}:[[:space:]]*\"?([^\"#]*)\"?.*/\1/p" "$CONFIG" | head -1 | sed -E 's/[[:space:]]+$//')"
  fi
  if [ -z "$value" ]; then
    value="${!key:-}"
  fi
  printf '%s' "$value"
}

missing=()
for key in FCM_SERVICE_ACCOUNT_FILE FCM_ANDROID_APP_ID FCM_API_KEY FCM_SENDER_ID; do
  [ -n "$(setting "$key")" ] || missing+=("$key")
done

file="$(setting FCM_SERVICE_ACCOUNT_FILE)"
if [ -n "$file" ]; then
  case "$file" in
    /*) ;;
    *) file="$ROOT/$file" ;;
  esac
  [ -f "$file" ] || missing+=("FCM_SERVICE_ACCOUNT_FILE のファイル（$file）")
fi

if [ "${#missing[@]}" -gt 0 ]; then
  printf 'FCM の設定が足りません（%s）: %s\n' "$CONFIG" "${missing[*]}" >&2
  exit 1
fi
