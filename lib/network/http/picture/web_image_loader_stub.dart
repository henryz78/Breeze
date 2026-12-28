import 'dart:typed_data';

Future<void> loadWebImage(String url) =>
    throw UnsupportedError('loadWebImage is only available in the browser');

Future<Uint8List> readWebImageHead(String url, int length) =>
    throw UnsupportedError('readWebImageHead is only available in the browser');
