import 'dart:convert';
import 'dart:typed_data';

import 'package:zephyr/database/plugin_config.dart';
import 'package:zephyr/page/search_result/models/unified_plugin_search.dart';
import 'package:zephyr/util/json/json_value.dart';
import 'package:zephyr/widgets/comic_entry/models/unified_comic_list_item_mapper.dart';
import 'package:zephyr/widgets/comic_simplify_entry/comic_simplify_entry_info.dart';

/// 服务器是否配置了 AI；由登录状态接口告知，没有配置时不显示入口。
bool aiFindAvailable = false;

/// 用户的长期偏好，每行一条；AI 听到会自己记，用户也可以改。
///
/// 服务器用同一个名字读写，见 `ai_taste.rs`；会随完整备份导出。
abstract final class AiTaste {
  static const String _configName = 'breeze.ai_taste';

  static Future<String> load() async {
    final text = await loadPluginConfigValueJson(_configName, 'notes', '');
    return '${(jsonDecode(text) as Map)['value'] ?? ''}';
  }

  static Future<void> save(String notes) =>
      savePluginConfigValue(_configName, 'notes', notes.trim());
}

/// 推荐的一部漫画。
class AiFindPick {
  const AiFindPick({
    required this.comic,
    required this.reason,
    this.tags = const [],
  });

  final ComicSimplifyEntryInfo comic;
  final String reason;

  /// 漫画源里的真实标签；只有按标签找时才有。
  final List<String> tags;
}

/// 一问一答。
class AiFindTurn {
  AiFindTurn({required this.text, this.image});

  final String text;
  final Uint8List? image;

  /// 正在做的搜索，按先后排列。
  final List<({String tool, String query})> steps = [];
  String? reply;
  List<AiFindPick> picks = const [];

  /// 这次新记住的长期偏好，没有时为空。
  String remembered = '';
  String? error;

  bool get isRunning => reply == null && error == null;

  void restart() {
    steps.clear();
    error = null;
  }

  /// 处理服务器推来的一条事件。
  void apply(Map<String, dynamic> event) {
    switch (event['type']) {
      case 'step':
        steps.add((tool: '${event['tool']}', query: '${event['query']}'));
      case 'error':
        error = '${event['message']}';
      case 'result':
        final result = asJsonMap(event['result']);
        picks = [
          for (final pick in asJsonList(result['picks']).map(asJsonMap))
            AiFindPick(
              comic: unifiedComicFromPluginSearchItem(
                UnifiedPluginSearchItem.fromMap(asJsonMap(pick['item'])),
                '${pick['source']}',
              ).toSimplifyEntryInfo(),
              reason: '${pick['reason']}',
              tags: [for (final tag in asJsonList(pick['tags'])) '$tag'],
            ),
        ];
        remembered = '${result['remembered'] ?? ''}';
        reply = '${result['reply']}';
    }
  }
}

/// 发给服务器的对话：[current] 之前有结果的问答，加上 [current] 本身。
List<Map<String, dynamic>> aiFindMessages(
  List<AiFindTurn> turns,
  AiFindTurn current,
) {
  Map<String, dynamic> question(AiFindTurn turn) => {
    'role': 'user',
    'text': turn.text,
    if (turn.image case final image?)
      'image': 'data:${_imageType(image)};base64,${base64Encode(image)}',
  };
  return [
    for (final turn in turns.takeWhile((turn) => turn != current))
      if (turn.reply case final reply?) ...[
        question(turn),
        {
          'role': 'assistant',
          // 带上书名，接着说「换一批」「不要这部」时它才知道指什么。
          'text': [
            reply,
            for (final pick in turn.picks) '《${pick.comic.title}》',
          ].join('\n'),
        },
      ],
    question(current),
  ];
}

/// [current] 之前已经推荐过的漫画，继续找时服务器会跳过。
List<Map<String, String>> aiFindShown(
  List<AiFindTurn> turns,
  AiFindTurn current,
) => [
  for (final turn in turns.takeWhile((turn) => turn != current))
    for (final pick in turn.picks)
      {'source': pick.comic.from, 'id': pick.comic.id},
];

/// 看文件开头判断格式：浏览器给的类型可能为空，后缀也可能是错的。
String _imageType(Uint8List bytes) => switch (bytes.firstOrNull) {
  0x89 => 'image/png',
  0x47 => 'image/gif',
  0x52 => 'image/webp',
  _ => 'image/jpeg',
};
