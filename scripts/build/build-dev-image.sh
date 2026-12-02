#!/usr/bin/env bash
# Build the CNB dev-env image from versions.env (single source of truth).
#
# Usage:
#   scripts/build/build-dev-image.sh [image-tag]
#
# Defaults to the CNB image path when CNB_DOCKER_REGISTRY / CNB_REPO_SLUG_LOWERCASE
# are set; otherwise requires an explicit tag argument (for local builds).

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT_DIR"

. "${ROOT_DIR}/scripts/lib/env.sh"

: "${AAO_JDK_MAJOR:?versions.env 缺少 AAO_JDK_MAJOR}"
: "${AAO_ANDROID_PLATFORM:?versions.env 缺少 AAO_ANDROID_PLATFORM}"
: "${AAO_ANDROID_BUILD_TOOLS:?versions.env 缺少 AAO_ANDROID_BUILD_TOOLS}"
: "${AAO_ANDROID_NDK_VERSION:?versions.env 缺少 AAO_ANDROID_NDK_VERSION}"
: "${AAO_ANDROID_CMAKE_VERSION:?versions.env 缺少 AAO_ANDROID_CMAKE_VERSION}"
: "${AAO_ANDROID_CMDLINE_TOOLS:?versions.env 缺少 AAO_ANDROID_CMDLINE_TOOLS}"
: "${AAO_CODE_SERVER_VERSION:?versions.env 缺少 AAO_CODE_SERVER_VERSION}"
: "${AAO_NODE_MAJOR:?versions.env 缺少 AAO_NODE_MAJOR}"

IMAGE="${1:-}"
if [ -z "$IMAGE" ] && [ -n "${CNB_DOCKER_REGISTRY:-}" ] && [ -n "${CNB_REPO_SLUG_LOWERCASE:-}" ]; then
  IMAGE="${CNB_DOCKER_REGISTRY}/${CNB_REPO_SLUG_LOWERCASE}/dev-env:latest"
fi
if [ -z "$IMAGE" ]; then
  echo "Usage: scripts/build/build-dev-image.sh <image-tag>" >&2
  echo "   (or set CNB_DOCKER_REGISTRY + CNB_REPO_SLUG_LOWERCASE)" >&2
  exit 2
fi

docker build \
  -f "${ROOT_DIR}/.ide/Dockerfile" \
  --build-arg "NODE_MAJOR=${AAO_NODE_MAJOR}" \
  --build-arg "JDK_MAJOR=${AAO_JDK_MAJOR}" \
  --build-arg "ANDROID_CMDLINE_TOOLS=${AAO_ANDROID_CMDLINE_TOOLS}" \
  --build-arg "ANDROID_PLATFORM=${AAO_ANDROID_PLATFORM}" \
  --build-arg "ANDROID_BUILD_TOOLS=${AAO_ANDROID_BUILD_TOOLS}" \
  --build-arg "ANDROID_NDK_VERSION=${AAO_ANDROID_NDK_VERSION}" \
  --build-arg "ANDROID_CMAKE_VERSION=${AAO_ANDROID_CMAKE_VERSION}" \
  --build-arg "CODE_SERVER_VERSION=${AAO_CODE_SERVER_VERSION}" \
  --build-arg "RUST_TARGETS=${AAO_RUST_TARGETS}" \
  -t "$IMAGE" \
  "${ROOT_DIR}/.ide"

echo "Built dev-env image: $IMAGE"
