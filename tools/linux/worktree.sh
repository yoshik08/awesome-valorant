#!/bin/bash
# Once in a second git worktree: shares the first one's tools, reference and Wine, and what the app depends on, built.
#   tools/linux/worktree.sh
set -e
cd "$(dirname "$0")/../.."
FIRST="$(cd "$(git rev-parse --git-common-dir)/.." && pwd -P)"
[ "$FIRST" != "$(pwd -P)" ] || { echo "this is the first worktree"; exit 1; }
rm -rf scratch; ln -sfn "$FIRST/scratch" scratch; ln -sfn "$FIRST/.ref" .ref
. tools/linux/env.sh
mkdir -p "$OUT"
for D in target target-see; do
  [ -d "$L/$D" ] && [ ! -d "$OUT/$D" ] || continue
  cp -al "$L/$D" "$OUT/$D.new"
  # This workspace's own crates are built here: another checkout's would be taken for ours.
  find "$OUT/$D.new" -maxdepth 4 \( -path '*/build/sv-*' -o -path '*/build/awesome-valorant*' -o -path '*/build/fake-val*' -o -name incremental \) -prune -exec rm -rf {} +
  mv "$OUT/$D.new" "$OUT/$D"
done
echo "ready: tools/linux/lint.sh, test.sh, see.sh"
