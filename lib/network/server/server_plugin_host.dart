import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/main.dart';
import 'package:zephyr/network/server/breeze_server_ws.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/plugin/bridge/dart_tools_bridge.dart';
import 'package:zephyr/service/update/check_update.dart';

/// 插件在服务端运行时，替它补上只有客户端才有的能力：
/// App 版本、语言时区，以及弹出提示。
class ServerPluginHost {
  ServerPluginHost._();

  static StreamSubscription<AppLocale>? _locale;
  static StreamSubscription<BreezeServerEvent>? _toasts;

  /// 会话建立后调用；重复调用会换到当前会话。
  static Future<void> start() async {
    await _locale?.cancel();
    await _toasts?.cancel();
    _locale = LocaleSettings.getLocaleStream().listen((_) => _report());
    _toasts = ServerSession.instance.ws
        ?.watchKind(BreezeServerEventKinds.pluginToast)
        .listen((event) {
          // 开着多个页面时只在正在看的那个弹出。
          final state = WidgetsBinding.instance.lifecycleState;
          if (state != null && state != AppLifecycleState.resumed) return;
          final toast = event.dataMap;
          if (toast != null) showPluginToast(toast);
        });
    await _report();
  }

  static Future<void> _report() async {
    try {
      await ServerSession.instance.client?.reportClientInfo(
        appVersion: await getAppVersion(),
        locale: await pluginLocaleInfo(),
      );
    } catch (error, stackTrace) {
      logger.w('上报客户端信息失败', error: error, stackTrace: stackTrace);
    }
  }
}
