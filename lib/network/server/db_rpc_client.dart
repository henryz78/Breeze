/// 数据库 RPC 的传输层，供生成的 `remote_rust_database.dart` 使用。
///
/// 返回值约定见服务端 `routes/db_rpc.rs`：文本原样返回，数字与列表是 JSON，
/// 空值是 204。
library;

import 'dart:convert';

import 'package:zephyr/network/server/server_session.dart';

Future<String?> _call(String name, int handle, Map<String, Object?> args) =>
    ServerSession.instance.requireClient.callDatabase(name, handle, args);

Future<String> dbRpcText(
  String name,
  int handle,
  Map<String, Object?> args,
) async => await _call(name, handle, args) ?? '';

Future<String?> dbRpcOptionalText(
  String name,
  int handle,
  Map<String, Object?> args,
) => _call(name, handle, args);

Future<void> dbRpcVoid(String name, int handle, Map<String, Object?> args) =>
    _call(name, handle, args);

Future<int> dbRpcInt(
  String name,
  int handle,
  Map<String, Object?> args,
) async => (await _json(name, handle, args) as num).toInt();

Future<List<int>> dbRpcInts(
  String name,
  int handle,
  Map<String, Object?> args,
) async => <int>[
  for (final value in await _json(name, handle, args) as List<dynamic>)
    (value as num).toInt(),
];

Future<List<String>> dbRpcStrings(
  String name,
  int handle,
  Map<String, Object?> args,
) async => (await _json(name, handle, args) as List<dynamic>).cast<String>();

Future<Object?> _json(
  String name,
  int handle,
  Map<String, Object?> args,
) async => jsonDecode(await dbRpcText(name, handle, args));
