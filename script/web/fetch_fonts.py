#!/usr/bin/env python3
"""下载 Flutter Web 会用到的回退字体，让网页不依赖 fonts.gstatic.com。

用法：python3 script/web/fetch_fonts.py <输出目录>

中文等文字靠 Flutter 引擎内置的字体清单按需加载，清单随 SDK 版本变化，
所以从当前 SDK 源码里读取。已下载的文件不会重复下载。

清单里的中文字体分成一百多块，另外裁出一个常用字的 cjk-common.ttf，
由 App 启动时一次载入。需要 fonttools 与 brotli 模块。
"""

import re
import shutil
import sys
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

BASE_URL = "https://fonts.gstatic.com/s/"
ENGINE = "engine/src/flutter/lib/web_ui/lib/src/engine"


def font_paths() -> list[str]:
    flutter = shutil.which("flutter")
    if flutter is None:
        sys.exit("找不到 flutter，请先把它加入 PATH")
    engine = Path(flutter).resolve().parent.parent / ENGINE
    paths = set()
    for source in engine.rglob("*.dart"):
        paths.update(re.findall(r"['}](\w+/v\d+/[\w.-]+)'", source.read_text("utf-8")))
    paths = sorted(paths)
    if not any(path.startswith("notosanssc/") for path in paths) or not any(
        path.startswith("roboto/") for path in paths
    ):
        sys.exit(f"没有在 {engine} 里找到完整的字体清单，Flutter 可能调整了源码结构")
    return paths


def download(path: str, output: Path) -> None:
    target = output / path
    if target.exists():
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    for attempt in range(4):
        try:
            with urllib.request.urlopen(BASE_URL + path, timeout=60) as response:
                data = response.read()
            break
        except OSError:
            if attempt == 3:
                raise
            time.sleep(2**attempt)
    partial = target.with_name(target.name + ".part")
    partial.write_bytes(data)
    partial.rename(target)


def common_characters() -> set[int]:
    """简体、繁体、日文的常用字：GB2312、Big5 常用区、Shift_JIS 里的东亚字符。

    不含西文与“”…这类共用标点，它们仍用原来的字体显示。
    """
    chars = set()
    for encoding, last in (("gb2312", 0xFF), ("big5", 0xC6), ("shift_jis", 0xFF)):
        for lead in range(0x81, last + 1):
            for trail in range(0x40, 0x100):
                try:
                    chars.update(map(ord, bytes((lead, trail)).decode(encoding)))
                except UnicodeDecodeError:
                    pass
    blocks = ((0x2E80, 0xABFF), (0xF900, 0xFAFF), (0xFE30, 0xFFEF))
    return {c for c in chars if any(low <= c <= high for low, high in blocks)}


def build_common_font(source: Path, target: Path) -> None:
    font = TTFont(source)
    # 直排与字形替换用不到。
    options = subset.Options(layout_features=[], hinting=False)
    options.drop_tables += ["GSUB", "GPOS", "GDEF", "BASE", "STAT", "vhea", "vmtx"]
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=common_characters())
    subsetter.subset(font)
    chars = font.getBestCmap()
    missing = [c for c in "葬送的芙莉蓮间谍过家家鬼滅の刃，。！？" if ord(c) not in chars]
    if missing:
        sys.exit(f"常用字体缺字：{''.join(missing)}")
    # 不能用 woff2：引擎换文字粗细时会把整个字体重新解压，切换页面就会卡。传输时由 package.sh 压缩。
    font.flavor = None
    font.save(target)
    print(f"常用字 {len(chars)} 个，{target.stat().st_size / 1024 / 1024:.1f} MB -> {target}")


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    output = Path(sys.argv[1])
    paths = font_paths()
    # 启动脚本靠这个文件判断字体是否齐全：开始前删除，全部下载完再写。
    marker = output / "available"
    marker.unlink(missing_ok=True)
    with ThreadPoolExecutor(8) as pool:
        list(pool.map(lambda path: download(path, output), paths))
    # 其余都是分块，最大的那个是完整字体。
    chinese = [output / path for path in paths if path.startswith("notosanssc/")]
    whole = max(chinese, key=lambda path: path.stat().st_size)
    build_common_font(whole, output / "cjk-common.ttf")
    marker.touch()
    size = sum((output / path).stat().st_size for path in paths)
    print(f"{len(paths)} 个字体文件，共 {size / 1024 / 1024:.1f} MB -> {output}")


if __name__ == "__main__":
    main()
