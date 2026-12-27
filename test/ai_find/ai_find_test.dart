import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/page/ai_find/ai_find.dart';
import 'package:zephyr/page/ai_find/view/ai_find_page.dart';

import '../support/global_setting_test_helper.dart';

const _result = {
  'type': 'result',
  'result': {
    'reply': '找到一部',
    'remembered': '不看 NTR',
    'picks': [
      {
        'source': 'plugin-a',
        'reason': '轻松的校园恋爱',
        'tags': ['中文', '純愛'],
        'item': {
          'id': 42,
          'title': '堀與宮村',
          'cover': {'url': 'https://example.com/a.jpg', 'path': 'a.jpg'},
          'metadata': <Object>[],
        },
      },
    ],
  },
};

void main() {
  test('结果转成可以打开的漫画，并带进下一次提问', () {
    final first = AiFindTurn(text: '校园恋爱')
      ..apply({'type': 'step', 'tool': 'web_search', 'query': 'x'})
      ..apply(_result);
    expect(first.isRunning, isFalse);
    expect(first.picks.single.comic.id, '42');
    expect(first.picks.single.comic.from, 'plugin-a');
    expect(first.picks.single.reason, '轻松的校园恋爱');
    expect(first.picks.single.tags, ['中文', '純愛']);

    final failed = AiFindTurn(text: '失败的')
      ..apply({'type': 'error', 'message': 'HTTP 401'});
    final image = Uint8List.fromList([0x89, 0x50]);
    final next = AiFindTurn(text: '更搞笑一点', image: image);
    expect(aiFindShown([first, failed, next], next), [
      {'source': 'plugin-a', 'id': '42'},
    ]);
    expect(aiFindMessages([first, failed, next], next), [
      {'role': 'user', 'text': '校园恋爱'},
      {'role': 'assistant', 'text': '找到一部\n《堀與宮村》'},
      {
        'role': 'user',
        'text': '更搞笑一点',
        'image': 'data:image/png;base64,${base64Encode(image)}',
      },
    ]);
  });

  testWidgets('边查边显示进度，失败后可以重试，也可以中途停止', (tester) async {
    await LocaleSettings.setLocale(AppLocale.zhCn);
    resetGlobalSettingForTest();
    final connections = <StreamController<List<int>>>[];
    final bodies = <Map<String, dynamic>>[];
    var cancelled = 0;
    const baseUrl = 'http://ai.test';
    ServerSession.instance.attach(
      baseUrl: baseUrl,
      client: BreezeServerClient(
        baseUrl: baseUrl,
        httpClient: MockClient.streaming((request, body) async {
          expect(request.url.path, '/api/v1/ai/find');
          bodies.add(
            jsonDecode(await body.bytesToString()) as Map<String, dynamic>,
          );
          final connection = StreamController<List<int>>(
            onCancel: () => cancelled++,
          );
          connections.add(connection);
          return http.StreamedResponse(connection.stream, 200);
        }),
      ),
    );
    addTearDown(ServerSession.instance.disconnect);
    void push(Map<String, Object> event) => connections.last.add(
      utf8.encode(':\n\ndata: ${jsonEncode(event)}\n\n'),
    );
    Future<void> settle() async {
      for (var i = 0; i < 5; i++) {
        await tester.pump(const Duration(milliseconds: 20));
      }
    }

    await tester.pumpWidget(
      const ProviderScope(child: MaterialApp(home: AiFindPage())),
    );
    expect(find.text(t.aiFind.noSources), findsOneWidget);
    expect(find.text(t.aiFind.installSources), findsOneWidget);
    await tester.enterText(find.byType(TextField), '讲排球的');
    await tester.tap(find.byTooltip(t.aiFind.send));
    await settle();
    push({'type': 'step', 'tool': 'search_database', 'query': '排球'});
    await settle();
    expect(find.text('讲排球的'), findsOneWidget);
    expect(find.text(t.aiFind.stepDatabase(query: '排球')), findsOneWidget);

    push({'type': 'error', 'message': 'HTTP 401'});
    unawaited(connections.last.close());
    await settle();
    expect(find.text('HTTP 401'), findsOneWidget);
    expect(find.text(t.aiFind.installSources), findsNothing);

    await tester.tap(find.text(t.common.retry));
    await settle();
    expect(find.text('HTTP 401'), findsNothing);
    push({'type': 'step', 'tool': 'search_sources', 'query': '排球'});
    push({
      'type': 'result',
      'result': {'reply': '没有找到，记得主角的名字吗？', 'picks': <Object>[]},
    });
    unawaited(connections.last.close());
    await settle();
    expect(find.text('没有找到，记得主角的名字吗？'), findsOneWidget);
    expect(find.text(t.aiFind.installSources), findsOneWidget);

    await tester.enterText(find.byType(TextField), '日向');
    await tester.tap(find.byTooltip(t.aiFind.send));
    await settle();
    expect(bodies.last['messages'], hasLength(3));
    expect(bodies.last['sessionId'], bodies.first['sessionId']);
    cancelled = 0;
    await tester.tap(find.byTooltip(t.aiFind.stop));
    await settle();
    expect(cancelled, 1);
    expect(find.text(t.aiFind.stopped), findsOneWidget);

    await tester.tap(find.text(t.common.retry));
    await settle();
    push(_result);
    unawaited(connections.last.close());
    await settle();
    expect(find.text('中文 · 純愛'), findsOneWidget);
    expect(find.text(t.aiFind.remembered(note: '不看 NTR')), findsOneWidget);
    await tester.ensureVisible(find.text(t.aiFind.more));
    await settle();
    await tester.tap(find.text(t.aiFind.more));
    await settle();
    expect(bodies.last['shown'], [
      {'source': 'plugin-a', 'id': '42'},
    ]);
    expect((bodies.last['messages'] as List).last, {
      'role': 'user',
      'text': t.aiFind.more,
    });
    expect(find.text(t.aiFind.more), findsOneWidget);
    await tester.tap(find.byTooltip(t.aiFind.stop));
    await settle();
  });
}
