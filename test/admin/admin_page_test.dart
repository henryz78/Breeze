import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/page/admin/admin_overview.dart';
import 'package:zephyr/page/admin/view/admin_page.dart';

const _chrome =
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 '
    '(KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36';
const _iphone =
    'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) '
    'AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile Safari/604.1';

void main() {
  test('认出常见的设备', () {
    expect(deviceNameOf(_chrome), 'Windows · Chrome');
    expect(deviceNameOf('$_chrome Edg/143.0.0.0'), 'Windows · Edge');
    expect(deviceNameOf(_iphone), 'iPhone · Safari');
    expect(deviceNameOf(''), '');
  });

  test('AI 用量按本地日期合并，最近 7 天', () {
    Map<String, dynamic> hour(DateTime time, int calls, int failures) => {
      'hour': time.millisecondsSinceEpoch,
      'calls': calls,
      'failures': failures,
      'inputTokens': calls * 10,
      'outputTokens': calls,
    };
    final overview = AdminOverview.fromJson({
      'aiUsage': [
        hour(DateTime(2026, 2, 20), 100, 0),
        hour(DateTime(2026, 2, 28, 23), 2, 1),
        hour(DateTime(2026, 3, 1), 1, 0),
        hour(DateTime(2026, 3, 1, 9), 3, 1),
      ],
    }, now: DateTime(2026, 3, 1, 12));
    expect(overview.aiUsage, hasLength(7));
    expect(overview.aiUsage[0], (
      day: DateTime(2026, 3, 1),
      calls: 4,
      failures: 1,
      tokens: 44,
    ));
    expect(overview.aiUsage[1].calls, 2);
    expect(overview.aiUsage[6].calls, 0);
  });

  testWidgets('改设置、恢复、退出其他设备与清空数据', (tester) async {
    await LocaleSettings.setLocale(AppLocale.zhCn);
    // 真实的版本号要读文件，假时钟下等不到。
    PackageInfo.setMockInitialValues(
      appName: 'Breeze',
      packageName: 'breeze',
      version: '1.2.3',
      buildNumber: '1',
      buildSignature: '',
    );
    tester.view
      ..physicalSize = const Size(1000, 4000)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);

    final sent = <(String, String)>[];
    var limit = <String, Object>{
      'filled': true,
      'edited': false,
      'value': '256',
    };
    http.Response reply(Object body, [int status = 200]) => http.Response(
      jsonEncode(body),
      status,
      headers: const {'content-type': 'application/json; charset=utf-8'},
    );
    final httpClient = MockClient((request) async {
      final body = request.body.isEmpty ? null : jsonDecode(request.body);
      if (request.method != 'GET') {
        sent.add(('${request.method} ${request.url.path}', request.body));
      }
      switch (request.url.path) {
        case '/api/v1/admin':
          return reply({
            'uptimeSecs': 90061,
            'memory': {'usedBytes': 1 << 20, 'totalBytes': 1 << 30},
            'disk': null,
            'settings': {
              'BREEZE_AI_KEY': {'filled': true, 'edited': false},
              'BREEZE_CACHE_LIMIT_MB': limit,
              'BREEZE_AI_MODEL': {
                'filled': true,
                'edited': false,
                'value': 'a/one',
              },
            },
            'aiUsage': <Object>[],
            'sessions': [
              {'id': 'aa', 'device': _chrome, 'lastSeenAt': 1, 'current': true},
              {'id': 'bb', 'device': _iphone, 'lastSeenAt': 1},
            ],
            'errors': [
              {'at': 1, 'message': '源 image: HTTP 403', 'count': 2},
            ],
          });
        case '/api/v1/admin/ai-models':
          return reply({
            'models': [
              {'id': 'a/one', 'name': 'One'},
              {'id': 'b/two', 'name': 'Two'},
              {'id': 'c/three', 'name': 'Three'},
            ],
          });
        case '/api/v1/admin/settings' when request.body.contains('AI_MODEL'):
          return reply(<String, Object>{});
        case '/api/v1/admin/settings':
          final value = (body as Map)['BREEZE_CACHE_LIMIT_MB'];
          if (value == 'lots') {
            return reply({
              'error': {'code': 400, 'reason': 'invalid_setting'},
            }, 400);
          }
          limit = {
            'filled': true,
            'edited': value != null,
            'value': value ?? '256',
          };
          return reply(<String, Object>{});
        case '/api/v1/admin/reset':
          return reply({
            'error': {'code': 401, 'reason': 'wrong_password'},
          }, 401);
        case '/api/v1/auth/status':
          return reply({
            'required': true,
            'configured': true,
            'managed': false,
            'authenticated': true,
          });
        default:
          return reply(<String, Object>{});
      }
    });
    ServerSession.instance.attach(
      baseUrl: 'http://127.0.0.1:8080',
      client: BreezeServerClient(
        baseUrl: 'http://127.0.0.1:8080',
        httpClient: httpClient,
      ),
    );
    addTearDown(ServerSession.instance.disconnect);

    Future<void> settle() async {
      for (var i = 0; i < 8; i++) {
        await tester.pump(const Duration(milliseconds: 100));
      }
    }

    Future<void> tap(Finder finder) async {
      await tester.tap(finder);
      await settle();
    }

    await tester.pumpWidget(const MaterialApp(home: AdminPage()));
    await settle();

    expect(
      find.text(t.admin.uptime(time: t.admin.daysHours(d: 1, h: 1))),
      findsOneWidget,
    );
    expect(find.text(t.admin.version(version: '1.2.3')), findsOneWidget);
    expect(find.text(t.admin.disk), findsNothing);
    expect(find.text(t.admin.filled), findsOneWidget);
    expect(find.text(t.admin.edited), findsNothing);
    expect(find.text('源 image: HTTP 403'), findsOneWidget);

    // 填错时留在弹窗里，改对后保存。
    await tap(find.text(t.admin.cacheLimit));
    await tester.enterText(find.byType(TextField), 'lots');
    await tap(find.text(t.common.save));
    expect(find.text(t.admin.invalid), findsOneWidget);
    await tester.enterText(find.byType(TextField), '64');
    await tap(find.text(t.common.save));
    expect(find.byType(TextField), findsNothing);
    expect(find.text('64'), findsOneWidget);
    expect(find.text(t.admin.edited), findsOneWidget);

    await tap(find.text(t.admin.cacheLimit));
    await tap(find.text(t.admin.restore));
    expect(sent.last, (
      'PUT /api/v1/admin/settings',
      '{"BREEZE_CACHE_LIMIT_MB":null}',
    ));
    expect(find.text('256'), findsOneWidget);

    // 拉取后可以搜索、多选和换默认的，也可以直接输入。
    await tap(find.text(t.admin.aiModel));
    await tap(find.text(t.admin.fetchModels));
    expect(find.text('Three'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'TWO');
    await settle();
    expect(find.text('Three'), findsNothing);
    await tap(find.text('Two'));
    await tester.enterText(find.byType(TextField), 'my-model');
    await settle();
    await tap(find.text(t.admin.addModel(name: 'my-model')));
    await tap(find.text(t.admin.defaultModel));
    await tap(find.text('b/two').last);
    await tap(find.text(t.common.save));
    expect(sent.last, (
      'PUT /api/v1/admin/settings',
      '{"BREEZE_AI_MODEL":"b/two,a/one,my-model"}',
    ));

    // 密钥没填新的就不提交。
    final count = sent.length;
    await tap(find.text(t.admin.aiKey));
    await tap(find.text(t.common.save));
    expect(sent, hasLength(count));
    Navigator.of(tester.element(find.byType(TextField))).pop();
    await settle();

    // 本机不能在列表里退出，只有另一台有按钮。
    expect(find.text(t.admin.thisDevice), findsOneWidget);
    await tap(find.text(t.admin.signOut));
    await tap(find.text(t.serverAuth.logout).last);
    expect(sent.last.$1, 'DELETE /api/v1/admin/sessions/bb');

    // 密码不对时不会当成清空成功。
    await tap(find.text(t.admin.reset));
    await tester.enterText(find.byType(TextField), 'wrong');
    await tap(find.text(t.admin.reset).last);
    expect(sent.last, ('POST /api/v1/admin/reset', '{"password":"wrong"}'));
    expect(find.text(t.serverAuth.wrongPassword), findsOneWidget);
  });
}
