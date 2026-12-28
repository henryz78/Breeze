/// 网页本身的底色；原生平台没有这个概念，调用无效果。
library;

export 'package:zephyr/util/platform/page_background_stub.dart'
    if (dart.library.js_interop) 'package:zephyr/util/platform/page_background_web.dart';
