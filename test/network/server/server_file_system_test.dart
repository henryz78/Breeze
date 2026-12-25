import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_file_system.dart';
import 'package:zephyr/network/server/server_session.dart';

void main() {
  final requests = <http.Request>[];
  late http.Response Function(http.Request request) respond;

  http.Response json(Object? value) => http.Response(jsonEncode(value), 200);

  setUp(() {
    requests.clear();
    ServerSession.instance.attach(
      baseUrl: 'http://server',
      client: BreezeServerClient(
        baseUrl: 'http://server',
        httpClient: MockClient((request) async {
          requests.add(request);
          return respond(request);
        }),
      ),
    );
    ServerFileSystem.install();
  });

  tearDown(() async {
    IOOverrides.global = null;
    await ServerSession.instance.disconnect();
  });

  test('File 与 Directory 的操作转发到服务端', () async {
    respond = (_) => json({
      'entry': {
        'path': '/cache/a.txt',
        'type': 'file',
        'size': 3,
        'modified': 5,
      },
    });
    final file = File('/cache/a.txt');
    expect(await file.exists(), isTrue);
    expect(await Directory('/cache/a.txt').exists(), isFalse);
    expect(await FileSystemEntity.isFile('/cache/a.txt'), isTrue);
    expect(await file.length(), 3);
    expect(file.parent.path, '/cache');
    expect(requests.first.url.path, '/api/v1/files/stat');
    expect(jsonDecode(requests.first.body), {'path': '/cache/a.txt'});

    requests.clear();
    respond = (_) => json({});
    final copy = await file.copy('/downloads/b.txt');
    expect(copy.path, '/downloads/b.txt');
    await Directory('/cache/d').delete(recursive: true);
    expect(jsonDecode(requests[0].body), {
      'path': '/cache/a.txt',
      'to': '/downloads/b.txt',
    });
    expect(requests[1].url.path, '/api/v1/files/delete');
    expect(jsonDecode(requests[1].body), {
      'path': '/cache/d',
      'recursive': true,
    });
  });

  test('读写内容', () async {
    respond = (request) => request.method == 'PUT'
        ? http.Response('', 204)
        : http.Response.bytes(utf8.encode('内容'), 200);
    final file = File('/cache/名字 1.txt');
    await file.writeAsString('内容');
    expect(requests.last.url.queryParameters['path'], '/cache/名字 1.txt');
    expect(utf8.decode(requests.last.bodyBytes), '内容');
    expect(await file.readAsString(), '内容');
    await file.openRead(2, 10).drain<void>();
    expect(requests.last.url.queryParameters['offset'], '2');
    expect(requests.last.url.queryParameters['length'], '8');
  });

  test('列目录区分文件与子目录', () async {
    respond = (_) => json({
      'entries': [
        {'path': '/cache/d', 'type': 'directory', 'size': 0, 'modified': 0},
        {'path': '/cache/d/1.jpg', 'type': 'file', 'size': 1, 'modified': 0},
      ],
    });
    final found = await Directory('/cache').list(recursive: true).toList();
    expect(found[0], isA<Directory>());
    expect(found[1], isA<File>());
    expect(found[1].path, '/cache/d/1.jpg');
  });

  test('服务端错误换成 dart:io 的异常', () async {
    respond = (request) {
      final missing = request.url.path.endsWith('/content');
      return http.Response(
        jsonEncode({
          'error': {'message': 'nope'},
        }),
        missing ? 404 : 409,
      );
    };
    await expectLater(
      File('/cache/a').readAsBytes(),
      throwsA(isA<PathNotFoundException>()),
    );
    await expectLater(
      File('/cache/a').rename('/cache/b'),
      throwsA(isA<FileSystemException>()),
    );
  });

  test('文件不存在时 length 抛 PathNotFoundException', () async {
    respond = (_) => json({'entry': null});
    expect(await File('/cache/a').exists(), isFalse);
    await expectLater(
      File('/cache/a').length(),
      throwsA(isA<PathNotFoundException>()),
    );
  });
}
