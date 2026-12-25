/// 浏览器整页全屏；原生平台没有这个概念，调用无效果。
library;

export 'package:zephyr/util/platform/browser_fullscreen_stub.dart'
    if (dart.library.js_interop) 'package:zephyr/util/platform/browser_fullscreen_web.dart';
