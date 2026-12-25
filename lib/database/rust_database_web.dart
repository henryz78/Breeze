/// Web：数据库函数经 HTTP 由 `breeze-server` 执行。
///
/// 仓库函数在生成的 `remote_rust_database.dart` 里；这里补上不经过数据库 RPC 的
/// 部分。裸 SQL 与本地文件相关的能力服务端不开放，浏览器里也用不到。
library;

import 'dart:async';

import 'package:zephyr/network/server/breeze_server_ws.dart';
import 'package:zephyr/network/server/server_session.dart';

export 'package:zephyr/network/server/remote_rust_database.dart';

/// 主键列表参数。
List<int> dbIds(List<int> ids) => ids;

/// `Database.changes` 会用到的全部表。
const List<String> _allTables = <String>[
  'ComicFolder',
  'ComicFollow',
  'ComicLink',
  'ComicReadChapter',
  'ComicReadPreference',
  'DownloadTask',
  'PluginConfig',
  'PluginInfo',
  'PluginScript',
  'SearchBookmark',
  'SearchSubscription',
  'UnifiedComicDownload',
  'UnifiedComicFavorite',
  'UnifiedComicHistory',
  'UserSetting',
];

/// 表变更流。
///
/// 断线期间错过的变更补不回来，因此重连成功（再次收到 `hello`）或服务端提示有
/// 事件被跳过时，按「所有表都变了」处理，让界面重新读取。
Stream<List<String>> dbWatchChanges({required int handle}) {
  final ws = ServerSession.instance.ws;
  if (ws == null) return const Stream<List<String>>.empty();
  var connectedOnce = false;
  return ws.events.expand((event) {
    switch (event.kind) {
      case BreezeServerEventKinds.dbChange:
        return <List<String>>[event.changedTables];
      case BreezeServerEventKinds.lagged:
        return const <List<String>>[_allTables];
      case BreezeServerEventKinds.hello:
        final isReconnect = connectedOnce;
        connectedOnce = true;
        return <List<String>>[if (isReconnect) _allTables];
      default:
        return const <List<String>>[];
    }
  });
}

Never _unsupported(String name) =>
    throw UnsupportedError('$name is not available in the browser');

Future<int> dbOpen({required String path}) => _unsupported('dbOpen');

Future<void> dbClose({required int handle}) async {}

Future<String> dbQuery({
  required int handle,
  required String sqlText,
  required String paramsJson,
}) => _unsupported('dbQuery');

Future<String> dbExecute({
  required int handle,
  required String sqlText,
  required String paramsJson,
}) => _unsupported('dbExecute');

Future<void> dbExecuteScript({required int handle, required String sqlText}) =>
    _unsupported('dbExecuteScript');

Future<int> dbSchemaVersion({required int handle}) =>
    _unsupported('dbSchemaVersion');

Future<void> dbEnsureSchema({required int handle}) =>
    _unsupported('dbEnsureSchema');

Future<String> dbImportObjectbox({
  required int handle,
  required String oldDir,
}) => _unsupported('dbImportObjectbox');

Future<String> dbArchiveObjectboxData({required String oldDir}) =>
    _unsupported('dbArchiveObjectboxData');
