#!/bin/bash
# Once per machine (as root, Ubuntu): what it takes to lint, test and look at this Windows app on Linux.
#   tools/linux/setup.sh
set -euo pipefail
cd "$(dirname "$0")" && . ./env.sh
mkdir -p "$L/home" "$L/tools"

apt-get update -qq
apt-get install -y -qq --no-install-recommends mingw-w64 wine wine64 xvfb rsync fonts-dejavu-core libgl1-mesa-dri >/dev/null
(cd "$ROOT" && rustup target add $TARGET)

# SexyVal's mock Riot server, and Electron's version for the shader compiler below.
REF="$ROOT/.ref/sexyval-3.0.1"
[ -d "$REF" ] || git clone -q --depth 1 --branch v3.0.1 https://github.com/yoshik08/sexyval "$REF"
[ -f "$REF/dist-electron/mock/standalone.js" ] || (cd "$REF" && npm ci --ignore-scripts --no-audit --no-fund && npm run build:main)

[ -d "$PREFIX" ] || EXTRA=() win wineboot -i || true
SYS="$PREFIX/drive_c/windows/system32"

# Node, for the tests that start the mock server themselves.
NODE=v22.21.1
if [ ! -f "$PREFIX/drive_c/windows/node.exe" ]; then
  curl -fsSL -o "$L/tools/node.zip" "https://nodejs.org/dist/$NODE/node-$NODE-win-x64.zip"
  (cd "$L/tools" && curl -fsSL "https://nodejs.org/dist/$NODE/SHASUMS256.txt" | grep "node-$NODE-win-x64.zip" | sed 's/node-.*/node.zip/' | sha256sum -c -)
  python3 -I -c "import sys,zipfile; open(sys.argv[2],'wb').write(zipfile.ZipFile(sys.argv[1]).read('node-$NODE-win-x64/node.exe'))" "$L/tools/node.zip" "$PREFIX/drive_c/windows/node.exe"
  rm "$L/tools/node.zip"
fi

# Wine 9 has no icuuc.dll; one function of it is used.
echo 'int __stdcall DllMain(void*a,unsigned b,void*c){return 1;} __declspec(dllexport) int u_strlen(const unsigned short*s){int n=0;while(s[n])n++;return n;}' > "$L/tools/icu.c"
x86_64-w64-mingw32-gcc -shared -nostdlib -o "$SYS/icuuc.dll" "$L/tools/icu.c" -e DllMain

# Fonts by the names Windows has.
python3 -c 'import fontTools' 2>/dev/null || pip install -q --root-user-action=ignore --break-system-packages fonttools
D=/usr/share/fonts/truetype/dejavu
python3 fonts.py $D/DejaVuSans.ttf $D/DejaVuSansMono.ttf "$PREFIX/drive_c/windows/Fonts"

# GPUI's shaders. Its build script takes ready-made ones; the compiler is Microsoft's, as Electron ships it.
if [ ! -f "$L/shaders/underline_ps.cso" ]; then
  V=$(node -p "require('$REF/node_modules/electron/package.json').version")
  F="electron-v$V-win32-x64.zip"
  curl -fsSL -o "$L/tools/$F" "https://github.com/electron/electron/releases/download/v$V/$F"
  (cd "$L/tools" && echo "$(node -p "require('$REF/node_modules/electron/checksums.json')['$F']")  $F" | sha256sum -c -)
  python3 -I -c "import sys,zipfile; open(sys.argv[2],'wb').write(zipfile.ZipFile(sys.argv[1]).read('d3dcompiler_47.dll'))" "$L/tools/$F" "$L/tools/ms47.dll"
  rm "$L/tools/$F"
  (cd "$ROOT" && cargo fetch -q --locked --target $TARGET)
  x86_64-w64-mingw32-gcc -o "$L/tools/fxc.exe" fxc.c
  cp "$(ls -d ~/.cargo/registry/src/*/gpui_renderer_d3d11-0.3.0)/src/shaders.hlsl" "$L/tools/"
  mkdir -p "$L/shaders"
  for m in quad opaque_quad shadow path_tile underline monochrome_sprite subpixel_sprite polychrome_sprite; do
    for s in vertex:vs fragment:ps; do
      (cd "$L/tools" && EXTRA=() win fxc.exe ms47.dll shaders.hlsl "${m}_${s%%:*}" "${s##*:}_4_1" "../shaders/${m}_${s##*:}.cso" >/dev/null 2>&1)
    done
  done
fi

# GPUI with the two things Wine lacks taken out. Only see.sh uses it; the app itself is built with the real one.
rm -rf "$L/gpui_platform_windows"
cp -r "$(ls -d ~/.cargo/registry/src/*/gpui_platform_windows-0.3.0)" "$L/gpui_platform_windows"
patch -s -d "$L/gpui_platform_windows" -p1 < gpui-under-wine.patch
echo "ready: tools/linux/lint.sh, test.sh, see.sh"
