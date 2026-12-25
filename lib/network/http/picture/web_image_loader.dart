/// 把图片取进浏览器的 HTTP 缓存（原生平台不使用）。
library;

export 'package:zephyr/network/http/picture/web_image_loader_stub.dart'
    if (dart.library.js_interop) 'package:zephyr/network/http/picture/web_image_loader_web.dart';
