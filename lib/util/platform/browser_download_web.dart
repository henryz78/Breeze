import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

/// `web/offline_download.js`；浏览器不支持时（如用 http 访问）没有。
@JS('breezeOffline')
external _OfflineShelf? get _offlineShelf;

extension type _OfflineShelf(JSObject _) implements JSObject {
  external void download(String request);
}

bool get hasOfflineShelf => _offlineShelf != null;

/// 把漫画存进离线书架，进度由网页顶部的提示条显示；不支持时返回 false。
bool saveToOfflineShelf(Map<String, Object?> request) {
  final shelf = _offlineShelf;
  shelf?.download(jsonEncode(request));
  return shelf != null;
}

/// 离线书架是单独的网页，断网时也能打开。
void openOfflineShelf() => web.window.location.href = '/offline.html';

/// 交给浏览器下载，内容不进内存；文件名由响应头决定。
void downloadFromUrl(String url) => _click(url, '');

/// 把内存里的内容存成文件。
void downloadBytes(Uint8List bytes, String fileName) {
  final url = web.URL.createObjectURL(web.Blob(<JSAny>[bytes.toJS].toJS));
  _click(url, fileName);
  // 立即释放会让部分浏览器拿不到内容。
  Timer(const Duration(minutes: 1), () => web.URL.revokeObjectURL(url));
}

void _click(String url, String fileName) {
  final anchor = web.HTMLAnchorElement()
    ..href = url
    ..download = fileName;
  web.document.body!.append(anchor);
  anchor.click();
  anchor.remove();
}
