import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

/// HTTP/1.1 下浏览器对同一站点只开 6 个连接。图片最多占 4 个，
/// 慢图源就不会把数据库读写等其他请求一起堵住。
const int _kHttp1Slots = 4;

/// HTTP/2 与 HTTP/3 复用同一个连接，没有上面的限制。
const int _kMultiplexedSlots = 24;

final List<Completer<void>> _waiting = <Completer<void>>[];
int _running = 0;
int? _slots;

int get _slotCount => _slots ??= _detectSlotCount();

int _detectSlotCount() {
  final entries = web.window.performance.getEntriesByType('navigation');
  if (entries.length == 0) return _kHttp1Slots;
  final protocol =
      (entries[0] as web.PerformanceResourceTiming).nextHopProtocol;
  return protocol.startsWith('h2') || protocol.startsWith('h3')
      ? _kMultiplexedSlots
      : _kHttp1Slots;
}

/// 取到 [url] 并留在浏览器缓存里，之后 `NetworkImage` 渲染时不再走网络。
///
/// 图片不存在时抛出带 `404` 的异常，与原生 `getCachePicture` 一致。
Future<void> loadWebImage(String url) async {
  if (_running >= _slotCount) {
    // 后来的先走：快速滚动时，刚进入视野的图片比已经划过去的更急。
    final turn = Completer<void>();
    _waiting.add(turn);
    await turn.future;
  } else {
    _running++;
  }
  try {
    final response = await web.window.fetch(url.toJS).toDart;
    if (response.ok) {
      // 读完正文才算进缓存；内容留在浏览器里，不拷进 Dart 堆。
      await response.blob().toDart;
      return;
    }
    if (response.status == 404) throw Exception('404');
    throw Exception(
      _errorMessage((await response.text().toDart).toDart) ??
          'HTTP ${response.status}',
    );
  } finally {
    if (_waiting.isEmpty) {
      _running--;
    } else {
      _waiting.removeLast().complete();
    }
  }
}

/// 读图片开头的 [length] 字节。图片已由 [loadWebImage] 取到，这里直接读浏览器缓存。
Future<Uint8List> readWebImageHead(String url, int length) async {
  final response = await web.window.fetch(url.toJS).toDart;
  if (!response.ok) throw Exception('HTTP ${response.status}');
  final blob = await response.blob().toDart;
  return (await blob.slice(0, length).arrayBuffer().toDart).toDart
      .asUint8List();
}

String? _errorMessage(String body) {
  try {
    final decoded = jsonDecode(body);
    if (decoded case {'error': {'message': final String message}}) {
      return message;
    }
  } catch (_) {
    // 反向代理返回的错误页不是 JSON。
  }
  return null;
}
