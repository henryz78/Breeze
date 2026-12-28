import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/database/database.dart';
import 'package:zephyr/database/repositories/plugin_repository.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/main.dart' show database;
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
        'others': [
          {
            'source': 'plugin-b',
            'item': {
              'id': 'b-1',
              'title': '堀与宫村',
              'cover': {'url': 'https://example.com/b.jpg', 'path': 'b.jpg'},
              'metadata': [
                {
                  'type': 'status',
                  'name': '状态',
                  'value': ['END'],
                },
              ],
            },
            'tags': ['全彩'],
          },
        ],
      },
    ],
  },
};

/// 只有插件配置能读写的数据库。
class _FakeDatabase implements Database, PluginRepository {
  final Map<String, Map<String, dynamic>> configs = {};

  @override
  PluginRepository get plugins => this;

  @override
  Future<int> removeConfigByName(String name) async =>
      configs.remove(name) == null ? 0 : 1;

  @override
  Future<String> savePluginConfigValueJson(
    String pluginName,
    String key,
    String valueJson,
  ) async {
    (configs[pluginName] ??= {})[key] = jsonDecode(valueJson);
    return '{"ok":true}';
  }

  @override
  Future<String> loadPluginConfigValueJson(
    String pluginName,
    String key,
    String fallbackJson,
  ) async {
    final config = configs[pluginName] ?? {};
    // 空的键表示整份配置。
    final value = key.isEmpty
        ? config
        : config[key] ?? jsonDecode(fallbackJson);
    return jsonEncode({'ok': true, 'value': value});
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  setUp(() => database = _FakeDatabase());

  test('结果转成可以打开的漫画，并带进下一次提问', () {
    final first = AiFindTurn(text: '校园恋爱')
      ..apply({'type': 'step', 'tool': 'web_search', 'query': 'x'})
      ..apply(_result);
    expect(first.isRunning, isFalse);
    expect(first.picks.single.comic.id, '42');
    expect(first.picks.single.comic.from, 'plugin-a');
    expect(first.picks.single.reason, '轻松的校园恋爱');
    expect(first.picks.single.tags, ['中文', '純愛']);
    expect(first.picks.single.others.single.comic.from, 'plugin-b');
    expect(first.picks.single.others.single.tags, ['全彩']);

    final failed = AiFindTurn(text: '失败的')
      ..apply({'type': 'error', 'message': 'HTTP 401'});
    final image = Uint8List.fromList([0x89, 0x50]);
    final next = AiFindTurn(text: '更搞笑一点', image: image);
    final chat = AiFindChat(turns: [first, failed, next]);
    expect(chat.shown(next), [
      {'source': 'plugin-a', 'id': '42'},
      {'source': 'plugin-b', 'id': 'b-1'},
    ]);
    expect(chat.messages(next), [
      {'role': 'user', 'text': '校园恋爱'},
      {'role': 'assistant', 'text': '找到一部\n1. 《堀與宮村》轻松的校园恋爱（中文、純愛）'},
      {
        'role': 'user',
        'text': '更搞笑一点',
        'image': 'data:image/png;base64,${base64Encode(image)}',
      },
    ]);
  });

  test('压缩过的对话只发摘要，保存后可以接着聊', () async {
    final turns = [
      for (final text in ['一', '二', '三']) AiFindTurn(text: text)..apply(_result),
    ];
    final image = Uint8List.fromList([0x89, 0x50]);
    final next = AiFindTurn(text: '', image: image);
    final chat = AiFindChat(turns: [...turns, next])
      ..apply(next, {'type': 'summary', 'text': '前情', 'messages': 4});
    expect(chat.messages(next), hasLength(3));
    expect(chat.messages(next).first['text'], '三');
    expect(chat.shown(next), hasLength(6));

    // 没有结果的不保存。
    await AiFindChat(turns: [AiFindTurn(text: '没查完')]).save();
    expect(await AiFindChat.list(), isEmpty);
    await chat.save();
    expect((await AiFindChat.load(chat.sessionId)).turns, hasLength(3));
    chat.apply(next, _result);
    await chat.save();
    final loaded = await AiFindChat.load(chat.sessionId);
    expect(loaded.sessionId, chat.sessionId);
    expect(loaded.summary, '前情');
    expect(loaded.turns.last.text, '[${t.aiFind.image}]');
    expect(loaded.turns.last.picks.single.comic, turns.last.picks.single.comic);
    final version = loaded.turns.last.picks.single.others.single;
    expect(version.comic.title, '堀与宫村');
    expect(version.tags, ['全彩']);
    final more = AiFindTurn(text: '还有吗');
    loaded.turns.add(more);
    expect(loaded.messages(more), hasLength(5));

    // 每段对话各存各的，删掉一段不影响别的。
    final other = AiFindChat(turns: [AiFindTurn(text: '另一段')..apply(_result)]);
    await other.save();
    final titles = [for (final chat in await AiFindChat.list()) chat.title];
    expect(titles, unorderedEquals(['一', '另一段']));
    await AiFindChat.delete(chat.sessionId);
    expect((await AiFindChat.list()).single.id, other.sessionId);
    expect((await AiFindChat.load(chat.sessionId)).turns, isEmpty);
    expect((await AiFindChat.load(other.sessionId)).turns, hasLength(1));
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
          if (request.url.path == '/api/v1/ai/models') {
            return http.StreamedResponse(
              Stream.value(utf8.encode('{"models":["a/one","b/two"]}')),
              200,
            );
          }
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
    await settle();
    expect(find.text(t.aiFind.noSources), findsOneWidget);
    expect(find.text(t.aiFind.installSources), findsOneWidget);
    // 弹窗和菜单的动画要等久一点。
    Future<void> tap(Finder finder) async {
      await tester.tap(finder, warnIfMissed: false);
      await settle();
      await tester.pump(const Duration(milliseconds: 500));
      await settle();
    }

    await tap(find.text('one'));
    await tap(find.text('b/two'));
    await tap(find.text(t.aiFind.think));
    await tester.enterText(find.byType(TextField), '讲排球的');
    await tester.tap(find.byTooltip(t.aiFind.send));
    await settle();
    push({'type': 'step', 'tool': 'search_database', 'query': '排球'});
    await settle();
    expect(find.text('讲排球的'), findsOneWidget);
    expect(bodies.last['model'], 'b/two');
    expect(bodies.last['thinking'], isTrue);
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
    expect(find.text(t.aiFind.source(name: 'plugin-a')), findsOneWidget);
    expect(find.text('plugin-b  堀与宫村'), findsOneWidget);
    expect(find.text('全彩'), findsOneWidget);
    expect(find.text(t.aiFind.remembered(note: '不看 NTR')), findsOneWidget);
    await tester.ensureVisible(find.text(t.aiFind.more));
    await settle();
    await tester.tap(find.text(t.aiFind.more));
    await settle();
    expect(bodies.last['shown'], [
      {'source': 'plugin-a', 'id': '42'},
      {'source': 'plugin-b', 'id': 'b-1'},
    ]);
    expect((bodies.last['messages'] as List).last, {
      'role': 'user',
      'text': t.aiFind.more,
    });
    expect(find.text(t.aiFind.more), findsOneWidget);
    await tester.tap(find.byTooltip(t.aiFind.stop));
    await settle();

    // 重新打开页面后接着聊，选过的模型和思考开关也还在。
    await tester.pumpWidget(const SizedBox());
    await tester.pumpWidget(
      const ProviderScope(child: MaterialApp(home: AiFindPage())),
    );
    await settle();
    expect(find.text('中文 · 純愛'), findsOneWidget);
    expect(find.text('two'), findsOneWidget);
    expect((await AiFindOptions.load()).thinking, isTrue);

    // 键盘弹出后停在最后；滑动不收键盘，点空白处才收。
    final position = tester
        .state<ScrollableState>(
          find
              .descendant(
                of: find.byType(ListView),
                matching: find.byType(Scrollable),
              )
              .first,
        )
        .position;
    final focus = tester
        .widget<EditableText>(find.byType(EditableText))
        .focusNode;
    await tester.tap(find.byType(TextField));
    await settle();
    position.jumpTo(0);
    tester.view.viewInsets = const FakeViewPadding(bottom: 900);
    addTearDown(tester.view.resetViewInsets);
    await settle();
    expect(position.pixels, greaterThan(0));
    expect(position.pixels, position.maxScrollExtent);
    await tester.drag(
      find.byType(ListView),
      const Offset(0, 60),
      kind: PointerDeviceKind.mouse,
    );
    await settle();
    expect(focus.hasFocus, isTrue);
    await tester.tapAt(
      tester.getTopLeft(find.byType(ListView)) + const Offset(4, 4),
      kind: PointerDeviceKind.mouse,
    );
    await settle();
    expect(focus.hasFocus, isFalse);
    tester.view.resetViewInsets();
    await settle();

    // 新对话不影响旧的，旧的可以从对话记录里打开或删除。
    await tap(find.byTooltip(t.aiFind.newChat));
    expect(find.text(t.aiFind.noSources), findsOneWidget);
    await tap(find.byTooltip(t.aiFind.history));
    await tap(find.text('讲排球的'));
    expect(find.text('中文 · 純愛'), findsOneWidget);
    await tap(find.byTooltip(t.aiFind.history));
    expect(find.text(t.aiFind.currentChat), findsOneWidget);
    await tap(find.byTooltip(t.aiFind.deleteChat));
    await tap(find.text(t.common.delete));
    expect(find.text(t.aiFind.noHistory), findsOneWidget);
    expect(find.text(t.aiFind.noSources), findsOneWidget);
    expect(await AiFindChat.list(), isEmpty);
  });
}
