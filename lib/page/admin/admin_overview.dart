import 'package:zephyr/util/json/json_value.dart';

/// 能在管理页面修改的服务器设置；名称是对应的环境变量，见 `breeze-server` 的 `config.rs`。
enum AdminOption {
  aiBaseUrl('BREEZE_AI_BASE_URL'),
  aiModel('BREEZE_AI_MODEL'),
  aiKey('BREEZE_AI_KEY', isSecret: true),
  aiExtraBody('BREEZE_AI_EXTRA_BODY'),
  tavilyKey('BREEZE_TAVILY_KEY', isSecret: true),
  downloadTarget('BREEZE_DOWNLOAD_TARGET'),
  cacheLimit('BREEZE_CACHE_LIMIT_MB');

  const AdminOption(this.envName, {this.isSecret = false});

  final String envName;

  /// 密钥只能替换，服务器不会返回内容。
  final bool isSecret;
}

/// 一项设置现在的情况。
typedef AdminOptionState = ({bool filled, bool edited, String value});

typedef AdminSpace = ({int used, int total});

typedef AdminSession = ({
  String id,
  String device,
  String ip,
  DateTime lastSeenAt,
  bool isCurrent,
});

typedef AdminError = ({DateTime at, String message, int count});

/// 一天的 AI 用量。
typedef AiUsageDay = ({DateTime day, int calls, int failures, int tokens});

/// `GET /api/v1/admin`
class AdminOverview {
  AdminOverview.fromJson(Map<String, dynamic> json, {DateTime? now})
    : uptime = Duration(seconds: intFromDynamic(json['uptimeSecs'])),
      memory = _space(json['memory']),
      disk = _space(json['disk']),
      options = parseOptions(asJsonMap(json['settings'])),
      aiUsage = _dailyUsage(json['aiUsage'], now ?? DateTime.now()),
      sessions = [
        for (final item in asJsonListOfMaps(json['sessions']))
          (
            id: stringFromDynamic(item['id']),
            device: stringFromDynamic(item['device']),
            ip: stringFromDynamic(item['ip']),
            lastSeenAt: _time(item['lastSeenAt']),
            isCurrent: item['current'] == true,
          ),
      ],
      errors = [
        for (final item in asJsonListOfMaps(json['errors']))
          (
            at: _time(item['at']),
            message: stringFromDynamic(item['message']),
            count: intFromDynamic(item['count']),
          ),
      ];

  final Duration uptime;

  /// 服务器不是 Linux 时读不到。
  final AdminSpace? memory;
  final AdminSpace? disk;
  final Map<AdminOption, AdminOptionState> options;

  /// 最近 7 天，今天在前。
  final List<AiUsageDay> aiUsage;
  final List<AdminSession> sessions;
  final List<AdminError> errors;

  static Map<AdminOption, AdminOptionState> parseOptions(
    Map<String, dynamic> json,
  ) => {
    for (final option in AdminOption.values)
      if (json[option.envName] case final Map<dynamic, dynamic> state)
        option: (
          filled: state['filled'] == true,
          edited: state['edited'] == true,
          value: stringFromDynamic(state['value']),
        ),
  };
}

DateTime _time(dynamic milliseconds) =>
    DateTime.fromMillisecondsSinceEpoch(intFromDynamic(milliseconds));

AdminSpace? _space(dynamic json) => json is Map
    ? (
        used: intFromDynamic(json['usedBytes']),
        total: intFromDynamic(json['totalBytes']),
      )
    : null;

/// 服务器按小时记录，这里按本机时区合并成每天。
List<AiUsageDay> _dailyUsage(dynamic json, DateTime now) {
  final hours = asJsonListOfMaps(json);
  return List.generate(7, (index) {
    final day = DateTime(now.year, now.month, now.day - index);
    final next = DateTime(now.year, now.month, now.day - index + 1);
    var calls = 0, failures = 0, tokens = 0;
    for (final hour in hours) {
      final time = _time(hour['hour']);
      if (time.isBefore(day) || !time.isBefore(next)) continue;
      calls += intFromDynamic(hour['calls']);
      failures += intFromDynamic(hour['failures']);
      tokens += intFromDynamic(hour['inputTokens']);
      tokens += intFromDynamic(hour['outputTokens']);
    }
    return (day: day, calls: calls, failures: failures, tokens: tokens);
  });
}

/// 从 `User-Agent` 里认出系统和浏览器，如 `Windows · Edge`；认不出时返回空字符串。
String deviceNameOf(String userAgent) {
  // 顺序有讲究：Edge 等浏览器也带 Chrome 字样，安卓也带 Linux 字样。
  String find(Map<String, String> names) {
    for (final MapEntry(:key, :value) in names.entries) {
      if (userAgent.contains(key)) return value;
    }
    return '';
  }

  final system = find(const {
    'iPhone': 'iPhone',
    'iPad': 'iPad',
    'Android': 'Android',
    'Windows': 'Windows',
    'Mac OS X': 'Mac',
    'Linux': 'Linux',
  });
  final browser = find(const {
    'Edg': 'Edge',
    'OPR/': 'Opera',
    'Firefox/': 'Firefox',
    'FxiOS/': 'Firefox',
    'Chrome/': 'Chrome',
    'CriOS/': 'Chrome',
    'Safari/': 'Safari',
    'Dart/': 'App',
  });
  return [system, browser].where((name) => name.isNotEmpty).join(' · ');
}
