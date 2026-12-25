import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:zephyr/util/text/opencc_dictionary.dart';

void main() {
  test('与 Rust 侧使用同一份用例，结果一致', () async {
    final cases = jsonDecode(
      File('test/fixtures/opencc_cases.json').readAsStringSync(),
    ) as List<dynamic>;
    final converters = <String, OpenccConverter>{
      for (final config in openccConfigs.keys)
        config: await OpenccConverter.load(
          config,
          (name) => File('web/opencc/$name.txt').readAsString(),
        ),
    };

    for (final entry in cases.cast<Map<String, dynamic>>()) {
      final input = entry['input'] as String;
      final expected = entry['expected'] as Map<String, dynamic>;
      for (final MapEntry(key: config, value: output) in expected.entries) {
        expect(converters[config]!.convert(input), output, reason: config);
      }
    }
  });

  test('没有可转换内容时原样返回', () {
    final dictionary = OpenccDictionary.parse(<String>['# 注释\n漫畫\t漫画 漫話\n']);
    expect(dictionary.convert('漫畫 abc 😀'), '漫画 abc 😀');
    expect(dictionary.convert('漫'), '漫');
    expect(dictionary.convert(''), '');
  });
}
