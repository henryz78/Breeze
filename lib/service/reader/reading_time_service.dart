import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:zephyr/database/plugin_config.dart';
import 'package:zephyr/main.dart';

/// 一天里看了什么：漫画的 uniqueKey → 章节 id → 毫秒。
typedef DayReading = Map<String, Map<String, int>>;

/// 每天看了哪些漫画、各看了多久。
///
/// 复用插件配置表（按 [_configName] 存一行），不用给数据库加表。
/// 云同步只处理真正的插件，这份数据不同步，但会随完整备份导出。
///
/// 每次启动应用用自己的键 `日期/随机编号`，写入的总是这次启动以来的累计：
/// 不必先读再加，所以多台设备同时看不会互相覆盖，断网时的写入晚些补交也不会重复。
class ReadingTimeStore {
  static const String _configName = 'breeze.reading_time';

  final String _session = Random().nextInt(1 << 31).toRadixString(36);
  final Map<String, DayReading> _days = {};

  static String dayKey(DateTime time) {
    final local = time.toLocal();
    final month = local.month.toString().padLeft(2, '0');
    final day = local.day.toString().padLeft(2, '0');
    return '${local.year}-$month-$day';
  }

  /// 全部日期。只记了总时长的旧数据，漫画和章节都是空字符串。
  static Future<Map<String, DayReading>> loadAll() async {
    final text = await loadPluginConfigValueJson(_configName, '', '{}');
    final value = (jsonDecode(text) as Map)['value'];
    final days = <String, DayReading>{};
    if (value is! Map) return days;
    for (final MapEntry(:key, value: reading) in value.entries) {
      final day = days[key.toString().split('/').first] ??= {};
      if (reading is num) {
        _add(day, '', '', reading.toInt());
      } else if (reading is Map) {
        for (final MapEntry(key: comic, value: chapters) in reading.entries) {
          if (chapters is! Map) continue;
          for (final MapEntry(key: chapter, value: time) in chapters.entries) {
            if (time is num) _add(day, '$comic', '$chapter', time.toInt());
          }
        }
      }
    }
    return days;
  }

  Future<void> add(String day, DayReading reading) async {
    final total = <String, Map<String, int>>{};
    _merge(total, _days[day] ?? const {});
    _merge(total, reading);
    await savePluginConfigValue(_configName, '$day/$_session', total);
    // 写入成功才算数，失败时调用方会带着同一段时间再来。
    _days[day] = total;
  }

  static void _merge(DayReading day, DayReading added) {
    for (final MapEntry(key: comic, value: chapters) in added.entries) {
      chapters.forEach((chapter, time) => _add(day, comic, chapter, time));
    }
  }

  static void _add(DayReading day, String comic, String chapter, int time) =>
      (day[comic] ??= {}).update(
        chapter,
        (value) => value + time,
        ifAbsent: () => time,
      );
}

/// 累计阅读器打开期间真正在看的时间。
class ReadingTimeTracker {
  ReadingTimeTracker({Future<void> Function(String, DayReading)? save})
    : _save = save ?? ReadingTimeStore().add;

  /// 两次计时相隔更久，说明标签页被冻结或电脑休眠过，这一段不算。
  static const Duration maxStep = Duration(seconds: 5);

  /// 停在同一页超过这么久，视为人已离开。
  static const Duration idleLimit = Duration(minutes: 5);

  static const Duration flushInterval = Duration(seconds: 30);

  final Future<void> Function(String day, DayReading reading) _save;

  DateTime? _lastTick;
  DateTime? _lastWrite;
  DateTime? _positionSince;
  Object? _position;

  /// 尚未保存的时长，按日期分开。
  Map<String, DayReading> _pending = {};
  Future<void> _writes = Future<void>.value();

  /// 由阅读器定时调用；[visible] 为页面是否在前台，[comic] 为漫画的 uniqueKey。
  void tick({
    required DateTime now,
    required bool visible,
    required String comic,
    required String chapter,
    required int page,
  }) {
    if (!visible) {
      if (_lastTick != null) unawaited(flush());
      return;
    }
    final position = (comic, chapter, page);
    if (position != _position || _positionSince == null) {
      _position = position;
      _positionSince = now;
    }
    if (now.difference(_lastWrite ??= now) >= flushInterval) {
      _lastWrite = now;
      unawaited(_write());
    }
    final last = _lastTick;
    _lastTick = now;
    if (last == null) return;

    final step = now.difference(last);
    if (step.isNegative || step > maxStep) {
      _positionSince = now;
      return;
    }
    if (now.difference(_positionSince!) > idleLimit) return;
    ReadingTimeStore._add(
      _pending[ReadingTimeStore.dayKey(now)] ??= {},
      comic,
      chapter,
      step.inMilliseconds,
    );
  }

  /// 暂停计时并写入尚未保存的时长。
  Future<void> flush() {
    _lastTick = null;
    _lastWrite = null;
    _positionSince = null;
    return _write();
  }

  Future<void> _write() {
    if (_pending.isEmpty) return _writes;
    final batch = _pending;
    _pending = {};
    return _writes = _writes.then((_) async {
      for (final entry in batch.entries) {
        try {
          await _save(entry.key, entry.value);
        } catch (e, s) {
          logger.w('保存阅读时长失败', error: e, stackTrace: s);
          // 放回去，下次一起写。
          ReadingTimeStore._merge(_pending[entry.key] ??= {}, entry.value);
        }
      }
    });
  }
}
