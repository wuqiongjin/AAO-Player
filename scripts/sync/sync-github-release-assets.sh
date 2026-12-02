#!/usr/bin/env bash
# 从 GitHub Release 下载资产到工作区，供 CNB attachments 插件上传到对应 Release。
#
# 用法：
#   RELEASE_TAG=v1.0.0 \
#   GITHUB_TOKEN=xxx \
#   bash scripts/sync/sync-github-release-assets.sh
#
# GitHub 令牌变量名兼容：GITHUB_TOKEN / GH_TOKEN / GITHUB_PAT / AAO_GITHUB_TOKEN。
# 下载目录固定为 dist/github-release-assets/<tag>/assets，元数据放在同级目录，避免被误传。

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT_DIR"

TOKEN_VAR=""
for name in GITHUB_TOKEN GH_TOKEN GITHUB_PAT AAO_GITHUB_TOKEN; do
  value="${!name:-}"
  if [ -n "$value" ]; then
    TOKEN="$value"
    TOKEN_VAR="$name"
    break
  fi
done
if [ -z "${TOKEN_VAR}" ]; then
  echo "未找到 GitHub 令牌：需要 GITHUB_TOKEN / GH_TOKEN / GITHUB_PAT / AAO_GITHUB_TOKEN 之一" >&2
  exit 1
fi

GH_REPO="${AAO_GITHUB_REPO:-wuqiongjin/AAO-Player}"
TAG="${RELEASE_TAG:-}"
case "$TAG" in
  v*) ;;
  *)
    echo "RELEASE_TAG 必填且必须以 v 开头（例如 v1.0.0），当前值：${TAG:-<空>}" >&2
    exit 2
    ;;
esac

BASE_DIR="${ROOT_DIR}/dist/github-release-assets/${TAG}"
ASSET_DIR="${BASE_DIR}/assets"
META_FILE="${BASE_DIR}/release.json"
ASSET_LIST="${BASE_DIR}/assets.tsv"

rm -rf "$BASE_DIR"
mkdir -p "$ASSET_DIR"

echo "使用密钥变量: ${TOKEN_VAR}（值不输出）"
echo "下载 github.com/${GH_REPO} 的 Release ${TAG} 资产..."

curl --fail --silent --show-error --location --retry 3 \
  -H "Accept: application/vnd.github+json" \
  -H "Authorization: Bearer ${TOKEN}" \
  -H "X-GitHub-Api-Version: 2022-11-28" \
  "https://api.github.com/repos/${GH_REPO}/releases/tags/${TAG}" \
  -o "$META_FILE"

ASSET_COUNT="$(jq '.assets | length' "$META_FILE")"
if [ "$ASSET_COUNT" -eq 0 ]; then
  echo "Release ${TAG} 没有资产，无需同步" >&2
  exit 1
fi

jq -r '.assets[] | [.name, .browser_download_url, (.size | tostring)] | @tsv' "$META_FILE" > "$ASSET_LIST"

while IFS=$'\t' read -r name url expected_size; do
  [ -n "$name" ] || continue
  case "$name" in
    */*)
      echo "非法资产名（含路径分隔符）: $name" >&2
      exit 1
      ;;
  esac

  curl --fail --silent --show-error --location --retry 3 \
    -H "Accept: application/octet-stream" \
    -H "Authorization: Bearer ${TOKEN}" \
    "$url" -o "${ASSET_DIR}/${name}"

  actual_size="$(wc -c < "${ASSET_DIR}/${name}")"
  if [ "$actual_size" -ne "$expected_size" ]; then
    echo "资产大小校验失败: ${name}（期望 ${expected_size}，实际 ${actual_size}）" >&2
    exit 1
  fi
  ls -lh "${ASSET_DIR}/${name}"
done < "$ASSET_LIST"

echo "已下载 ${ASSET_COUNT} 个资产到 ${ASSET_DIR}"
