#!/bin/bash
# The real app under Wine against the mock, with screenshots:
#   tools/linux/see.sh <name of its data folder> 'wait 5000' 'go settings:boost' 'wait 800' 'shot boost'
# The steps are those of crates/app/src/shots.rs; pictures land in scratch/linux/shots. BUILD=0 skips building, NOCLIENT=1
# hides the mock's Riot Client, SIZE=1600x900 sets the window's size, ARGS=--hidden starts it like Windows would, FEED=1
# offers an update from SexyVal's fake update server.
# Not Windows: the letters of the window buttons are missing, videos and the web views don't work, and speed says nothing.
cd "$(dirname "$0")" && . ./env.sh && display || exit 1
NAME=$1; shift
if [ "${BUILD:-1}" = 1 ]; then
  rsync -a --delete --exclude /.git --exclude /.ref --exclude /target --exclude /scratch --exclude /Cargo.lock "$ROOT/" "$L/tree/"
  cp --update=none "$ROOT/Cargo.lock" "$L/tree/"
  printf '\n[patch.crates-io]\ngpui_platform_windows = { path = "%s" }\n' "$L/gpui_platform_windows" >> "$L/tree/Cargo.toml"
  (cd "$L/tree" && export GPUI_SHADERS_DIR="$L/shaders" CARGO_TARGET_DIR="$L/target-see" && cargo build -q -p awesome-valorant --features shots --target $TARGET) || exit 1
  (cd "$ROOT" && cargo build -q --locked -p fake-val) || exit 1
  cp "$(find "$L/target-see" -name WebView2Loader.dll -path '*x64*' | head -1)" "$PREFIX/drive_c/windows/system32/"
fi
DATA="$L/data/$NAME"; T=$(mktemp -d "$L/run.XXXX"); mkdir -p "$DATA" "$L/shots"
(cd "$ROOT/.ref/sexyval-3.0.1" && exec env TMPDIR="$T" node dist-electron/mock/standalone.js 0) > "$T/mock.log" 2>&1 & M=$!
"$CARGO_TARGET_DIR/debug/fake-val" > "$T/val.log" 2>&1 & V=$!
U=; [ -z "$FEED" ] || { node "$ROOT/.ref/sexyval-3.0.1/scripts/mock-update-server.mjs" --port 8991 > /dev/null 2>&1 & U=$!; }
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
win "$L/target-see/$TARGET/debug/awesome-valorant.exe" $ARGS 2>&1 | grep -v 'wine32\|multiarch\|dpkg\|apt-get install\|text_system\|^ERROR *: '
