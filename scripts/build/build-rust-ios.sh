#!/usr/bin/env bash
# Build `aao-engine` static libraries for iOS and package them into
# `modules/aao-engine-bridge/ios/Frameworks/AaoEngine.xcframework`.
#
# Usage:
#   scripts/build/build-rust-ios.sh [--profile debug|release] [--device-only]

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
for _lib in env.sh build-args.sh; do
  if [ -r "${ROOT_DIR}/scripts/lib/${_lib}" ]; then
    # shellcheck disable=SC1090
    . "${ROOT_DIR}/scripts/lib/${_lib}"
  fi
done

PROFILE="release"
DEVICE_ONLY=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --profile)
      PROFILE="${2:?--profile requires a value (debug|release)}"
      shift 2
      ;;
    --device-only)
      DEVICE_ONLY=1
      shift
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

if [ "$(uname -s)" != "Darwin" ]; then
  echo "scripts/build/build-rust-ios.sh must be run on macOS (requires xcodebuild)." >&2
  exit 1
fi

if ! aao_build_apply_profile "$PROFILE"; then
  exit 2
fi
CARGO_FLAGS=("${AAO_CARGO_FLAGS[@]}")
TARGET_PROFILE_DIR="$AAO_PROFILE_DIR"

TARGETS=(aarch64-apple-ios)
if [ "$DEVICE_ONLY" -eq 0 ]; then
  TARGETS+=(aarch64-apple-ios-sim)
fi

HEADERS_DIR="${ROOT_DIR}/engine/aao-engine/include"
OUT_DIR="${ROOT_DIR}/modules/aao-engine-bridge/ios/Frameworks"
XCFRAMEWORK_PATH="${OUT_DIR}/AaoEngine.xcframework"

XC_ARGS=()
for target in "${TARGETS[@]}"; do
  echo "Building aao-engine for ${target} (profile=${PROFILE})..."
  (
    cd "${ROOT_DIR}/engine"
    cargo build -p aao-engine --target "$target" "${CARGO_FLAGS[@]}"
  )
  lib_path="${ROOT_DIR}/engine/target/${target}/${TARGET_PROFILE_DIR}/libaao_engine.a"
  if [ ! -f "$lib_path" ]; then
    echo "Expected static library missing: ${lib_path}" >&2
    exit 1
  fi
  XC_ARGS+=(-library "$lib_path" -headers "$HEADERS_DIR")
done

rm -rf "$XCFRAMEWORK_PATH"
mkdir -p "$OUT_DIR"

echo "Packaging ${XCFRAMEWORK_PATH}..."
xcodebuild -create-xcframework "${XC_ARGS[@]}" -output "$XCFRAMEWORK_PATH"

if [ ! -f "${XCFRAMEWORK_PATH}/Info.plist" ]; then
  echo "Failed to create AaoEngine.xcframework" >&2
  exit 1
fi
echo "Created ${XCFRAMEWORK_PATH}"
