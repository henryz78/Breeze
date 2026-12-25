Future<List<String>> pickFilesToServer({
  required String directory,
  Iterable<String> extensions = const <String>[],
  bool multiple = false,
  String? fileName,
}) => throw UnsupportedError('only available in the browser');

Future<String?> pickDirectoryToServer({required String directory}) =>
    throw UnsupportedError('only available in the browser');
