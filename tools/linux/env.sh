# Shared by the scripts here. Everything they make is in scratch/linux, which git ignores.
# A second worktree shares it: run worktree.sh there first.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
mkdir -p "$ROOT/scratch/linux"
L="$(cd "$ROOT/scratch/linux" && pwd -P)"
# Cargo takes two checkouts of one workspace for the same thing, so each has build folders of its own.
OUT="$L"; [ "$L" = "$ROOT/scratch/linux" ] || OUT="$L/worktrees/$(basename "$ROOT")"
REF="$ROOT/.ref/sexyval-3.0.1"
PREFIX="$L/wine"
TARGET=x86_64-pc-windows-gnu
export CARGO_TARGET_DIR="$OUT/target"
# As in the Windows job: without it a program is over a gigabyte.
export CARGO_PROFILE_DEV_DEBUG=0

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
