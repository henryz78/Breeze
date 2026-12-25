import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:zephyr/network/server/server_auth.dart';

const _baseUrl = 'http://nas.local:8080';

void main() {
  setUp(() => SharedPreferences.setMockInitialValues(<String, Object>{}));
  tearDown(() => ServerAuthTokens.save(_baseUrl, null));

  test('令牌按服务器地址保存，重新加载后仍然有效', () async {
    await ServerAuthTokens.save('$_baseUrl/', 'token-1');
    await ServerAuthTokens.load();

    expect(ServerAuthTokens.of(_baseUrl), 'token-1');
    expect(ServerAuthTokens.of('http://other:8080'), isNull);

    await ServerAuthTokens.save(_baseUrl, null);
    expect(ServerAuthTokens.headersOf(_baseUrl), isEmpty);
  });

  group('ServerAuthHttpClient', () {
    /// 用固定状态码响应一次请求，返回收到的请求头与期间发出的失效通知。
    Future<(Map<String, String>, List<String>)> request(
      String path,
      int status,
    ) async {
      final expired = <String>[];
      final subscription = ServerAuthEvents.expired.listen(expired.add);
      late http.BaseRequest received;
      final client = ServerAuthHttpClient(
        MockClient((request) async {
          received = request;
          return http.Response('', status);
        }),
        baseUrl: _baseUrl,
      );
      await client.get(Uri.parse('$_baseUrl$path'));
      await pumpEventQueue();
      await subscription.cancel();
      client.close();
      return (received.headers, expired);
    }

    test('登录后每个请求都带上令牌', () async {
      final (before, _) = await request('/api/v1/plugins', 200);
      expect(before, isNot(contains('authorization')));

      await ServerAuthTokens.save(_baseUrl, 'token-1');
      final (after, expired) = await request('/api/v1/plugins', 200);
      expect(after['authorization'], 'Bearer token-1');
      expect(expired, isEmpty);
    });

    test('普通接口返回 401 时通知会话失效', () async {
      final (_, expired) = await request('/api/v1/plugins', 401);
      expect(expired, [_baseUrl]);
    });

    test('登录接口的 401 只表示密码不对', () async {
      final (_, expired) = await request('/api/v1/auth/login', 401);
      expect(expired, isEmpty);
    });
  });
}
