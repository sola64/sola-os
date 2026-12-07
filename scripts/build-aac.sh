#!/usr/bin/env bash
# Compile sola_aac.dll : le décodeur AAC de FFmpeg (rien d'autre), lié statiquement autour de
# src-tauri/vendor/aac/sola_aac.c. Lancé par la publication GitHub dans MSYS2 (MINGW64).
# Résultat : src-tauri/aac/sola_aac.dll (chargé par Sola pour le son de la recopie de l'iPhone).
set -euo pipefail
FF=7.1.1
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="${AAC_WORK:-$ROOT/.aac-build}"
mkdir -p "$WORK"
cd "$WORK"
if [ ! -f "out/lib/libavcodec.a" ]; then
  [ -f "ffmpeg-$FF.tar.xz" ] || curl -fsSL -o "ffmpeg-$FF.tar.xz" "https://ffmpeg.org/releases/ffmpeg-$FF.tar.xz"
  rm -rf "ffmpeg-$FF" && tar xf "ffmpeg-$FF.tar.xz"
  cd "ffmpeg-$FF"
  ./configure --prefix="$WORK/out" \
    --disable-everything --enable-decoder=aac \
    --disable-programs --disable-doc --disable-avdevice --disable-avformat --disable-swscale \
    --disable-swresample --disable-avfilter --disable-network --disable-autodetect \
    --disable-x86asm --disable-debug --enable-static --disable-shared --enable-w32threads
  make -j"$(nproc)"
  make install
  cp COPYING.LGPLv2.1 "$WORK/out/"
  cd "$WORK"
fi
mkdir -p "$ROOT/src-tauri/aac"
gcc -O2 -shared -o "$ROOT/src-tauri/aac/sola_aac.dll" "$ROOT/src-tauri/vendor/aac/sola_aac.c" \
  -I"$WORK/out/include" "$WORK/out/lib/libavcodec.a" "$WORK/out/lib/libavutil.a" \
  -static-libgcc -static -lbcrypt -lm
cp "$WORK/out/COPYING.LGPLv2.1" "$ROOT/src-tauri/aac/FFmpeg-LGPL-2.1.txt" 2>/dev/null || true
ls -l "$ROOT/src-tauri/aac"
