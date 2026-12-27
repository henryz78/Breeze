import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/page/comic_info/widgets/ai_review.dart';

import '../support/global_setting_test_helper.dart';

void main() {
  testWidgets('失败后可以重试，结果只显示有内容的部分', (tester) async {
    await LocaleSettings.setLocale(AppLocale.zhCn);
    resetGlobalSettingForTest();
    final bodies = <Map<String, dynamic>>[];
    const baseUrl = 'http://ai.test';
    ServerSession.instance.attach(
      baseUrl: baseUrl,
      client: BreezeServerClient(
        baseUrl: baseUrl,
        httpClient: MockClient((request) async {
          expect(request.url.path, '/api/v1/ai/review');
          bodies.add(jsonDecode(request.body) as Map<String, dynamic>);
          final failed = bodies.length == 1;
          final body = failed
              ? {
                  'error': {'code': 502, 'message': 'HTTP 401'},
                }
              : {
                  'verdict': '值得看',
                  'about': '校园恋爱',
                  'good': ['很甜'],
                  'bad': <String>[],
                  'notes': ['没有完结'],
                  'comments': 28,
                  'score': 8.1,
                };
          return http.Response.bytes(
            utf8.encode(jsonEncode(body)),
            failed ? 502 : 200,
            headers: {'content-type': 'application/json; charset=utf-8'},
          );
        }),
      ),
    );
    addTearDown(ServerSession.instance.disconnect);
    Future<void> settle() async {
      for (var i = 0; i < 5; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
    }

    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: AiReviewCard(from: 'plugin-a', comicId: '1', extern: {'a': 1}),
        ),
      ),
    );
    expect(bodies, isEmpty);
    await tester.tap(find.text(t.aiFind.reviewStart));
    await settle();
    expect(find.text('HTTP 401'), findsOneWidget);

    await tester.tap(find.text(t.common.retry));
    await settle();
    expect(bodies.last['source'], 'plugin-a');
    expect(bodies.last['comicId'], '1');
    expect(bodies.last['extern'], {'a': 1});
    expect(find.text('值得看'), findsOneWidget);
    expect(find.text('很甜'), findsOneWidget);
    expect(find.text('没有完结'), findsOneWidget);
    expect(find.text(t.aiFind.reviewBad), findsNothing);
    expect(find.text('根据标签和简介 · 28 条评论 · Bangumi 8.1 分'), findsOneWidget);
  });
}
