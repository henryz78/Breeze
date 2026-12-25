/// 建立 WebSocket 信道：原生平台握手时带登录令牌，浏览器自动带会话 Cookie。
library;

export 'package:zephyr/network/server/server_ws_channel_io.dart'
    if (dart.library.js_interop) 'package:zephyr/network/server/server_ws_channel_web.dart';
