#!/usr/bin/env bash
# AAO Player 开发环境引导（幂等）
#
# 同一份逻辑服务三种环境：
#   - CNB 云原生开发：.cnb.yml 启动时执行 --check / --deps
#   - GitHub Actions：iOS 打包前执行 --deps --no-android --no-rust
#   - 本地 Linux / macOS / Windows Git Bash：--check 或 --fix
#
# 用法：
#   scripts/bootstrap.sh --check              仅检查，缺项时退出码 1
#   scripts/bootstrap.sh --fix                补齐缺失的工具链
#   scripts/bootstrap.sh --deps               安装 JS 依赖（package.json 存在时）
#   scripts/bootstrap.sh --check --no-android 跳过 Android 工具链（iOS / 纯 JS 场景）
#
# 注意：版本常量唯一来源为仓库根 versions.env（Node/Rust targets 分别以 .nvmrc /
# rust-toolchain.toml 为准）；.ide/Dockerfile 的 ARG 与 .cnb.yml 均从该文件读取。

set -uo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR" || exit 1

if [ -r "${ROOT_DIR}/scripts/lib/env.sh" ]; then
  # shellcheck disable=SC1091
  . "${ROOT_DIR}/scripts/lib/env.sh"
fi

: "${AAO_ANDROID_PLATFORM:?versions.env 缺少 AAO_ANDROID_PLATFORM}"
: "${AAO_ANDROID_BUILD_TOOLS:?versions.env 缺少 AAO_ANDROID_BUILD_TOOLS}"
: "${AAO_ANDROID_NDK_VERSION:?versions.env 缺少 AAO_ANDROID_NDK_VERSION}"
: "${AAO_ANDROID_CMAKE_VERSION:?versions.env 缺少 AAO_ANDROID_CMAKE_VERSION}"
: "${AAO_NODE_MAJOR:?versions.env 缺少 AAO_NODE_MAJOR}"
ANDROID_PLATFORM="${AAO_ANDROID_PLATFORM}"
ANDROID_BUILD_TOOLS="${AAO_ANDROID_BUILD_TOOLS}"
ANDROID_NDK_VERSION="${AAO_ANDROID_NDK_VERSION}"
ANDROID_CMAKE_VERSION="${AAO_ANDROID_CMAKE_VERSION}"
NODE_MAJOR="${AAO_NODE_MAJOR}"
: "${AAO_RUST_TARGETS:?rust-toolchain.toml 缺少 targets，或 scripts/lib/env.sh 解析失败}"
read -r -a RUST_TARGETS <<< "$AAO_RUST_TARGETS"

MODE="check"
WITH_ANDROID=1
WITH_RUST=1
WITH_NODE=1
WITH_DEPS=0

info() { printf '  - %s\n' "$*"; }
ok()   { printf '  [ok]   %s\n' "$*"; }
warn() { printf '  [warn] %s\n' "$*"; }
fail() { printf '  [fail] %s\n' "$*"; }

