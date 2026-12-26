import 'dart:async';
import 'dart:js_interop';

import 'package:path/path.dart' as p;
import 'package:web/web.dart' as web;
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/widgets/toast.dart';

const int _uploadConcurrency = 4;

/// 单次请求的大小：反向代理常限制请求体（Unikraft 为 8 MB），更大的文件分块传。
const int _chunkBytes = 4 * 1024 * 1024;

/// 选择文件并上传到服务端的 [directory]，返回服务端路径；用户取消时为空。
///
/// [fileName] 非空时用它作为保存的文件名（只用于单选）。
Future<List<String>> pickFilesToServer({
  required String directory,
  Iterable<String> extensions = const <String>[],
  bool multiple = false,
  String? fileName,
}) async {
  final input = web.HTMLInputElement()
    ..multiple = multiple
    ..accept = extensions
        .map((extension) {
          return extension.startsWith('.') ? extension : '.$extension';
        })
        .join(',');
  final files = await _pick(input);
  return _upload(directory, <(String, web.File)>[
    for (final file in files) (fileName ?? file.name, file),
  ]);
}

/// 选择文件夹并上传到 [directory] 下，返回该文件夹在服务端的路径。
Future<String?> pickDirectoryToServer({required String directory}) async {
  final input = web.HTMLInputElement()..webkitdirectory = true;
  final files = <(String, web.File)>[
    for (final file in await _pick(input))
      // 系统生成的隐藏文件（.DS_Store 等）没有用处。
      if (!file.name.startsWith('.')) (file.webkitRelativePath, file),
  ];
  if (files.isEmpty) return null;
  await _upload(directory, files);
  return p.join(directory, p.split(files.first.$1).first);
}

Future<List<web.File>> _pick(web.HTMLInputElement input) async {
  input
    ..type = 'file'
    ..style.display = 'none';
  // Safari 只对页面里的输入框触发事件。
  web.document.body!.append(input);
  final closed = Completer<void>();
  void close(web.Event _) {
    if (!closed.isCompleted) closed.complete();
  }

  input
    ..addEventListener('change', close.toJS)
    ..addEventListener('cancel', close.toJS)
    ..click();
  await closed.future;
  input.remove();
  final files = input.files;
  return <web.File>[
    for (var i = 0; i < (files?.length ?? 0); i++) files!.item(i)!,
  ];
}

Future<List<String>> _upload(
  String directory,
  List<(String, web.File)> files,
) async {
  if (files.isEmpty) return const <String>[];
  showInfoToast(t.web.uploading);
  final client = ServerSession.instance.requireClient;
  final paths = <String>[
    for (final (name, _) in files) p.join(directory, name),
  ];
  var next = 0;
  Future<void> worker() async {
    while (next < files.length) {
      final index = next++;
      try {
        await _uploadFile(client, paths[index], files[index].$2);
      } catch (_) {
        next = files.length;
        rethrow;
      }
    }
  }

  await Future.wait(<Future<void>>[
    for (var i = 0; i < _uploadConcurrency; i++) worker(),
  ]);
  return paths;
}

Future<void> _uploadFile(
  BreezeServerClient client,
  String path,
  web.File file,
) async {
  if (file.size <= _chunkBytes) return _put(client.fileContentUri(path), file);
  // 传完才改成正式名字，中途失败不会留下或覆盖出不完整的文件。
  final partial = '$path.part';
  try {
    for (var offset = 0; offset < file.size; offset += _chunkBytes) {
      await _put(
        client.fileContentUri(partial, offset: offset),
        file.slice(offset, offset + _chunkBytes),
      );
    }
    await client.runFileOperation('rename', <String, Object?>{
      'path': partial,
      'to': path,
    });
  } catch (_) {
    client.runFileOperation('delete', <String, Object?>{
      'path': partial,
    }).ignore();
    rethrow;
  }
}

/// 直接交给浏览器发送：内容从磁盘读取，不进内存。
Future<void> _put(Uri uri, web.Blob body) async {
  final response = await web.window
      .fetch(uri.toString().toJS, web.RequestInit(method: 'PUT', body: body))
      .toDart;
  if (!response.ok) {
    throw StateError(t.web.uploadFailed(status: response.status));
  }
}
