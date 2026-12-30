import 'package:flutter_test/flutter_test.dart';
import 'package:zephyr/database/plugin_config.dart';
import 'package:zephyr/service/reader/reading_time_service.dart';

import '../test_helper.dart';

void main() {
  group('ReadingTimeTracker', () {
    late List<(String, DayReading)> saved;
    late ReadingTimeTracker tracker;
    final start = DateTime(2026, 1, 1, 12);

    setUp(() {
      saved = [];
      tracker = ReadingTimeTracker(
        save: (day, reading) async => saved.add((day, reading)),
      );
    });

    /// 从 [from] 起每秒计一次，共 [seconds] 秒。
    void read(
      int seconds, {
      DateTime? from,
      bool visible = true,
      String chapter = 'c1',
      int Function(int second)? page,
    }) {
      for (var i = 0; i <= seconds; i++) {
        tracker.tick(
          now: (from ?? start).add(Duration(seconds: i)),
          visible: visible,
          comic: 's:a',
          chapter: chapter,
          page: page?.call(i) ?? 1,
        );
      }
    }

    int total() => [
      for (final (_, reading) in saved)
        for (final chapters in reading.values) ...chapters.values,
    ].fold(0, (sum, time) => sum + time);

    test('关闭阅读器时写入全部时长', () async {
      read(10);
      await tracker.flush();
      expect(saved, hasLength(1));
      expect(saved.single.$1, '2026-01-01');
      expect(saved.single.$2, {
        's:a': {'c1': 10000},
      });
    });

    test('每一章分开计', () async {
      read(10);
      read(5, from: start.add(const Duration(seconds: 11)), chapter: 'c2');
      await tracker.flush();
      expect(saved.single.$2, {
        's:a': {'c1': 10000, 'c2': 6000},
      });
    });

    test('阅读途中每 30 秒写一次', () async {
      read(65);
      await pumpEventQueue();
      expect(saved, hasLength(2));
      await tracker.flush();
      expect(total(), 65000);
    });

    test('页面在后台时不计时', () async {
      read(10);
      read(60, from: start.add(const Duration(seconds: 11)), visible: false);
      read(5, from: start.add(const Duration(seconds: 72)));
      await tracker.flush();
      expect(total(), 15000);
    });

    test('标签页冻结或电脑休眠的那段不算', () async {
      read(10);
      read(10, from: start.add(const Duration(hours: 3)));
      await tracker.flush();
      expect(total(), 20000);
    });

    test('停在同一页 5 分钟后停止，翻页后继续', () async {
      read(700, page: (i) => i < 600 ? 1 : 2);
      await tracker.flush();
      // 前 300 秒，加上从翻页那一秒起的 101 秒。
      expect(total(), 401000);
    });

    test('跨过零点时分别记到两天', () async {
      read(20, from: DateTime(2026, 1, 1, 23, 59, 50));
      await tracker.flush();
      expect(saved.map((e) => e.$1), ['2026-01-01', '2026-01-02']);
      expect(total(), 20000);
    });

    test('写入失败的时长留到下次', () async {
      var fail = true;
      tracker = ReadingTimeTracker(
        save: (day, reading) async {
          if (fail) throw StateError('offline');
          saved.add((day, reading));
        },
      );
      read(10);
      await tracker.flush();
      fail = false;
      await tracker.flush();
      expect(total(), 10000);
    });
  });

  group('ReadingTimeStore', () {
    setUpAll(TestDatabaseHelper.setUpTestDatabase);
    tearDownAll(TestDatabaseHelper.tearDownTestDatabase);

    test('同一天累加，两台设备互不覆盖，旧数据保留', () async {
      expect(await ReadingTimeStore.loadAll(), isEmpty);
      // 以前每天只存一个总数。
      await savePluginConfigValue('breeze.reading_time', '2026-01-01', 700);
      final phone = ReadingTimeStore();
      final computer = ReadingTimeStore();
      await phone.add('2026-01-01', {
        's:a': {'c1': 1000},
      });
      await computer.add('2026-01-01', {
        's:a': {'c1': 20},
      });
      await phone.add('2026-01-01', {
        's:a': {'c1': 500, 'c2': 3},
      });
      await phone.add('2026-01-02', {
        's:b': {'c1': 7},
      });
      expect(await ReadingTimeStore.loadAll(), {
        '2026-01-01': {
          '': {'': 700},
          's:a': {'c1': 1520, 'c2': 3},
        },
        '2026-01-02': {
          's:b': {'c1': 7},
        },
      });
    });
  });
}
