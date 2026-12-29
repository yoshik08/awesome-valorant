#!/bin/bash
# The real app under Wine against the mock, with screenshots:
#   tools/linux/see.sh <name of its data folder> 'wait 5000' 'go settings:boost' 'wait 800' 'shot boost'
# The steps are those of crates/app/src/shots.rs; pictures land in scratch/linux/shots. BUILD=0 skips building, NOCLIENT=1
# hides the mock's Riot Client, SIZE=1600x900 sets the window's size, ARGS=--hidden starts it like Windows would, FEED=1
# offers an update from SexyVal's fake update server.
# Not Windows: the letters of the window buttons are missing, videos and the web views don't work, and speed says nothing.
cd "$(dirname "$0")" && . ./env.sh && display || exit 1
NAME=$1; shift
TREE="$OUT/tree"; EXE="$OUT/target-see/$TARGET/debug/awesome-valorant.exe"; mkdir -p "$TREE"
if [ "${BUILD:-1}" = 1 ]; then
  # What changed gets the time of now: cargo goes by that, and an older one would pass for already built.
  rsync -rlp --checksum --delete --exclude /.git --exclude /.ref --exclude /.claude --exclude /target --exclude /scratch --exclude /Cargo.lock "$ROOT/" "$TREE/"
  cp --update=none "$ROOT/Cargo.lock" "$TREE/"
  printf '\n[patch.crates-io]\ngpui_platform_windows = { path = "%s" }\n' "$L/gpui_platform_windows" >> "$TREE/Cargo.toml"
  (cd "$TREE" && export GPUI_SHADERS_DIR="$L/shaders" CARGO_TARGET_DIR="$OUT/target-see" && cargo build -q -p awesome-valorant --features shots --target $TARGET) || exit 1
  (cd "$ROOT" && cargo build -q --locked -p fake-val) || exit 1
  cp "$(find "$OUT/target-see" -name WebView2Loader.dll -path '*x64*' | head -1)" "$PREFIX/drive_c/windows/system32/"
fi
# One Windows program at a time: they share Wine's temp folder, and with it the pretend Riot Client.
exec 9>"$L/one.lock" && flock 9
DATA="$L/data/$NAME"; T=$(mktemp -d "$L/run.XXXX"); mkdir -p "$DATA" "$L/shots"
(cd "$REF" && exec env TMPDIR="$T" node dist-electron/mock/standalone.js 0) > "$T/mock.log" 2>&1 9>&- & M=$!
"$CARGO_TARGET_DIR/debug/fake-val" > "$T/val.log" 2>&1 9>&- & V=$!
U=; [ -z "$FEED" ] || { node "$REF/scripts/mock-update-server.mjs" --port 8991 > /dev/null 2>&1 9>&- & U=$!; }
trap 'kill $M $V $U 2>/dev/null; rm -rf "$T"' EXIT
for _ in $(seq 50); do
  sleep 0.1
  MOCK=$(grep -oE 'control: http://[^/]+' "$T/mock.log" | cut -c10-); VAL=$(grep -oE 'http://\S+' "$T/val.log" | head -1)
  [ -n "$MOCK" ] && [ -n "$VAL" ] && break
done
# Wine has a Temp folder of its own; the mock's Riot Client is linked into it.
WT=$(ls -d "$PREFIX"/drive_c/users/*/AppData/Local/Temp "$PREFIX"/drive_c/users/*/Temp 2>/dev/null | head -1)
rm -rf "$WT/sexyval-mock"; [ -n "$NOCLIENT" ] || ln -s "$T/sexyval-mock" "$WT/sexyval-mock"
EXTRA=(GPUI_DISABLE_DIRECT_COMPOSITION=1 LIBGL_ALWAYS_SOFTWARE=1 AWESOME_VALORANT_DATA="$(z "$DATA")" AV_MOCK="$MOCK" SEXYVAL_VAL_BASE="$VAL" AV_SHOTS="$(z "$L/shots")" ${SIZE:+AV_SIZE=$SIZE} ${FEED:+AV_UPDATE_FEED=http://127.0.0.1:8991} "AV_SCRIPT=$(printf '%s\n' "$@")")
export -f win; export L PREFIX
win "$EXE" $ARGS 2>&1 9>&- | grep -v 'wine32\|multiarch\|dpkg\|apt-get install\|text_system\|^ERROR *: '
