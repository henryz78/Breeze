import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/model/comic_info_meta.dart';
import 'package:zephyr/object_box/model.dart';
import 'package:zephyr/page/stats/reading_stats.dart';
import 'package:zephyr/page/stats/view/stats_page.dart';
import 'package:zephyr/provider/plugin_registry_provider.dart';
import 'package:zephyr/ui/ui.dart';

import '../test_helper.dart';

UnifiedComicHistory _history(
  String key,
  String source,
  Map<String, List<String>> metadata,
) => createTestHistory(key)
  ..source = source
  ..metadata = [
    for (final entry in metadata.entries)
      ComicInfoMetadata(
        type: entry.key,
        name: entry.key,
        value: [
          for (final name in entry.value) ComicInfoActionItem(name: name),
        ],
      ),
  ];

ReadingStats _compute({
  List<UnifiedComicHistory> histories = const [],
  List<DateTime> chapters = const [],
  Map<String, int> time = const {},
}) => computeReadingStats(
  histories: histories,
  chapterReadTimes: chapters,
  favorites: 0,
  follows: 0,
  readingTime: time,
  now: DateTime(2026, 3, 1, 8),
);

final _sample = _compute(
  histories: [
    _history('a', 'jm', {
      'author': ['甲'],
      'tags': ['全彩', '校园', '全彩', ' '],
    }),
    _history('b', 'jm', {
      'author': ['甲'],
      'tags': ['全彩'],
      'works': ['某作品'],
    }),
    _history('c', 'eh', {
      'tag:artist': ['乙'],
      'tag:female': ['校园'],
      'tag:language': ['中文'],
    }),
  ],
  chapters: [DateTime(2026, 3, 1, 1), DateTime(2026, 2, 28, 23)],
  time: {'2026-03-01': 90000, '2026-02-28': 3600000, '2025-01-01': 60000},
);

void main() {
  test('排行按漫画数计，一部里重复的名称只算一次', () {
    expect(_sample.tags, [(name: '全彩', count: 2), (name: '校园', count: 2)]);
    expect(_sample.authors, [(name: '甲', count: 2), (name: '乙', count: 1)]);
    expect(_sample.sources, [(name: 'jm', count: 2), (name: 'eh', count: 1)]);
  });

  test('类型名用错的插件以显示名称为准', () {
    ComicInfoMetadata entry(String type, String name, String value) =>
        ComicInfoMetadata(
          type: type,
          name: name,
          value: [ComicInfoActionItem(name: value)],
        );
    final history = createTestHistory('a')
      ..metadata = [
        entry('categories', '标签', '冒险'),
        entry('categories', '分类', '少年'),
        entry('types', '分类', '治愈'),
        entry('tags', '状态', '连载中'),
        entry('tags', '標籤', '奇幻'),
      ];
    final stats = _compute(histories: [history]);
    expect(stats.tags.map((e) => e.name), unorderedEquals(['冒险', '治愈', '奇幻']));
  });

  test('排行最多 10 项', () {
    final stats = _compute(
      histories: [
        _history('a', 's', {
          'tags': [for (var i = 0; i < 15; i++) 'tag$i'],
        }),
      ],
    );
    expect(stats.tags, hasLength(10));
  });

  test('最近 30 天到今天为止，跨月连续', () {
    final days = _sample.days;
    expect(days, hasLength(30));
    expect(days.first.day, DateTime(2026, 1, 31));
    expect(days.last, (
      day: DateTime(2026, 3, 1),
      milliseconds: 90000,
      chapters: 1,
    ));
    expect(days[28].milliseconds, 3600000);
    expect(days[28].chapters, 1);
    expect(_sample.todayMilliseconds, 90000);
    expect(_sample.totalMilliseconds, 3750000);
  });

  group('StatsView', () {
    setUp(() => LocaleSettings.setLocale(AppLocale.zhCn));

    Future<void> pump(WidgetTester tester, ReadingStats stats) async {
      // 手机宽度，内容一屏放下。
      tester.view.physicalSize = const Size(360, 2400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            pluginRegistryProvider.overrideWithValue(
              const PluginRegistryState(
                infos: {
                  'jm': {'name': '禁漫天堂'},
                },
              ),
            ),
          ],
          child: MaterialApp(
            theme: CalmTheme.build(brightness: Brightness.light),
            home: Scaffold(body: StatsView(stats: stats)),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    testWidgets('没有数据时显示空状态', (tester) async {
      await pump(tester, _compute());
      expect(find.text(t.stats.empty), findsOneWidget);
    });

    testWidgets('显示总数和排行，图表可以切换到章节', (tester) async {
      await pump(tester, _sample);
      expect(tester.takeException(), isNull);
      expect(find.text('1 分钟'), findsOneWidget);
      expect(find.text('1 小时 2 分钟'), findsOneWidget);
      expect(find.text('禁漫天堂'), findsOneWidget);
      expect(find.text('最多一天 1 小时 0 分钟'), findsOneWidget);

      await tester.tap(find.text(t.stats.byChapters));
      await tester.pumpAndSettle();
      expect(find.text('最多一天 1 章'), findsOneWidget);
      expect(find.byTooltip('3/1  1 章'), findsOneWidget);
    });
  });
}
