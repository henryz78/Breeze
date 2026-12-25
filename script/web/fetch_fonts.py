#!/usr/bin/env python3
"""下载 Flutter Web 会用到的回退字体，让网页不依赖 fonts.gstatic.com。

用法：python3 script/web/fetch_fonts.py <输出目录>

中文等文字靠 Flutter 引擎内置的字体清单按需加载，清单随 SDK 版本变化，
所以从当前 SDK 源码里读取。已下载的文件不会重复下载。
"""

import re
import shutil
import sys
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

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
    marker.touch()
    size = sum((output / path).stat().st_size for path in paths)
    print(f"{len(paths)} 个字体文件，共 {size / 1024 / 1024:.1f} MB -> {output}")


if __name__ == "__main__":
    main()