usage() {
  sed -n '2,15p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

ver_ge() {
  local i x y
  local -a a b
  IFS=. read -r -a a <<< "$1"
  IFS=. read -r -a b <<< "$2"
  for ((i = 0; i < ${#b[@]}; i++)); do
    x="${a[i]:-0}"
    y="${b[i]:-0}"
    x="${x%%[!0-9]*}"
    y="${y%%[!0-9]*}"
    [ -z "$x" ] && x=0
    [ -z "$y" ] && y=0
    if ((10#$x > 10#$y)); then return 0; fi
    if ((10#$x < 10#$y)); then return 1; fi
  done
  return 0
}

check_node() {
  if ! command -v node >/dev/null 2>&1; then
    fail "Node.js 未安装（需要 ${NODE_MAJOR} LTS）"
    return 1
  fi

  local version major
  version="$(node --version 2>/dev/null | sed 's/^v//')"
  major="${version%%.*}"

  : "${AAO_NODE_MIN_22:?versions.env 缺少 AAO_NODE_MIN_22}"
  : "${AAO_NODE_MIN_24:?versions.env 缺少 AAO_NODE_MIN_24}"
  : "${AAO_NODE_MIN_26:?versions.env 缺少 AAO_NODE_MIN_26}"
  if [ "$major" = "22" ] && ver_ge "$version" "$AAO_NODE_MIN_22"; then
    ok "Node.js v${version}"
    return 0
  fi
  if [ "$major" = "24" ] && ver_ge "$version" "$AAO_NODE_MIN_24"; then
    ok "Node.js v${version}"
    return 0
  fi
  if [ "$major" = "26" ] && ver_ge "$version" "$AAO_NODE_MIN_26"; then
    ok "Node.js v${version}"
    return 0
  fi

  if [ "$major" = "25" ]; then
    fail "Node.js v${version} 是奇数版本，Expo SDK 58 不支持；请切到 24 LTS"
  else
    fail "Node.js v${version} 不满足 Expo SDK 58（^${AAO_NODE_MIN_22} || ^${AAO_NODE_MIN_24} || >=${AAO_NODE_MIN_26%%.0.0}）"
  fi
  return 1
}

fix_node() {
  if command -v nvm >/dev/null 2>&1; then
    info "通过 nvm 安装并切换到 Node ${NODE_MAJOR}"
    nvm install "$NODE_MAJOR" && nvm use "$NODE_MAJOR"
    return $?
  fi
  if [ -s "${NVM_DIR:-$HOME/.nvm}/nvm.sh" ]; then
    # shellcheck disable=SC1091
    . "${NVM_DIR:-$HOME/.nvm}/nvm.sh"
    info "通过 nvm 安装并切换到 Node ${NODE_MAJOR}"
    nvm install "$NODE_MAJOR" && nvm use "$NODE_MAJOR"
    return $?
  fi
  warn "未找到 nvm：请安装 Node ${NODE_MAJOR} LTS（https://nodejs.org）后重跑"
  return 1
}

check_jdk() {
  local java_bin=""
  if [ -n "${JAVA_HOME:-}" ] && [ -x "${JAVA_HOME}/bin/java" ]; then
    java_bin="${JAVA_HOME}/bin/java"
  elif command -v java >/dev/null 2>&1; then
    java_bin="$(command -v java)"
  fi

  if [ -z "$java_bin" ]; then
    fail "未找到 JDK（需要 17+）"
    return 1
  fi

  local major
  major="$("$java_bin" -version 2>&1 | sed -n 's/.*version "\([0-9][0-9]*\)[."].*/\1/p' | head -n1)"
  if [ -z "$major" ] || [ "$major" -lt 17 ] 2>/dev/null; then
    fail "JDK 版本为 ${major:-未知}，需要 17+"
    return 1
  fi
  ok "JDK ${major}（${java_bin}）"
  return 0
}

fix_jdk() {
  : "${AAO_JDK_MAJOR:?versions.env 缺少 AAO_JDK_MAJOR}"
  local pkg="openjdk-${AAO_JDK_MAJOR}-jdk-headless"
  local jvm_dir="/usr/lib/jvm/java-${AAO_JDK_MAJOR}-openjdk-amd64"
  if [ "$(uname -s)" = "Linux" ] && [ "$(id -u)" = "0" ] && command -v apt-get >/dev/null 2>&1; then
    info "apt-get install ${pkg}"
    apt-get update && apt-get install -y --no-install-recommends "$pkg" || return 1
    if [ -d "$jvm_dir" ]; then
      export JAVA_HOME="$jvm_dir"
    fi
    return 0
  fi
  warn "请安装 JDK ${AAO_JDK_MAJOR}：Windows 用 winget install EclipseAdoptium.Temurin.${AAO_JDK_MAJOR}.JDK；macOS 用 brew install --cask temurin@${AAO_JDK_MAJOR}"
  return 1
}

check_rust() {
  if ! command -v cargo >/dev/null 2>&1; then
    fail "Rust 未安装（需要 stable + Android targets）"
    return 1
  fi
  ok "$(cargo --version)"

  local status=0 target installed
  if command -v rustup >/dev/null 2>&1; then
    installed="$(rustup target list --installed 2>/dev/null)"
    for target in "${RUST_TARGETS[@]}"; do
      if ! printf '%s\n' "$installed" | grep -qx "$target"; then
        fail "缺少 Rust target: ${target}"
        status=1
      fi
    done
  else
    warn "rustup 未找到，跳过 Android target 校验"
  fi

  if ! command -v cargo-ndk >/dev/null 2>&1; then
    fail "cargo-ndk 未安装"
    status=1
  else
    ok "cargo-ndk $(cargo ndk --version 2>/dev/null | head -n1 | awk '{print $NF}')"
  fi
  return $status
}

install_rustup() {
  case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*)
      warn "Git Bash 下请改用 scripts/bootstrap.ps1 -Fix 安装 Rust"
      return 1
      ;;
  esac
  if ! command -v curl >/dev/null 2>&1; then
    warn "缺少 curl，无法自动安装 rustup"
    return 1
  fi
  info "安装 rustup（profile=minimal, toolchain=stable）"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain stable --no-modify-path || return 1
  export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
  return 0
}

fix_rust() {
  if ! command -v cargo >/dev/null 2>&1; then
    install_rustup || return 1
  fi
  if command -v rustup >/dev/null 2>&1; then
    info "安装 Rust Android targets"
    rustup target add "${RUST_TARGETS[@]}" || return 1
  fi
  if ! command -v cargo-ndk >/dev/null 2>&1; then
    info "安装 cargo-ndk"
    cargo install cargo-ndk --locked || return 1
  fi
  return 0
}

resolve_android_sdk() {
  local sdk="${ANDROID_HOME:-}"
  if [ -z "$sdk" ]; then sdk="${ANDROID_SDK_ROOT:-}"; fi
  if [ -z "$sdk" ]; then
    local candidate
    for candidate in "$HOME/Android/Sdk" "$HOME/Library/Android/sdk" "/opt/android-sdk"; do
      if [ -d "$candidate" ]; then sdk="$candidate"; break; fi
    done
  fi
  if [ -n "$sdk" ] && command -v cygpath >/dev/null 2>&1; then
    sdk="$(cygpath -u "$sdk")"
  fi
  printf '%s' "$sdk"
}

resolve_sdkmanager() {
  local sdk="$1" candidate
  if command -v sdkmanager >/dev/null 2>&1; then
    command -v sdkmanager
    return 0
  fi
  for candidate in \
    "$sdk/cmdline-tools/latest/bin/sdkmanager" \
    "$sdk/cmdline-tools/latest/bin/sdkmanager.bat" \
    "$sdk/tools/bin/sdkmanager"; do
    if [ -x "$candidate" ]; then
      printf '%s' "$candidate"
      return 0
    fi
  done
  return 1
}

check_android() {
  local sdk sdkmanager status=0
  sdk="$(resolve_android_sdk)"
  if [ -z "$sdk" ] || [ ! -d "$sdk" ]; then
    fail "未找到 Android SDK（设置 ANDROID_HOME 或 ANDROID_SDK_ROOT）"
    return 1
  fi
  ok "Android SDK ${sdk}"

  sdkmanager="$(resolve_sdkmanager "$sdk")" || true
  if [ -z "$sdkmanager" ]; then
    fail "未找到 sdkmanager（需要 Android cmdline-tools）"
    status=1
  fi

  local adb_bin="$sdk/platform-tools/adb"
  if [ -x "${adb_bin}.exe" ]; then adb_bin="${adb_bin}.exe"; fi
  if [ -x "$adb_bin" ]; then
    ok "adb $("$adb_bin" version 2>/dev/null | head -n1 | awk '{print $NF}')"
  else
    fail "缺少 platform-tools（adb）"
    status=1
  fi

  local pkg dir platform_alt
  platform_alt="${ANDROID_PLATFORM%.*}"
  for pkg in "build-tools/${ANDROID_BUILD_TOOLS}" "ndk/${ANDROID_NDK_VERSION}" "cmake/${ANDROID_CMAKE_VERSION}"; do
    dir="$sdk/$pkg"
    if [ -d "$dir" ]; then
      ok "SDK ${pkg}"
    else
      fail "缺少 SDK ${pkg}"
      status=1
    fi
  done

  # API 37 的包名带次版本号（android-37.0），同时兼容不带次版本号的目录
  if [ -d "$sdk/platforms/${ANDROID_PLATFORM}" ] || [ -d "$sdk/platforms/${platform_alt}" ]; then
    ok "SDK platforms/${ANDROID_PLATFORM}"
  else
    fail "缺少 SDK platforms/${ANDROID_PLATFORM}"
    status=1
  fi
  return $status
}

fix_android() {
  local sdk sdkmanager
  sdk="$(resolve_android_sdk)"
  sdkmanager="$(resolve_sdkmanager "$sdk")" || true
  if [ -z "$sdkmanager" ]; then
    warn "未找到 sdkmanager，无法自动安装 SDK；请先装 Android cmdline-tools"
    return 1
  fi

  info "接受 Android SDK licenses"
  yes | "$sdkmanager" --licenses >/dev/null 2>&1 || true

  info "安装 Android SDK 组件"
  "$sdkmanager" --install \
    "platform-tools" \
    "platforms;${ANDROID_PLATFORM}" \
    "build-tools;${ANDROID_BUILD_TOOLS}" \
    "ndk;${ANDROID_NDK_VERSION}" \
    "cmake;${ANDROID_CMAKE_VERSION}"
}

install_deps() {
  if [ ! -f package.json ]; then
    info "package.json 尚未创建，跳过 JS 依赖安装"
    return 0
  fi
  if [ -f package-lock.json ]; then
    info "npm ci"
    npm ci
  else
    info "npm install"
    npm install
  fi
}

for arg in "$@"; do
  case "$arg" in
    --check) MODE="check" ;;
    --fix) MODE="fix" ;;
    --deps) WITH_DEPS=1 ;;
    --no-android) WITH_ANDROID=0 ;;
    --no-rust) WITH_RUST=0 ;;
    --no-node) WITH_NODE=0 ;;
    -h | --help) usage; exit 0 ;;
    *)
      echo "未知参数: $arg" >&2
      usage >&2
      exit 2
      ;;
  esac
