/// 让浏览器把内容存成文件（原生平台不使用）。
library;

export 'package:zephyr/util/platform/browser_download_stub.dart'
    if (dart.library.js_interop) 'package:zephyr/util/platform/browser_download_web.dart';
