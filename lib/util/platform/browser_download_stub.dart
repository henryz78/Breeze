import 'dart:typed_data';

void downloadFromUrl(String url) =>
    throw UnsupportedError('downloadFromUrl is only available in the browser');

bool get hasBrowserLibrary => false;

void listenBrowserLibrary(void Function(String event) onEvent) {}

Future<bool> exportFromBrowserLibrary(String source, String comicId) async =>
    false;

void downloadBytes(Uint8List bytes, String fileName) =>
    throw UnsupportedError('downloadBytes is only available in the browser');
