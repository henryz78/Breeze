#!/usr/bin/env bash
# 整理 `flutter build web` 的产物：放入回退字体，并预先压缩好文本与 wasm。
# 用法：script/web/package.sh <build/web> <fetch_fonts.py 的输出目录>
set -euo pipefail
web=$1
fonts=$2

# 调试符号，运行时用不到。
find "$web" -name '*.symbols' -delete
rm -rf "$web/fonts"
cp -r "$fonts" "$web/fonts"
find "$web" -path "$web/fonts" -prune -o -type f -size +1k \
  \( -name '*.js' -o -name '*.mjs' -o -name '*.wasm' -o -name '*.json' -o -name '*.html' \
     -o -name '*.otf' -o -name '*.ttf' -o -name '*.txt' -o -name '*.bin' \) -print0 |
  xargs -0 -P "$(nproc)" -I{} sh -c 'brotli -kf -q 11 "$1" && gzip -kf -9 "$1"' _ {}
