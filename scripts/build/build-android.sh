#!/usr/bin/env bash
# Build a locally installable Android APK: release by default, --debug for Debug.
#
# Usage:
#   scripts/build/build-android.sh [--debug] [--install] [--clean-prebuild]
#
# Output:
#   dist/AAOPlayer-release.apk (default) or dist/AAOPlayer-debug.apk
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# shellcheck disable=SC1091
. "${ROOT_DIR}/scripts/lib/env.sh"

PROFILE="release"
INSTALL=0
CLEAN_PREBUILD=0

usage() {
  sed -n '2,8p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --debug) PROFILE="debug"; shift ;;
    --install) INSTALL=1; shift ;;
    --clean-prebuild) CLEAN_PREBUILD=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *)
      echo "Unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

case "$PROFILE" in
  debug)
    ABIS="arm64-v8a,x86_64"
    GRADLE_TASK="assembleDebug"
    APK_NAME="AAOPlayer-debug.apk"
    ;;
  release)
    ABIS="arm64-v8a"
    GRADLE_TASK="assembleRelease"
    APK_NAME="AAOPlayer-release.apk"
    ;;
esac

APK_SRC="${ROOT_DIR}/android/app/build/outputs/apk/${PROFILE}/app-${PROFILE}.apk"
APK_OUT="${ROOT_DIR}/dist/${APK_NAME}"

if [ ! -f "${ROOT_DIR}/package-lock.json" ]; then
  echo "package-lock.json not found" >&2
  exit 1
fi

if [ ! -d "${ROOT_DIR}/node_modules" ] || \
   [ ! -f "${ROOT_DIR}/node_modules/.package-lock.json" ] || \
   [ "${ROOT_DIR}/package-lock.json" -nt "${ROOT_DIR}/node_modules/.package-lock.json" ]; then
  echo "Installing Node dependencies (npm ci)..."
  (cd "${ROOT_DIR}" && npm ci)
fi

echo "Building Rust JNI (profile=${PROFILE}, abis=${ABIS})..."
bash "${ROOT_DIR}/scripts/build/build-rust-android.sh" --profile "${PROFILE}" --abis "${ABIS}"

if [ ! -d "${ROOT_DIR}/android" ] || [ "${CLEAN_PREBUILD}" = "1" ]; then
  echo "Running expo prebuild..."
  PREBUILD_ARGS=(--platform android --no-install)
  [ "${CLEAN_PREBUILD}" = "1" ] && PREBUILD_ARGS+=(--clean)
  (cd "${ROOT_DIR}" && npx expo prebuild "${PREBUILD_ARGS[@]}")
else
  echo "android/ already exists; skipping prebuild (use --clean-prebuild to regenerate)."
fi

echo "Running Gradle ${GRADLE_TASK}..."
(
  cd "${ROOT_DIR}/android"
  AAO_SKIP_RUST_BUILD=1 ./gradlew "${GRADLE_TASK}" \
    --init-script "${ROOT_DIR}/scripts/ci/gradle-mirrors.init.gradle" \
    -PreactNativeArchitectures="${ABIS}"
)

if [ ! -s "${APK_SRC}" ]; then
  echo "Expected APK not found: ${APK_SRC}" >&2
  exit 1
fi

if ! unzip -l "${APK_SRC}" | grep -F 'lib/arm64-v8a/libaao_engine.so' >/dev/null; then
  echo "APK is missing lib/arm64-v8a/libaao_engine.so: ${APK_SRC}" >&2
  exit 1
fi

if [ "${PROFILE}" = "release" ] && [ -n "${AAO_ANDROID_BUILD_TOOLS:-}" ]; then
  APKSIGNER="${ANDROID_HOME:-}/build-tools/${AAO_ANDROID_BUILD_TOOLS}/apksigner"
  if [ -x "${APKSIGNER}" ]; then
    "${APKSIGNER}" verify "${APK_SRC}"
  fi
fi

mkdir -p "${ROOT_DIR}/dist"
cp "${APK_SRC}" "${APK_OUT}"
echo "APK ready: ${APK_OUT}"

if [ "${INSTALL}" = "1" ]; then
  adb install -r "${APK_OUT}"
else
  echo "Install with: adb install -r ${APK_OUT}"
fi
