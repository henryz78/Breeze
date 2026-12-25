/// 预先加载简繁转换词典。原生平台的词典编译在 Rust 里，不需要加载。
library;

export 'package:zephyr/util/text/opencc_loader_stub.dart'
    if (dart.library.js_interop) 'package:zephyr/util/text/opencc_loader_web.dart';
