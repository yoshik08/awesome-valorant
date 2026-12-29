#!/bin/bash
# The Windows job's format and lint steps, in seconds instead of minutes.
cd "$(dirname "$0")" && . ./env.sh && cd "$ROOT" || exit 1
cargo fmt --all --check >/dev/null && echo "format: fine" || { echo "format: run cargo fmt --all"; exit 1; }
cargo clippy --locked --workspace --all-targets --features awesome-valorant/shots --target $TARGET --message-format short -- -D warnings 2>&1 | grep -v '^ *\(Compiling\|Checking\)'
exit "${PIPESTATUS[0]}"
