#!/usr/bin/env bash
# Shared toolchain PATH / ENV fallback for non-login shells (e.g. Remote-SSH before image rebuild).
# Safe to source multiple times (idempotent).

_AAO_ENV_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
if [ -r "${_AAO_ENV_ROOT}/versions.env" ]; then
  # shellcheck disable=SC1091
  . "${_AAO_ENV_ROOT}/versions.env"
fi
unset _AAO_ENV_ROOT

_aao_prepend_path() {
  local dir="$1"
  [ -d "$dir" ] || return 0
  case ":${PATH}:" in
    *":${dir}:"*) ;;
    *) export PATH="${dir}:${PATH}" ;;
  esac
}

if [ -z "${CARGO_HOME:-}" ] && [ -d "${HOME:-/root}/.cargo" ]; then
  export CARGO_HOME="${HOME:-/root}/.cargo"
fi
if [ -z "${RUSTUP_HOME:-}" ] && [ -d "/usr/local/rustup" ]; then
  export RUSTUP_HOME="/usr/local/rustup"
fi
_aao_prepend_path "${CARGO_HOME:-${HOME:-/root}/.cargo}/bin"

if [ -z "${JAVA_HOME:-}" ] && [ -n "${AAO_JDK_MAJOR:-}" ]; then
  for _jdk in "/usr/lib/jvm/java-${AAO_JDK_MAJOR}-openjdk-amd64" "/usr/lib/jvm/java-${AAO_JDK_MAJOR}-openjdk-arm64"; do
    if [ -x "${_jdk}/bin/java" ]; then
      export JAVA_HOME="${_jdk}"
      break
    fi
  done
  unset _jdk
fi
if [ -n "${JAVA_HOME:-}" ]; then
  _aao_prepend_path "${JAVA_HOME}/bin"
fi

if [ -z "${ANDROID_HOME:-}" ]; then
  if [ -n "${ANDROID_SDK_ROOT:-}" ] && [ -d "${ANDROID_SDK_ROOT}" ]; then
    export ANDROID_HOME="${ANDROID_SDK_ROOT}"
  else
    for _sdk in "/opt/android-sdk" "${HOME:-/root}/Android/Sdk" "${HOME:-/root}/Library/Android/sdk"; do
      if [ -d "${_sdk}" ]; then
        export ANDROID_HOME="${_sdk}"
        break
      fi
    done
    unset _sdk
  fi
fi
if [ -n "${ANDROID_HOME:-}" ]; then
  export ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME}}"
  _aao_prepend_path "${ANDROID_HOME}/platform-tools"
  _aao_prepend_path "${ANDROID_HOME}/cmdline-tools/latest/bin"
  if [ -z "${ANDROID_NDK_HOME:-}" ] && [ -n "${AAO_ANDROID_NDK_VERSION:-}" ] && [ -d "${ANDROID_HOME}/ndk/${AAO_ANDROID_NDK_VERSION}" ]; then
    export ANDROID_NDK_HOME="${ANDROID_HOME}/ndk/${AAO_ANDROID_NDK_VERSION}"
  fi
fi

# Rust targets 的唯一来源是 rust-toolchain.toml；此处解析出来供 bootstrap /
# Dockerfile 构建脚本消费，避免在 shell、Dockerfile、PowerShell 三处写死。
_aao_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
if [ -z "${AAO_RUST_TARGETS:-}" ] && [ -r "${_aao_root}/rust-toolchain.toml" ]; then
  # 用 tr 把换行换成空格后按单行解析，多行数组与 targets = ["a", "b"] 内联写法都能处理，
  # 与 bootstrap.ps1 的正则行为保持一致。
  _aao_toolchain_flat="$(tr '\n' ' ' < "${_aao_root}/rust-toolchain.toml")"
  if _aao_targets_line="$(printf '%s' "$_aao_toolchain_flat" | sed -n 's/.*targets[[:space:]]*=[[:space:]]*\[\([^]]*\)\].*/\1/p')" && [ -n "$_aao_targets_line" ]; then
    AAO_RUST_TARGETS="$(printf '%s' "$_aao_targets_line" | tr ',' ' ' | tr -d '"' | xargs)"
  fi
  unset _aao_toolchain_flat _aao_targets_line
  if [ -z "${AAO_RUST_TARGETS:-}" ]; then
    echo "rust-toolchain.toml 的 targets 解析为空，请检查格式" >&2
    return 1 2>/dev/null || exit 1
  fi
  export AAO_RUST_TARGETS
fi
unset _aao_root
