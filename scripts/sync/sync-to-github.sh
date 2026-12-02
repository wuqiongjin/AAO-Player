#!/usr/bin/env bash
# CNB → GitHub 单向源码同步（供 .cnb.yml 的 push / web_trigger 流水线调用）。
#
# 密钥来自 CNB 密钥仓库 env.yml，经 .cnb.yml 的 `imports` 注入为环境变量。
# 密钥仓库内容无法从本地读取，故兼容四种常见命名，取第一个非空变量：
#   GITHUB_TOKEN / GH_TOKEN / GITHUB_PAT / AAO_GITHUB_TOKEN
#
# 注意：
#   - 密钥仓库 env.yml 需声明 allow_slugs 包含本仓库（AsterPicker/AAO-Player），
#     否则只有该密钥仓库管理员触发的流水线才能引用。
#   - 本脚本只推源码与 tag，不回写 CNB；GitHub 侧 workflow 不 push，故不会成环。
#   - 令牌仅经进程环境变量传给 git 的 credential helper，不写入 .git/config、
#     命令行参数或任何文件。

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
  echo "未找到 GitHub 令牌：env.yml 需提供 GITHUB_TOKEN / GH_TOKEN / GITHUB_PAT / AAO_GITHUB_TOKEN 之一" >&2
  exit 1
fi
echo "使用密钥变量: ${TOKEN_VAR}（值不输出）"

GH_REPO="${AAO_GITHUB_REPO:-wuqiongjin/AAO-Player}"
BRANCH="${CNB_BRANCH:-main}"
GH_URL="https://github.com/${GH_REPO}.git"

# CNB 默认是浅克隆；推送 tags 前必须补全历史，失败要显式报错而不是静默降级。
if [ "$(git rev-parse --is-shallow-repository)" = "true" ]; then
  echo "补全 git 历史（--unshallow）..."
  if ! git fetch --unshallow origin; then
    echo "无法补全 git 历史，拒绝在浅仓库上推送 tags" >&2
    exit 1
  fi
fi
git fetch origin --tags --prune

# 用一次性 credential helper 从环境变量供凭据：不落盘、不进 argv。
# git 只用 helper 的输出填 username/password，令牌本身不出现在命令行。
AAO_SYNC_TOKEN="$TOKEN"
export AAO_SYNC_TOKEN
export GIT_TERMINAL_PROMPT=0
CREDENTIAL_HELPER='!f() { printf "username=x-access-token\npassword=%s\n" "$AAO_SYNC_TOKEN"; }; f'

echo "同步 ${BRANCH} 与 tags → github.com/${GH_REPO}"
git -c "credential.helper=${CREDENTIAL_HELPER}" push "$GH_URL" "HEAD:refs/heads/${BRANCH}"
git -c "credential.helper=${CREDENTIAL_HELPER}" push "$GH_URL" --tags

echo "同步完成"
