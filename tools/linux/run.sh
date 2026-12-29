#!/bin/bash
cd_was="$PWD"; cd "$(dirname "$0")" && . ./env.sh && cd "$cd_was" || exit 1
EXTRA=(); win "$@"
