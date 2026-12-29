# Shared by the scripts here. Everything they make is in scratch/linux, which git ignores.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
L="$ROOT/scratch/linux"
PREFIX="$L/wine"
TARGET=x86_64-pc-windows-gnu
export CARGO_TARGET_DIR="$L/target"

# A Windows program through Wine. A clean environment: some variables crash Wine 9.
win() {
  env -i HOME="$L/home" PATH=/usr/bin:/bin USER=tester WINEPREFIX="$PREFIX" WINEDEBUG="${WINEDEBUG:--all}" AV_OFFSCREEN=1 AV_MUTE=1 \
    ${DISPLAY:+DISPLAY="$DISPLAY"} ${CARGO_MANIFEST_DIR:+CARGO_MANIFEST_DIR="$CARGO_MANIFEST_DIR"} "${EXTRA[@]}" wine "$@"
}

# A display nobody sees.
display() {
  export DISPLAY=:77
  pgrep -f 'Xvfb :77' >/dev/null || { Xvfb :77 -screen 0 1920x1080x24 +extension GLX >/dev/null 2>&1 & sleep 1; }
}

# A path as Wine sees it.
z() { echo "Z:${1//\//\\}"; }
