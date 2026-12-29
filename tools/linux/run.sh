#!/bin/bash
cd_was="$PWD"; cd "$(dirname "$0")" && . ./env.sh && cd "$cd_was" || exit 1
EXTRA=()
# One Windows program at a time: they share Wine's temp folder, and with it the pretend Riot Client.
exec 9>"$L/one.lock" && flock 9
win "$@" 9>&-
