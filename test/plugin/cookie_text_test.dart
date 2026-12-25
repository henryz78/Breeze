import 'package:flutter_test/flutter_test.dart';
import 'package:zephyr/page/plugin_settings/method/cookie_text.dart';

void main() {
  List<String> parse(String text) => [
    for (final cookie in parseCookieText(text))
      '${cookie.name}=${cookie.value}@${cookie.domain ?? ''}',
  ];

  test('请求头，带前缀和含等号的值', () {
    expect(parse('Cookie: a=1; token=x==; b=2'), [
      'a=1@',
      'token=x==@',
      'b=2@',
    ]);
  });

  test('扩展导出的 JSON', () {
    expect(
      parse('[{"name":"a","value":"1","domain":".example.com"},{"x":1}]'),
      ['a=1@.example.com'],
    );
    expect(parse('{"cookies":[{"name":"b","value":2}]}'), ['b=2@']);
  });

  test('无法识别的内容', () {
    expect(parse(''), isEmpty);
    expect(parse('hello'), isEmpty);
    expect(parse('[oops'), isEmpty);
  });
}
