import 'dart:convert';

import 'package:zephyr/util/event/event.dart';

/// 解析用户粘贴的 Cookie：开发者工具里的请求头（`a=1; b=2`），
/// 或 Cookie 扩展导出的 JSON。
List<WebViewCookieSnapshot> parseCookieText(String text) {
  final trimmed = text.trim();
  if (trimmed.startsWith('[') || trimmed.startsWith('{')) {
    return _parseJson(trimmed);
  }
  final header = trimmed.replaceFirst(
    RegExp(r'^cookie\s*:\s*', caseSensitive: false),
    '',
  );
  return [
    for (final part in header.split(';'))
      if (part.indexOf('=') case final split when split > 0)
        _cookie(part.substring(0, split), part.substring(split + 1)),
  ];
}

List<WebViewCookieSnapshot> _parseJson(String text) {
  final Object? decoded;
  try {
    decoded = jsonDecode(text);
  } on FormatException {
    return const [];
  }
  final items = switch (decoded) {
    {'cookies': final List<dynamic> cookies} => cookies,
    final List<dynamic> cookies => cookies,
    _ => const <dynamic>[],
  };
  return [
    for (final item in items)
      if (item case {'name': final String name, 'value': final Object value})
        _cookie(name, '$value', item['domain']?.toString()),
  ];
}

WebViewCookieSnapshot _cookie(String name, String value, [String? domain]) =>
    WebViewCookieSnapshot(
      name: name.trim(),
      value: value.trim(),
      domain: domain,
    );
