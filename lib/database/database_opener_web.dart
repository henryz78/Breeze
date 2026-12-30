/// Web：数据库在 `breeze-server` 上，仓库函数经 HTTP 调用同一份 Rust 实现。
library;

import 'package:zephyr/config/client_mode/app_client_mode.dart';
import 'package:zephyr/database/database.dart';
import 'package:zephyr/database/sqlite_database.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/breeze_server_ws.dart';
import 'package:zephyr/network/server/server_endpoint.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/util/platform/browser_download.dart';

/// 建立服务端会话并返回数据库门面。
///
/// 参数只为了与原生实现签名一致，Web 上忽略。句柄 0 表示服务端已打开的库。
Future<Database> openDatabase({
  required String path,
  required String legacyObjectBoxDir,
  bool archiveLegacyData = false,
  AppClientMode? mode,
}) async {
  final baseUrl = sameOriginServerUrl();
  final ws = BreezeServerWsClient(baseUrl: baseUrl)..start();
  listenBrowserLibrary(ws.addLocalEvent);
  ServerSession.instance.attach(
    baseUrl: baseUrl,
    client: BreezeServerClient(baseUrl: baseUrl),
    ws: ws,
  );
  return SqliteDatabase.fromHandle(0);
}
