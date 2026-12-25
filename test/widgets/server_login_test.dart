import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_auth.dart';
import 'package:zephyr/widgets/server_login.dart';

/// 登录页：首次设置密码、登录，以及各种出错提示。
void main() {
  late List<String> requests;
  late int authenticated;

  setUp(() {
    LocaleSettings.setLocale(AppLocale.zhCn);
    SharedPreferences.setMockInitialValues(<String, Object>{});
    requests = <String>[];
    authenticated = 0;
  });

  Future<void> pump(
    WidgetTester tester, {
    required bool configured,
    String? reason,
  }) async {
    final client = BreezeServerClient(
      baseUrl: 'http://nas.local:8080',
      httpClient: MockClient((request) async {
        final password = (jsonDecode(request.body) as Map)['password'];
        requests.add('${request.url.pathSegments.last}:$password');
        return reason == null
            ? http.Response('{"ok":true}', 200)
            : http.Response(
                jsonEncode({
                  'error': {'message': 'refused', 'reason': reason},
                }),
                401,
              );
      }),
    );
    addTearDown(client.close);
    await tester.pumpWidget(
      ServerLoginApp(
        client: client,
        status: ServerAuthStatus(
          required: true,
          configured: configured,
          authenticated: false,
        ),
        onAuthenticated: () async => authenticated++,
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> submit(
    WidgetTester tester,
    String action,
    List<String> values,
  ) async {
    for (var i = 0; i < values.length; i++) {
      await tester.enterText(find.byType(TextField).at(i), values[i]);
    }
    await tester.tap(find.text(action));
    await tester.pumpAndSettle();
  }

  testWidgets('输入密码后登录并继续启动', (tester) async {
    await pump(tester, configured: true);
    expect(find.text(t.serverAuth.loginTitle), findsOneWidget);
    expect(find.byType(TextField), findsOneWidget);

    await submit(tester, t.serverAuth.loginAction, ['password-1']);

    expect(requests, ['login:password-1']);
    expect(authenticated, 1);
  });

  testWidgets('密码不对时停在登录页并提示', (tester) async {
    await pump(tester, configured: true, reason: 'wrong_password');

    await submit(tester, t.serverAuth.loginAction, ['password-1']);

    expect(find.text(t.serverAuth.wrongPassword), findsOneWidget);
    expect(authenticated, 0);
  });

  testWidgets('首次使用先在本地检查长度与两次输入是否一致', (tester) async {
    await pump(tester, configured: false);
    expect(find.text(t.serverAuth.setupTitle), findsOneWidget);
    final action = t.serverAuth.setupAction;

    await submit(tester, action, ['short', 'short']);
    expect(find.text(t.serverAuth.passwordTooShort(min: 8)), findsOneWidget);
    await submit(tester, action, ['password-1', 'password-2']);
    expect(find.text(t.serverAuth.passwordMismatch), findsOneWidget);
    expect(requests, isEmpty);

    await submit(tester, action, ['password-1', 'password-1']);
    expect(requests, ['setup:password-1']);
    expect(authenticated, 1);
  });

  testWidgets('密码已在别处设置时改为登录', (tester) async {
    await pump(tester, configured: false, reason: 'already_configured');

    await submit(tester, t.serverAuth.setupAction, [
      'password-1',
      'password-1',
    ]);

    expect(find.text(t.serverAuth.alreadyConfigured), findsOneWidget);
    expect(find.text(t.serverAuth.loginAction), findsOneWidget);
    expect(find.byType(TextField), findsOneWidget);
  });
}
