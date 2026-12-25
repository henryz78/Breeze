import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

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
