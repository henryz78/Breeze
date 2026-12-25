#!/usr/bin/env dart
// ignore_for_file: avoid_print

/// 从 `rust/src/api/database.rs`（FRB 数据库 API，唯一事实来源）生成：
///
/// - `rust/breeze-server/src/routes/db_rpc_table.rs`：服务端按函数名分发；
/// - `lib/network/server/remote_rust_database.dart`：Web 端同名同参的 HTTP 版本。
///
/// 两端执行的都是同一份 `breeze_core::db::repos`，因此 Web 与原生的数据库
/// 行为天然一致。由 `code_generate.dart` 统一调用；加 `--check` 时只校验
/// 产物是否最新（供测试 / CI 使用），不写文件。
library;

import 'dart:io';

const String _inputPath = 'rust/src/api/database.rs';
const String _rustOutputPath =
    'rust/breeze-server/src/routes/db_rpc_table.rs';
const String _dartOutputPath = 'lib/network/server/remote_rust_database.dart';

/// 不允许远端调用：连接生命周期、裸 SQL、服务器本地路径相关的函数。
/// Web 端对应的占位实现在 `lib/database/rust_database_web.dart`。
const Set<String> _excluded = <String>{
  'db_open',
  'db_close',
  'db_query',
  'db_execute',
  'db_execute_script',
  'db_watch_changes',
  'db_inspect_objectbox',
  'db_archive_objectbox_data',
  'db_ensure_schema',
  'db_schema_version',
  'db_import_objectbox',
};

/// 事务控制：参数照常走 RPC，但服务端由 `db_rpc.rs` 手写实现（带超时回收）。
const Set<String> _transactionControl = <String>{
  'db_begin',
  'db_commit',
  'db_rollback',
};

class _Param {
  const _Param(this.name, this.rustType);

  final String name;
  final String rustType;

  bool get isHandle => name == 'handle' || name == 'tx';
}

class _Function {
  const _Function(this.name, this.params, this.returnType, this.body);

  final String name;
  final List<_Param> params;
  final String returnType;
  final String body;
}

void main(List<String> args) {
  final source = File(_inputPath).readAsStringSync();
  final functions = _parse(source);
  final outputs = <String, String>{
    _rustOutputPath: _formatRust(_buildRust(functions)),
    _dartOutputPath: _formatDart(_buildDart(functions)),
  };

  if (args.contains('--check')) {
    final stale = <String>[
      for (final entry in outputs.entries)
        if (!File(entry.key).existsSync() ||
            File(entry.key).readAsStringSync() != entry.value)
          entry.key,
    ];
    if (stale.isNotEmpty) {
      stderr.writeln('数据库 RPC 产物已过期，请重新运行代码生成：${stale.join(', ')}');
      exitCode = 1;
    }
    return;
  }

  for (final entry in outputs.entries) {
    File(entry.key).writeAsStringSync(entry.value);
    print('已生成 ${entry.key}（${functions.length} 个函数）');
  }
}

List<_Function> _parse(String source) {
  final header = RegExp(
    r'pub async fn (db_\w+)\(([^)]*)\)\s*->\s*Result<(.+?)>\s*\{\n',
    dotAll: true,
  );
  final functions = <_Function>[];
  for (final match in header.allMatches(source)) {
    final name = match.group(1)!;
    if (_excluded.contains(name)) continue;
    final end = source.indexOf('\n}', match.end);
    final wrapped = source.substring(match.end, end).trim();
    final body = RegExp(
      r'^run_db\(move \|\| (.*)\)\s*\.await$',
      dotAll: true,
    ).firstMatch(wrapped)?.group(1);
    if (body == null) {
      throw FormatException('$name 的函数体不是 run_db(move || ...).await 形式');
    }
    functions.add(
      _Function(name, _parseParams(match.group(2)!), match.group(3)!, body),
    );
  }
  if (functions.isEmpty) throw const FormatException('没有解析到数据库函数');
  return functions;
}

List<_Param> _parseParams(String raw) => <_Param>[
  for (final part in raw.split(','))
    if (part.trim().isNotEmpty)
      _Param(
        part.substring(0, part.indexOf(':')).trim(),
        part.substring(part.indexOf(':') + 1).trim(),
      ),
];

String _camel(String snake) => snake.replaceAllMapped(
  RegExp(r'_([a-z0-9])'),
  (match) => match.group(1)!.toUpperCase(),
);

// --- Rust ---

