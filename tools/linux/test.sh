#!/bin/bash
# The tests as Windows programs:   tools/linux/test.sh [cargo test arguments]
# The overlay's own window tests need the real Windows: Wine 9 can't draw that window, they run in the Windows job.
cd "$(dirname "$0")" && . ./env.sh && display && cd "$ROOT" || exit 1
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="$ROOT/tools/linux/run.sh"
[ $# -gt 0 ] || set -- --workspace --exclude sv-overlay --no-fail-fast
timeout -k 5 1500 cargo test --locked --target $TARGET "$@"
