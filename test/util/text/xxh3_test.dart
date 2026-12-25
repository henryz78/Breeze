import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:zephyr/src/rust/api/simple.dart';
import 'package:zephyr/util/rust/rust_loader.dart';
import 'package:zephyr/util/text/xxh3.dart';

void main() {
  setUpAll(initRustLib);

  test('各种长度都与 Rust 的 encodePath 一致', () {
    final source = List.generate(300, (i) => '章节/$i?a=${i * 7919}').join('&');
    // 覆盖每一种长度分支，以及长输入跨越多个数据块的情况。
    for (final length in <int>[
      for (var i = 0; i <= 300; i++) i,
      511, 512, 513, 1024, 1025, 2048, 2049, 3000, //
    ]) {
      final text = source.substring(0, length);
      expect(
        'f_${xxh3Hash128(utf8.encode(text))}',
        encodePath(path: text),
        reason: 'length $length',
      );
    }
  });

  test('单字节文本覆盖短输入分支', () {
    for (var length = 0; length <= 260; length++) {
      final text = String.fromCharCodes(
        List.generate(length, (i) => 33 + (i * 31) % 90),
      );
      expect(
        'f_${xxh3Hash128(utf8.encode(text))}',
        encodePath(path: text),
        reason: 'length $length',
      );
    }
  });
}
