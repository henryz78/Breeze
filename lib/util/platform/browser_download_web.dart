import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

/// `web/offline_download.js`；浏览器不支持时（如用 http 访问）没有。
@JS('breezeOffline')
external _BrowserLibrary? get _library;

extension type _BrowserLibrary(JSObject _) implements JSObject {
  external bool get isReady;
  external void listen(JSFunction onEvent);
  external JSPromise<JSBoolean> exportComic(String source, String comicId);
}

/// 漫画可以下载到浏览器里：记录与任务照常读写数据库，由 `web/offline_sw.js` 存在本机。
bool get hasBrowserLibrary => _library?.isReady ?? false;

/// 本机的记录变化与下载进度，与服务端 WebSocket 的事件同格式。
void listenBrowserLibrary(void Function(String event) onEvent) =>
    _library?.listen(onEvent.toJS);

/// 把存在浏览器里的漫画导出成 ZIP；没有下载在本机时返回 false。
Future<bool> exportFromBrowserLibrary(String source, String comicId) async {
  final library = _library;
  if (library == null) return false;
  return (await library.exportComic(source, comicId).toDart).toDart;
}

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
