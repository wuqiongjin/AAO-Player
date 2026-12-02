#!/usr/bin/env bash
# Shared profile → cargo flags mapping for build-rust-{android,ios}.sh.
# Callers own their CLI parsing (--abis / --device-only differ), but share this
# single definition of what "debug" and "release" mean.

aao_build_apply_profile() {
  # Sets: AAO_CARGO_FLAGS (array), AAO_PROFILE_DIR
  case "$1" in
    debug)
      AAO_CARGO_FLAGS=()
      AAO_PROFILE_DIR="debug"
      ;;
    release)
      AAO_CARGO_FLAGS=(--release)
      AAO_PROFILE_DIR="release"
      ;;
    *)
      printf 'Unsupported profile: %s (expected debug or release)\n' "$1" >&2
      return 2
      ;;
  esac
}

aao_build_usage() {
  sed -n '2,6p' "$1" | sed 's/^# \{0,1\}//'
}
