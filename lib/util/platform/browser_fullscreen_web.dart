import 'dart:js_interop';

import 'package:web/web.dart' as web;

bool get isBrowserFullscreen => web.document.fullscreenElement != null;

/// 进入全屏必须由点击或按键触发，否则浏览器会拒绝。
Future<void> setBrowserFullscreen(bool value) async {
  if (value == isBrowserFullscreen) return;
  if (value) {
    await web.document.documentElement!.requestFullscreen().toDart;
  } else {
    await web.document.exitFullscreen().toDart;
  }
}

/// 用户也可以按 Esc 退出全屏，这时只有事件能告诉我们。
void listenBrowserFullscreen(void Function(bool isFullscreen) onChanged) {
  web.document.addEventListener(
    'fullscreenchange',
    ((web.Event _) => onChanged(isBrowserFullscreen)).toJS,
  );
}
