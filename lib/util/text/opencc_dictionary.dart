/// OpenCC 词典转换的纯 Dart 实现，供没有本地 Rust 的 Web 端使用。
///
/// 算法与 Rust 侧的 `ferrous-opencc` 一致：每一步在一组词典里取最长前缀匹配，
/// 长度相同时靠前的词典优先，没有匹配的字符原样保留。词典是 OpenCC 的原始文本
/// （Apache-2.0），放在 `web/opencc/`。
library;

/// 应用用到的转换配置：每个元素是一步转换，内层是该步的词典组。
const Map<String, List<List<String>>> openccConfigs =
    <String, List<List<String>>>{
      'jp2t.json': <List<String>>[
        <String>[
          'JPShinjitaiPhrases',
          'JPShinjitaiCharacters',
          'JPVariantsRev',
        ],
      ],
      'tw2sp.json': <List<String>>[
        <String>['TWPhrasesRev', 'TWVariantsRevPhrases', 'TWVariantsRev'],
        <String>['TSPhrases', 'TSCharacters'],
      ],
      's2twp.json': <List<String>>[
        <String>['STPhrases', 'STCharacters'],
        <String>['TWPhrases'],
        <String>['TWVariants'],
      ],
    };

/// 一步转换用到的词典组，合并成一张表。
class OpenccDictionary {
  OpenccDictionary._(this._entries, this._maxLengths);

  /// [sources] 是词典原文，每行 `键\t值1 值2`，取第一个值。
  factory OpenccDictionary.parse(Iterable<String> sources) {
    final entries = <String, String>{};
    final maxLengths = <int, int>{};
    for (final source in sources) {
      for (final line in source.split('\n')) {
        final tab = line.indexOf('\t');
        if (tab <= 0 || line.startsWith('#')) continue;
        final key = line.substring(0, tab);
        final values = line.substring(tab + 1).trimRight();
        final space = values.indexOf(' ');
        entries.putIfAbsent(
          key,
          () => space < 0 ? values : values.substring(0, space),
        );
        final head = key.codeUnitAt(0);
        if (key.length > (maxLengths[head] ?? 0)) {
          maxLengths[head] = key.length;
        }
      }
    }
    return OpenccDictionary._(entries, maxLengths);
  }

  final Map<String, String> _entries;

  /// 首个 UTF-16 码元 → 以它开头的最长键长，避免对每个位置都从最长键试起。
  final Map<int, int> _maxLengths;

  String convert(String text) {
    StringBuffer? output;
    var copied = 0;
    var index = 0;
    while (index < text.length) {
      final limit = _maxLengths[text.codeUnitAt(index)] ?? 0;
      var length = index + limit > text.length ? text.length - index : limit;
      String? value;
      for (; length > 0; length--) {
        value = _entries[text.substring(index, index + length)];
        if (value != null) break;
      }
      if (value == null) {
        index += 1;
        continue;
      }
      (output ??= StringBuffer())
        ..write(text.substring(copied, index))
        ..write(value);
      index += length;
      copied = index;
    }
    if (output == null) return text;
    return (output..write(text.substring(copied))).toString();
  }
}

/// 一个完整配置的转换器。
class OpenccConverter {
  const OpenccConverter(this._steps);

  final List<OpenccDictionary> _steps;

  /// 用 [loadDictionary] 读取 [config] 所需的词典并构造转换器。
  static Future<OpenccConverter> load(
    String config,
    Future<String> Function(String name) loadDictionary,
  ) async {
    final groups = openccConfigs[config];
    if (groups == null) {
      throw ArgumentError.value(config, 'config', 'unsupported OpenCC config');
    }
    return OpenccConverter(
      await Future.wait(
        groups.map(
          (names) async => OpenccDictionary.parse(
            await Future.wait(names.map(loadDictionary)),
          ),
        ),
      ),
    );
  }

  String convert(String text) =>
      _steps.fold(text, (value, step) => step.convert(value));
}
