import 'dart:convert';
import 'dart:typed_data';

import 'package:uuid/uuid.dart';
import 'package:zephyr/database/plugin_config.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/main.dart' show database;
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

/// 对话页选的模型和思考开关，换设备后还在。
class AiFindOptions {
  const AiFindOptions({this.model = '', this.thinking = false});

  static const String _configName = 'breeze.ai_find';

  /// 为空时用默认的模型。
  final String model;
  final bool thinking;

  static Future<AiFindOptions> load() async {
    final text = await loadPluginConfigValueJson(_configName, 'options', '{}');
    final options = asJsonMap((jsonDecode(text) as Map)['value']);
    return AiFindOptions(
      model: '${options['model'] ?? ''}',
      thinking: options['thinking'] == true,
    );
  }

  Future<void> save() => savePluginConfigValue(_configName, 'options', {
    'model': model,
    'thinking': thinking,
  });
}

/// 推荐的一部漫画。
class AiFindPick {
  const AiFindPick({
    required this.comic,
    required this.reason,
    this.tags = const [],
    this.others = const [],
  });

  factory AiFindPick.fromJson(Map<String, dynamic> json) => AiFindPick(
    comic: ComicSimplifyEntryInfo.fromJson(asJsonMap(json['comic'])),
    reason: '${json['reason']}',
    tags: [for (final tag in asJsonList(json['tags'])) '$tag'],
    others: [
      for (final other in asJsonListOfMaps(json['others']))
        (
          comic: ComicSimplifyEntryInfo.fromJson(asJsonMap(other['comic'])),
          tags: [for (final tag in asJsonList(other['tags'])) '$tag'],
        ),
    ],
  );

  final ComicSimplifyEntryInfo comic;
  final String reason;

  /// 漫画源里的真实标签；只有按标签找时才有。
  final List<String> tags;

  /// 同一部漫画的其他版本，可能在别的漫画源；`tags` 是与这一部不一样的标签。
  final List<({ComicSimplifyEntryInfo comic, List<String> tags})> others;

  Map<String, dynamic> toJson() => {
    'comic': comic.toJson(),
    'reason': reason,
    'tags': tags,
    'others': [
      for (final other in others)
        {'comic': other.comic.toJson(), 'tags': other.tags},
    ],
  };
}

/// 一问一答。
class AiFindTurn {
  AiFindTurn({required this.text, this.image});

  AiFindTurn.fromJson(Map<String, dynamic> json)
    : text = '${json['text']}',
      image = null,
      reply = '${json['reply']}',
      summarized = json['summarized'] == true,
      picks = [
        for (final pick in asJsonListOfMaps(json['picks']))
          AiFindPick.fromJson(pick),
      ];

  final String text;
  final Uint8List? image;

  /// 正在做的搜索，按先后排列。
  final List<({String tool, String query})> steps = [];
  String? reply;
  List<AiFindPick> picks = const [];

  /// 这次新记住的长期偏好，没有时为空。
  String remembered = '';
  String? error;

  /// 已经压缩进摘要，不再发给 AI。
  bool summarized = false;

  /// 给 AI 看的回答：带上推荐的编号、理由和卡片上的资料，用户说「第二部」「换一批」时才知道指什么。
  String get answer => [
    if (reply case final reply? when reply.isNotEmpty) reply,
    for (final (index, pick) in picks.indexed)
      [
        '${index + 1}. 《${pick.comic.title}》${pick.reason}',
        if ([...pick.comic.metadata, ...pick.tags.take(10)] case final info
            when info.isNotEmpty)
          '（${info.join('、')}）',
      ].join(),
  ].join('\n');

  /// 图片太大，不保存，只留下发过图片的记号。
  Map<String, dynamic> toJson() => {
    'text': image == null ? text : '[${t.aiFind.image}] $text'.trim(),
    'reply': reply,
    'summarized': summarized,
    'picks': [for (final pick in picks) pick.toJson()],
  };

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
              comic: _comicOf(pick),
              reason: '${pick['reason']}',
              tags: [for (final tag in asJsonList(pick['tags'])) '$tag'],
              others: [
                for (final other in asJsonListOfMaps(pick['others']))
                  (
                    comic: _comicOf(other),
                    tags: [
                      for (final tag in asJsonList(other['tags'])) '$tag',
                    ],
                  ),
              ],
            ),
        ];
        remembered = '${result['remembered'] ?? ''}';
        reply = '${result['reply']}';
    }
  }

  static ComicSimplifyEntryInfo _comicOf(Map<String, dynamic> found) =>
      unifiedComicFromPluginSearchItem(
        UnifiedPluginSearchItem.fromMap(asJsonMap(found['item'])),
        '${found['source']}',
      ).toSimplifyEntryInfo();
}

