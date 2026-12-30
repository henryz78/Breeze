import 'dart:typed_data';

void downloadFromUrl(String url) =>
    throw UnsupportedError('downloadFromUrl is only available in the browser');

bool saveToOfflineShelf(Map<String, Object?> request) => false;

bool get hasOfflineShelf => false;

void openOfflineShelf() {}

void downloadBytes(Uint8List bytes, String fileName) =>
    throw UnsupportedError('downloadBytes is only available in the browser');
