/// `breeze-server` 登录态。
///
/// 服务端只有一个密码。登录后：
///
/// - 浏览器用 HttpOnly 的会话 Cookie，脚本读不到，也不需要自己带；
/// - 原生客户端拿到令牌，按服务器地址存进 `SharedPreferences`，之后由
///   [ServerAuthHttpClient] 与 WebSocket 信道自动带上 `Authorization` 头。
library;

import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:shared_preferences/shared_preferences.dart';
import 'package:zephyr/network/server/server_endpoint.dart';
import 'package:zephyr/util/platform/platform_compat.dart';

const String _kAuthTokensPreferenceKey = 'breeze_server_tokens';

/// 服务端 `error.reason`：没有登录或会话已失效。
const String kServerAuthRequiredReason = 'auth_required';

/// `GET /api/v1/auth/status`
class ServerAuthStatus {
  const ServerAuthStatus({
    this.required = false,
    this.configured = false,
    this.managed = false,
    this.authenticated = true,
    this.downloadToDevice = false,
    this.aiEnabled = false,
    this.isOffline = false,
  });

  /// 服务端是否启用了密码登录。
  final bool required;

  /// 是否已经设置过密码；为 false 时应展示首次设置。
  final bool configured;

  /// 密码由部署环境变量指定，不能在界面里修改。
  final bool managed;

  /// 当前请求是否已登录。
  final bool authenticated;

  /// 下载直接存到用户的设备；在部署时或管理页面里设置。
  final bool downloadToDevice;

  /// 服务器配置了 AI，可以使用「AI 找漫画」。
  final bool aiEnabled;

  /// 服务器连不上，由 `web/offline_sw.js` 用上次的状态代答；只有 Web 会出现。
  final bool isOffline;

  /// 进入应用前是否需要先登录（或首次设置密码）。
  bool get needsLogin => required && !authenticated;

  factory ServerAuthStatus.fromJson(Map<String, dynamic> json) =>
      ServerAuthStatus(
        required: json['required'] == true,
        configured: json['configured'] == true,
        managed: json['managed'] == true,
        authenticated: json['authenticated'] == true,
        downloadToDevice: json['downloadToDevice'] == true,
        aiEnabled: json['aiEnabled'] == true,
        isOffline: json['offline'] == true,
      );
}

/// 原生客户端按服务器地址保存的登录令牌；Web 上恒为空。
class ServerAuthTokens {
  ServerAuthTokens._();

  static Map<String, String> _tokens = <String, String>{};

  /// 读取已保存的令牌；启动与切换模式时调用一次，之后请求直接使用内存里的值。
  static Future<void> load() async {
    if (isWeb) return;
    try {
      final prefs = await SharedPreferences.getInstance();
      final decoded = jsonDecode(
        prefs.getString(_kAuthTokensPreferenceKey) ?? '{}',
      );
      if (decoded is Map) {
        _tokens = decoded.map((key, value) => MapEntry('$key', '$value'));
      }
    } catch (_) {
      // 读不到时按未登录处理，重新输入一次密码即可。
    }
  }

  /// 已加载的令牌；没有时为 null。
  static String? of(String baseUrl) => _tokens[normalizeServerUrl(baseUrl)];

  /// 保存令牌；传 null 表示清除。
  static Future<void> save(String baseUrl, String? token) async {
    if (isWeb) return;
    await load();
    final key = normalizeServerUrl(baseUrl);
    if (token == null || token.isEmpty) {
      _tokens.remove(key);
    } else {
      _tokens[key] = token;
    }
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(_kAuthTokensPreferenceKey, jsonEncode(_tokens));
  }

  /// 请求头；没有令牌时为空。
  static Map<String, String> headersOf(String baseUrl) {
    final token = of(baseUrl);
    return <String, String>{
      if (token != null) 'authorization': 'Bearer $token',
    };
  }
}

/// 会话在使用途中失效（服务端改了密码、在别处退出登录）的通知。
class ServerAuthEvents {
  ServerAuthEvents._();

  static final StreamController<String> _expired =
      StreamController<String>.broadcast();

  /// 事件内容是失效的服务器地址。
  static Stream<String> get expired => _expired.stream;

  static void notifyExpired(String baseUrl) => _expired.add(baseUrl);
}

/// 给每个请求带上登录令牌，并在会话失效时发出 [ServerAuthEvents.expired]。
class ServerAuthHttpClient extends http.BaseClient {
  ServerAuthHttpClient(this._inner, {required this.baseUrl});

  final String baseUrl;
  final http.Client _inner;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    if (!isWeb) {
      request.headers.addAll(ServerAuthTokens.headersOf(baseUrl));
    }
    final response = await _inner.send(request);
    // `/auth/*` 的 401 表示密码不对，由登录界面自己处理。
    if (response.statusCode == 401 &&
        !request.url.path.contains('$breezeServerApiPrefix/auth/')) {
      ServerAuthEvents.notifyExpired(baseUrl);
    }
    return response;
  }

  @override
  void close() => _inner.close();
}