/// 对话记录里的一项。
typedef AiFindChatInfo = ({String id, String title, DateTime time});

/// 一段对话，存在服务器上，刷新网页或换设备后可以接着聊；会随完整备份导出。
class AiFindChat {
  AiFindChat({String? sessionId, this.summary = '', List<AiFindTurn>? turns})
    : sessionId = sessionId ?? const Uuid().v4(),
      turns = turns ?? [];

  /// 对话目录：键是 [sessionId]，每次只改自己那一项，几台设备同时用也不会互相覆盖。
  static const String _listName = 'breeze.ai_chats';

  /// 每段对话单独存，显示目录时不用全部读出来。
  static String _nameOf(String sessionId) => 'breeze.ai_chat.$sessionId';

  final String sessionId;
  final List<AiFindTurn> turns;

  /// 较早的对话太长时，由服务器压缩成的摘要。
  String summary;

  /// 存着的对话，最近聊过的在前。
  static Future<List<AiFindChatInfo>> list() async {
    final text = await loadPluginConfigValueJson(_listName, '', '{}');
    final chats = asJsonMap((jsonDecode(text) as Map)['value']);
    return [
      for (final MapEntry(key: id, :value) in chats.entries)
        // 删掉的留下空值。
        if (value is Map)
          (
            id: id,
            title: '${value['title']}',
            time: DateTime.fromMillisecondsSinceEpoch(
              intFromDynamic(value['time']),
            ),
          ),
    ]..sort((a, b) => b.time.compareTo(a.time));
  }

  static Future<AiFindChat> load(String sessionId) async {
    final name = _nameOf(sessionId);
    final text = await loadPluginConfigValueJson(name, 'chat', '{}');
    final chat = asJsonMap((jsonDecode(text) as Map)['value']);
    return AiFindChat(
      sessionId: sessionId,
      summary: '${chat['summary'] ?? ''}',
      turns: [
        for (final turn in asJsonListOfMaps(chat['turns']))
          AiFindTurn.fromJson(turn),
      ],
    );
  }

  /// 还没有得到过回答的对话不保存。
  Future<void> save() async {
    final saved = [
      for (final turn in turns)
        if (turn.reply != null) turn.toJson(),
    ];
    if (saved.isEmpty) return;
    await savePluginConfigValue(_nameOf(sessionId), 'chat', {
      'summary': summary,
      'turns': saved,
    });
    final title = '${saved.first['text']}'.runes.take(60);
    await savePluginConfigValue(_listName, sessionId, {
      'title': String.fromCharCodes(title),
      'time': DateTime.now().millisecondsSinceEpoch,
    });
  }

  static Future<void> delete(String sessionId) async {
    await database.plugins.removeConfigByName(_nameOf(sessionId));
    await savePluginConfigValue(_listName, sessionId, null);
  }

  /// [current] 之前要原样发给 AI 的问答。
  Iterable<AiFindTurn> _before(AiFindTurn current) => turns
      .takeWhile((turn) => turn != current)
      .where((turn) => !turn.summarized && turn.answer.isNotEmpty);

  /// 发给服务器的对话：[current] 之前有结果的问答，加上 [current] 本身。
  List<Map<String, dynamic>> messages(AiFindTurn current) {
    Map<String, dynamic> question(AiFindTurn turn) => {
      'role': 'user',
      'text': turn.text,
      if (turn.image case final image?)
        'image': 'data:${_imageType(image)};base64,${base64Encode(image)}',
    };
    return [
      for (final turn in _before(current)) ...[
        question(turn),
        {'role': 'assistant', 'text': turn.answer},
      ],
      question(current),
    ];
  }

  /// [current] 之前已经推荐过的漫画，继续找时服务器会跳过。
  List<Map<String, String>> shown(AiFindTurn current) => [
    for (final turn in turns.takeWhile((turn) => turn != current))
      for (final pick in turn.picks)
        for (final comic in [
          pick.comic,
          for (final other in pick.others) other.comic,
        ])
          {'source': comic.from, 'id': comic.id},
  ];

  /// 处理查找 [current] 时服务器推来的一条事件。
  void apply(AiFindTurn current, Map<String, dynamic> event) {
    if (event['type'] != 'summary') return current.apply(event);
    summary = '${event['text']}';
    // 一问一答是两条。
    final count = (event['messages'] as num) ~/ 2;
    for (final turn in _before(current).take(count).toList()) {
      turn.summarized = true;
    }
  }
}

/// 看文件开头判断格式：浏览器给的类型可能为空，后缀也可能是错的。
String _imageType(Uint8List bytes) => switch (bytes.firstOrNull) {
  0x89 => 'image/png',
  0x47 => 'image/gif',
  0x52 => 'image/webp',
  _ => 'image/jpeg',
};