done

echo "AAO Player 开发环境$([ "$MODE" = "fix" ] && echo "修复" || echo "自检")"
echo "----------------------------------------"

node_ok=1
rust_ok=1
android_ok=1
jdk_ok=1

[ "$WITH_NODE" = 1 ] && { check_node || node_ok=0; }
[ "$WITH_RUST" = 1 ] && { check_rust || rust_ok=0; }
if [ "$WITH_ANDROID" = 1 ]; then
  check_jdk || jdk_ok=0
  check_android || android_ok=0
fi

if [ "$MODE" = "fix" ]; then
  [ "$WITH_NODE" = 1 ] && [ "$node_ok" = 0 ] && { fix_node; node_ok=1; check_node || node_ok=0; }
  [ "$WITH_RUST" = 1 ] && [ "$rust_ok" = 0 ] && { fix_rust; rust_ok=1; check_rust || rust_ok=0; }
  if [ "$WITH_ANDROID" = 1 ] && [ "$jdk_ok" = 0 ]; then
    fix_jdk; jdk_ok=1; check_jdk || jdk_ok=0
  fi
  if [ "$WITH_ANDROID" = 1 ] && [ "$android_ok" = 0 ]; then
    fix_android; android_ok=1; check_android || android_ok=0
  fi
fi

if [ "$WITH_DEPS" = 1 ]; then
  install_deps || exit 1
fi

echo "----------------------------------------"
if [ "$node_ok" = 0 ] || [ "$rust_ok" = 0 ] || [ "$android_ok" = 0 ] || [ "$jdk_ok" = 0 ]; then
  echo "环境不完整。本机执行：bash scripts/bootstrap.sh --fix"
  exit 1
fi
echo "环境就绪。"
