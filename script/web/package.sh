#!/usr/bin/env bash
# 整理 `flutter build web` 的产物：放入回退字体，并预先压缩好文本与 wasm。
# 用法：script/web/package.sh <build/web> <fetch_fonts.py 的输出目录>
set -euo pipefail
web=$1
fonts=$2

# 调试符号，以及要另外开启才会加载的渲染引擎。
find "$web" -name '*.symbols' -delete
rm -rf "$web"/canvaskit/wimp.* "$web/canvaskit/webparagraph"
rm -rf "$web/fonts"
cp -r "$fonts" "$web/fonts"
mkdir -p "$web/assets/fonts"
mv "$web/fonts/cjk-common.woff2" "$web/assets/fonts/"
find "$web" -path "$web/fonts" -prune -o -type f -size +1k \
  \( -name '*.js' -o -name '*.mjs' -o -name '*.wasm' -o -name '*.json' -o -name '*.html' \
     -o -name '*.otf' -o -name '*.ttf' -o -name '*.txt' -o -name '*.bin' -o -name NOTICES \) -print0 |
  xargs -0 -P "$(nproc)" -I{} sh -c 'brotli -kf -q 11 "$1" && gzip -kf -9 "$1"' _ {}
# 大文件只留压缩版，体积减半；客户端不支持压缩时由 breeze-server 解压。
find "$web" -type f -size +100k -name '*.gz' | while read -r file; do rm -f "${file%.gz}"; done
