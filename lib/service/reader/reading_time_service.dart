import 'dart:async';
import 'dart:convert';

import 'package:zephyr/database/plugin_config.dart';
import 'package:zephyr/main.dart';

/// 每天阅读时长的存取，单位毫秒。
///
/// 复用插件配置表（按 [_configName] 存一行，每天一个键），不用给数据库加表。
/// 云同步只处理真正的插件，这份数据不同步，但会随完整备份导出。
abstract final class ReadingTimeStore {
  static const String _configName = 'breeze.reading_time';

  static String dayKey(DateTime time) {
    final local = time.toLocal();
    final month = local.month.toString().padLeft(2, '0');
    final day = local.day.toString().padLeft(2, '0');
    return '${local.year}-$month-$day';
  }

  static Future<Map<String, int>> loadAll() async {
    final value = await _load('', '{}');
    return {
      if (value is Map)
        for (final entry in value.entries)
          if (entry.value is num)
            entry.key.toString(): (entry.value as num).toInt(),
    };
  }

  // shortcut: 先读后写，两台设备同一瞬间写入会丢掉其中一次（最多约半分钟），
  // 需要精确累计时再改成服务端原子累加。
  static Future<void> add(String day, int milliseconds) async {
    final current = await _load(day, '0');
    await savePluginConfigValue(
      _configName,
      day,
      (current is num ? current.toInt() : 0) + milliseconds,
    );
  }

  static Future<dynamic> _load(String key, String fallback) async {
    final text = await loadPluginConfigValueJson(_configName, key, fallback);
    return (jsonDecode(text) as Map)['value'];
  }
}

/// 累计阅读器打开期间真正在看的时间。
class ReadingTimeTracker {
  ReadingTimeTracker({this.save = ReadingTimeStore.add});

  /// 两次计时相隔更久，说明标签页被冻结或电脑休眠过，这一段不算。
  static const Duration maxStep = Duration(seconds: 5);

  /// 停在同一页超过这么久，视为人已离开。
  static const Duration idleLimit = Duration(minutes: 5);

  static const Duration flushInterval = Duration(seconds: 30);

  final Future<void> Function(String day, int milliseconds) save;

  DateTime? _lastTick;
  DateTime? _lastWrite;
  DateTime? _positionSince;
  Object? _position;
  Map<String, int> _pending = {};
  Future<void> _writes = Future<void>.value();

  /// 由阅读器定时调用；[visible] 为页面是否在前台，[position] 为当前页。
  void tick({
    required DateTime now,
    required bool visible,
    required Object position,
  }) {
    if (!visible) {
      if (_lastTick != null) unawaited(flush());
      return;
    }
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
    _pending.update(
      ReadingTimeStore.dayKey(now),
      (value) => value + step.inMilliseconds,
      ifAbsent: () => step.inMilliseconds,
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
          await save(entry.key, entry.value);
        } catch (e, s) {
          logger.w('保存阅读时长失败', error: e, stackTrace: s);
          // 放回去，下次一起写。
          _pending.update(
            entry.key,
            (value) => value + entry.value,
            ifAbsent: () => entry.value,
          );
        }
      }
    });
  }
}
