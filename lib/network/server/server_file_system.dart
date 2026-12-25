import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:path/path.dart' as p;
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/util/storage/get_path.dart';

/// 把 `dart:io` 的文件操作转发给 `breeze-server`（Web 使用）。
///
/// 本地导入、漫画编辑、备份都直接操作 [File] / [Directory]。浏览器没有文件系统，
/// 安装它之后这些代码无需改动，操作的是服务端的下载目录与临时目录。
///
/// 只支持异步方法；同步方法和其余 `dart:io` 能力抛 [UnsupportedError]。
final class ServerFileSystem extends IOOverrides {
  ServerFileSystem._();

  static void install() => IOOverrides.global = ServerFileSystem._();

  @override
  File createFile(String path) => _ServerFile(path);

  @override
  Directory createDirectory(String path) => _ServerDirectory(path);

  @override
  Directory getSystemTempDirectory() => _ServerDirectory(kWebCachePath);

  @override
  Future<FileSystemEntityType> fseGetType(String path, bool followLinks) async {
    final entry = await _stat(path);
    return switch (entry?['type']) {
      'file' => FileSystemEntityType.file,
      'directory' => FileSystemEntityType.directory,
      _ => FileSystemEntityType.notFound,
    };
  }
}

BreezeServerClient get _client => ServerSession.instance.requireClient;

/// 把服务端错误换成 `dart:io` 的异常，业务代码按原有方式处理。
Future<T> _guard<T>(String path, Future<T> Function() action) async {
  try {
    return await action();
  } on BreezeServerException catch (error) {
    if (error.statusCode == HttpStatus.notFound) {
      throw PathNotFoundException(path, const OSError(), error.message);
    }
    throw FileSystemException(error.message, path);
  }
}

Future<Map<String, dynamic>> _run(
  String operation,
  String path, [
  Map<String, Object?> options = const <String, Object?>{},
]) => _guard(
  path,
  () => _client.runFileOperation(operation, <String, Object?>{
    'path': path,
    ...options,
  }),
);

Future<Map<String, dynamic>?> _stat(String path) async {
  // 旧下载记录里会有服务端的真实路径，它们在这里都不存在。
  if (!_roots.any((root) => path == root || path.startsWith('$root/'))) {
    return null;
  }
  return (await _run('stat', path))['entry'] as Map<String, dynamic>?;
}

const List<String> _roots = <String>[
  kWebDownloadPath,
  kWebCachePath,
  kWebFilePath,
];

/// 浏览器里 `path` 包把绝对路径表示成带网站地址的 URL，还原成服务端路径。
String _normalize(String path) {
  if (!path.startsWith('http')) return path;
  final origin = '${Uri.base.origin}/';
  return path.startsWith(origin) ? path.substring(origin.length - 1) : path;
}

/// [_stat] 的结果，不存在时报错。
Future<Map<String, dynamic>> _requireEntry(String path) async =>
    await _stat(path) ??
    (throw PathNotFoundException(path, const OSError(), 'file not found'));

abstract class _ServerEntity implements FileSystemEntity {
  _ServerEntity(String path) : path = _normalize(path);

  @override
  final String path;

  String get _type;

  @override
  Directory get parent => _ServerDirectory(p.dirname(path));

  @override
  Uri get uri => Uri(path: path);

  @override
  bool get isAbsolute => true;

  @override
  Future<bool> exists() async => (await _stat(path))?['type'] == _type;

  Future<void> _delete(bool recursive) =>
      _run('delete', path, {'recursive': recursive});

  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnsupportedError(
    'not available in the browser: ${invocation.memberName}',
  );
}

class _ServerFile extends _ServerEntity implements File {
  _ServerFile(super.path, [this._listedLength]);

  /// 列目录时顺带得到的大小，只用一次，省去逐个文件查询。
  int? _listedLength;

  @override
  String get _type => 'file';

  @override
  File get absolute => this;

  @override
  Future<int> length() async {
    final listed = _listedLength;
    _listedLength = null;
    return listed ?? (await _requireEntry(path))['size'] as int;
  }

  @override
  Future<DateTime> lastModified() async => DateTime.fromMillisecondsSinceEpoch(
    (await _requireEntry(path))['modified'] as int,
  );

  @override
  Future<File> create({bool recursive = false, bool exclusive = false}) async {
    if (!await exists()) await _write(const <int>[]);
    return this;
  }

  @override
  Future<File> copy(String newPath) async {
    await _run('copy', path, {'to': newPath});
    return _ServerFile(newPath);
  }

  @override
  Future<File> rename(String newPath) async {
    await _run('rename', path, {'to': newPath});
    return _ServerFile(newPath);
  }

  @override
  Future<FileSystemEntity> delete({bool recursive = false}) async {
    await _delete(recursive);
    return this;
  }

  @override
  Future<Uint8List> readAsBytes() => _guard(path, () => _client.readFile(path));

  @override
  Future<String> readAsString({Encoding encoding = utf8}) async =>
      encoding.decode(await readAsBytes());

  @override
  Stream<List<int>> openRead([int? start, int? end]) => Stream.fromFuture(
    _guard(
      path,
      () => _client.readFile(
        path,
        offset: start,
        length: end == null ? null : end - (start ?? 0),
      ),
    ),
  );

  @override
  Future<File> writeAsBytes(
    List<int> bytes, {
    FileMode mode = FileMode.write,
    bool flush = false,
  }) async {
    if (mode != FileMode.write && mode != FileMode.writeOnly) {
      throw UnsupportedError('append is not available in the browser');
    }
    await _write(bytes);
    return this;
  }

  @override
  Future<File> writeAsString(
    String contents, {
    FileMode mode = FileMode.write,
    Encoding encoding = utf8,
    bool flush = false,
  }) => writeAsBytes(encoding.encode(contents), mode: mode, flush: flush);

  Future<void> _write(List<int> bytes) =>
      _guard(path, () => _client.writeFile(path, bytes));
}

class _ServerDirectory extends _ServerEntity implements Directory {
  _ServerDirectory(super.path);

  @override
  String get _type => 'directory';

  @override
  Directory get absolute => this;

  @override
  Future<Directory> create({bool recursive = false}) async {
    await _run('create-dir', path);
    return this;
  }

  @override
  Future<Directory> createTemp([String? prefix]) => _ServerDirectory(
    p.join(path, '${prefix ?? ''}${DateTime.now().microsecondsSinceEpoch}'),
  ).create();

  @override
  Future<Directory> rename(String newPath) async {
    await _run('rename', path, {'to': newPath});
    return _ServerDirectory(newPath);
  }

  @override
  Future<FileSystemEntity> delete({bool recursive = false}) async {
    await _delete(recursive);
    return this;
  }

  @override
  Stream<FileSystemEntity> list({
    bool recursive = false,
    bool followLinks = true,
  }) async* {
    final result = await _run('list', path, {'recursive': recursive});
    for (final entry in result['entries'] as List) {
      final entryPath = (entry as Map)['path'] as String;
      yield entry['type'] == 'directory'
          ? _ServerDirectory(entryPath)
          : _ServerFile(entryPath, entry['size'] as int);
    }
  }
}
