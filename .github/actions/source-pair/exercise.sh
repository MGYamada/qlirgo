#!/usr/bin/env bash
# Rehearse each route with executables compiled for its actual ABI.
set -euo pipefail

exercise_pair_test() {
  local name="qlirgo::qualification::tests::$1"
  local log="$RUNNER_TEMP/$1.log"
  shift
  cargo test --frozen --lib "$@" "$name" -- --exact --ignored --test-threads=1 | tee "$log"
  grep -Fq 'test result: ok. 1 passed; 0 failed;' "$log"
}

exercise_pair_test doctor_and_nonempty_qrate_use_the_qualified_checker
exercise_pair_test installed_cli::installed_cli_uses_only_the_acquired_pair

case "$(rustc -vV | sed -n 's/^host: //p')" in
  x86_64-unknown-linux-gnu)
    # A Linux prebuilt companion is musl even when the upstream checker
    # and the host Cargo installation are GNU. Build all sibling tools too.
    target=x86_64-unknown-linux-musl
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=musl-gcc
    export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_OPT_LEVEL=1
    cargo build --frozen --bins --target "$target"
    exercise_pair_test doctor_and_nonempty_qrate_use_the_prebuilt_pair --target "$target"
    ;;
  aarch64-apple-darwin|x86_64-apple-darwin)
    exercise_pair_test doctor_and_nonempty_qrate_use_the_prebuilt_pair
    ;;
  *) echo "Unsupported source-pair host" >&2; exit 1 ;;
esac
