#!/usr/bin/env bash
# Build `aao-engine` for Android via `cargo-ndk` and output `.so` libraries
# into `modules/aao-engine-bridge/android/src/main/jniLibs/`.
#
# Usage:
#   scripts/build/build-rust-android.sh [--profile debug|release] [--abis arm64-v8a,x86_64]

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
for _lib in env.sh build-args.sh; do
  if [ -r "${ROOT_DIR}/scripts/lib/${_lib}" ]; then
    # shellcheck disable=SC1090
    . "${ROOT_DIR}/scripts/lib/${_lib}"
  fi
done

PROFILE="debug"
ABIS=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --profile)
      PROFILE="${2:?--profile requires a value (debug|release)}"
      shift 2
      ;;
    --abis)
      ABIS="${2:?--abis requires a comma-separated list}"
      shift 2
      ;;
    -h | --help)
      aao_build_usage "${BASH_SOURCE[0]}"
      exit 0
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

if ! aao_build_apply_profile "$PROFILE"; then
  exit 2
fi
CARGO_FLAGS=("${AAO_CARGO_FLAGS[@]}")
if [ -z "$ABIS" ]; then
  if [ "$PROFILE" = "release" ]; then ABIS="arm64-v8a"; else ABIS="arm64-v8a,x86_64"; fi
fi

if ! command -v cargo-ndk >/dev/null 2>&1; then
  echo "cargo-ndk is not installed. Run: bash scripts/bootstrap.sh --fix" >&2
  exit 1
fi

OUT_DIR="${ROOT_DIR}/modules/aao-engine-bridge/android/src/main/jniLibs"
rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"

IFS=',' read -r -a ABI_LIST <<< "$ABIS"
NDK_ARGS=()
for abi in "${ABI_LIST[@]}"; do
  [ -n "$abi" ] && NDK_ARGS+=(-t "$abi")
done

if [ "${#NDK_ARGS[@]}" -eq 0 ]; then
  echo "No Android ABIs specified." >&2
  exit 2
fi

echo "Building aao-engine for Android (profile=${PROFILE}, abis=${ABIS})..."
(
  cd "${ROOT_DIR}/engine"
  cargo ndk "${NDK_ARGS[@]}" -o "$OUT_DIR" build -p aao-engine "${CARGO_FLAGS[@]}"
)

for abi in "${ABI_LIST[@]}"; do
  [ -z "$abi" ] && continue
  so_path="${OUT_DIR}/${abi}/libaao_engine.so"
  if [ ! -f "$so_path" ]; then
    echo "Expected shared library missing: ${so_path}" >&2
    exit 1
  fi
  ls -lh "$so_path"
done