String _buildRust(List<_Function> functions) {
  final out = StringBuffer()
    ..writeln('// 由 `script/codegen/db_rpc_generate.dart` 生成，请勿手改。')
    ..writeln('//')
    ..writeln('// 函数体与 `rust/src/api/database.rs`（App 的 FRB API）逐一对应。')
    ..writeln()
    ..writeln('use anyhow::{Result, bail};')
    ..writeln('use breeze_core::db::{plugin_config, repos};')
    ..writeln()
    ..writeln('use super::db_rpc::{RpcArgs, RpcOutput};')
    ..writeln()
    ..writeln('/// 在 `handle` 指向的连接（主连接或事务）上执行一个仓库函数。')
    ..writeln(
      'pub(super) fn dispatch(name: &str, handle: i64, args: &mut RpcArgs) '
      '-> Result<RpcOutput> {',
    )
    ..writeln('match name {');
  for (final function in functions) {
    if (_transactionControl.contains(function.name)) continue;
    out.writeln('"${function.name}" => {');
    for (final param in function.params) {
      if (param.isHandle) continue;
      out.writeln(
        'let ${param.name}: ${param.rustType} = '
        'args.take("${_camel(param.name)}")?;',
      );
    }
    final variant = switch (function.returnType) {
      'String' => 'RpcOutput::text(result?)',
      'Option<String>' => 'RpcOutput::optional_text(result?)',
      '()' => '{ result?; RpcOutput::Empty }',
      _ => 'RpcOutput::json(result?)?',
    };
    out
      ..writeln(
        'let result: Result<${function.returnType}> = '
        '(move || ${function.body})();',
      )
      ..writeln('Ok($variant)')
      ..writeln('}');
  }
  out
    ..writeln('_ => bail!("unknown database function: {name}"),')
    ..writeln('}')
    ..writeln('}')
    ..writeln()
    ..writeln('/// 允许远端调用的仓库函数（不含事务控制）。')
    ..writeln('pub(super) const FUNCTIONS: &[&str] = &[');
  for (final function in functions) {
    if (_transactionControl.contains(function.name)) continue;
    out.writeln('"${function.name}",');
  }
  out.writeln('];');
  return out.toString();
}

// --- Dart ---

String _dartType(String rustType) => switch (rustType) {
  'i64' => 'int',
  'Option<i64>' => 'int?',
  'String' => 'String',
  'Option<String>' => 'String?',
  'bool' => 'bool',
  'Vec<String>' => 'List<String>',
  'Vec<i64>' => 'List<int>',
  '()' => 'void',
  _ => throw FormatException('未支持的 Rust 类型：$rustType'),
};

String _buildDart(List<_Function> functions) {
  final out = StringBuffer()
    ..writeln('// 由 `script/codegen/db_rpc_generate.dart` 生成，请勿手改。')
    ..writeln()
    ..writeln('/// 数据库 Rust API 的远端版本：签名与 `src/rust/api/database.dart` 一致，')
    ..writeln('/// 由 `breeze-server` 执行同一份 `breeze_core::db::repos`。')
    ..writeln('library;')
    ..writeln()
    ..writeln("import 'package:zephyr/network/server/db_rpc_client.dart';");
  for (final function in functions) {
    final type = _dartType(function.returnType);
    final handle = function.params.firstWhere((param) => param.isHandle);
    out
      ..writeln()
      ..writeln('Future<$type> ${_camel(function.name)}({');
    for (final param in function.params) {
      final dartType = _dartType(param.rustType);
      final required = dartType.endsWith('?') ? '' : 'required ';
      out.writeln('$required$dartType ${_camel(param.name)},');
    }
    final call = switch (type) {
      'String' => 'dbRpcText',
      'String?' => 'dbRpcOptionalText',
      'void' => 'dbRpcVoid',
      'int' => 'dbRpcInt',
      'List<String>' => 'dbRpcStrings',
      'List<int>' => 'dbRpcInts',
      _ => throw FormatException('未支持的返回类型：$type'),
    };
    out.writeln(
      "}) => $call('${function.name}', ${_camel(handle.name)}, "
      '<String, Object?>{',
    );
    for (final param in function.params) {
      if (param.isHandle) continue;
      final name = _camel(param.name);
      out.writeln("'$name': $name,");
    }
    out.writeln('});');
  }
  return out.toString();
}

String _formatRust(String source) =>
    _formatWith('rustfmt', <String>['--edition', '2024'], source, '.rs');

String _formatDart(String source) => _formatWith(
  Platform.resolvedExecutable.contains('dart')
      ? Platform.resolvedExecutable
      : 'dart',
  <String>['format'],
  source,
  '.dart',
);

/// 借临时文件格式化：产物必须与 `cargo fmt` / `dart format` 的结果逐字节一致。
String _formatWith(
  String executable,
  List<String> arguments,
  String source,
  String extension,
) {
  // Dart 的格式风格取决于所在 package 的语言版本，临时文件要放在工程内。
  final dir = Directory('.dart_tool').existsSync()
      ? Directory('.dart_tool').createTempSync('db_rpc_')
      : Directory.systemTemp.createTempSync('db_rpc_');
  try {
    final file = File('${dir.path}/output$extension')
      ..writeAsStringSync(source);
    final result = Process.runSync(executable, <String>[
      ...arguments,
      file.path,
    ]);
    if (result.exitCode != 0) {
      throw ProcessException(executable, arguments, '${result.stderr}');
    }
    return file.readAsStringSync();
  } finally {
    dir.deleteSync(recursive: true);
  }
}
