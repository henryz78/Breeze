import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/model/comic_info_meta.dart';
import 'package:zephyr/object_box/model.dart';
import 'package:zephyr/page/stats/reading_stats.dart';
import 'package:zephyr/page/stats/view/stats_page.dart';
import 'package:zephyr/service/reader/reading_time_service.dart';
import 'package:zephyr/ui/ui.dart';

import '../support/comic_fixtures.dart';
import '../support/global_setting_test_helper.dart';
import '../test_helper.dart';

/// 来源 `s` 的漫画，最后看的是第 [lastChapter] 话。
UnifiedComicHistory _history(
  String comicId,
  DateTime lastReadAt, {
  int lastChapter = 1,
  DateTime? createdAt,
  Map<String, List<String>> metadata = const {},
}) => createTestHistory('s:$comicId')
  ..source = 's'
  ..comicId = comicId
  ..title = '漫画$comicId'
  ..chapterId = '$lastChapter'
  ..chapterTitle = '第$lastChapter话'
  ..chapterOrder = lastChapter
  ..createdAt = createdAt ?? lastReadAt
  ..lastReadAt = lastReadAt
  ..metadata = [
    for (final MapEntry(:key, :value) in metadata.entries)
      ComicInfoMetadata(
        type: key,
        name: key,
        value: [for (final name in value) ComicInfoActionItem(name: name)],
      ),
  ];

ComicReadChapter _chapter(String comicId, int chapter, DateTime readAt) =>
    ComicReadChapter(
      uniqueKey: 's:$comicId:$chapter',
      source: 's',
      comicId: comicId,
      chapterId: '$chapter',
      chapterTitle: '第$chapter话',
      chapterOrder: chapter,
      readAt: readAt,
      updatedAt: readAt,
    );

ReadingStats _compute(
  List<UnifiedComicHistory> histories, {
  List<ComicReadChapter> chapters = const [],
  Map<String, DayReading> log = const {},
}) => computeReadingStats(histories: histories, chapters: chapters, log: log);

final _march1 = DateTime(2026, 3, 1);
final _february28 = DateTime(2026, 2, 28);

/// 2 月 28 日看了甲的 1～3 话，3 月 1 日又重看第 1 话，并看了乙；丙的历史已删除。
final _sample = _compute(
  [
    _history(
      '甲',
      DateTime(2026, 3, 1, 9),
      createdAt: DateTime(2025, 3, 8, 12),
      metadata: {
        'author': ['作者一'],
        'tags': ['全彩'],
      },
    ),
    _history('乙', DateTime(2026, 3, 1, 10), lastChapter: 2),
  ],
  chapters: [
    _chapter('甲', 1, DateTime(2026, 3, 1, 9)),
    _chapter('甲', 2, DateTime(2026, 2, 28, 22)),
    _chapter('甲', 3, DateTime(2026, 2, 28, 23)),
    _chapter('乙', 1, DateTime(2026, 3, 1, 10)),
    _chapter('乙', 2, DateTime(2026, 3, 1, 10)),
    _chapter('丙', 1, DateTime(2026, 3, 1, 11)),
  ],
  log: {
    '2026-02-28': {
      '': {'': 600000},
      's:甲': {'1': 3000000, '2': 1000, '3': 1000},
    },
    '2026-03-01': {
      's:甲': {'1': 60000},
      's:丙': {'1': 9000000},
    },
  },
);

void main() {
  test('重看过的章节，以前那天仍然算看过', () {
    expect(_sample.days.keys, unorderedEquals([_february28, _march1]));
    final day = _sample.days[_february28]!.single;
    expect(day.comic.title, '漫画甲');
    expect(day.chapters, {'1', '2', '3'});
    expect(day.lastChapter, '第3话');
  });

  test('同一天按看得多少排，删掉历史的漫画不计入', () {
    expect(_sample.days[_march1]!.map((e) => e.comic.title), ['漫画乙', '漫画甲']);
    expect(_sample.comics, 2);
    expect(_sample.chapters, 5);
    expect(_sample.firstRead, DateTime(2025, 3, 8, 12));
  });

  test('一个月的合计，包括早期只有总数的时长', () {
    final february = _sample.month(DateTime(2026, 2));
    expect(february.chapters, 3);
    expect(february.milliseconds, 3602000);
    expect(february.days, 1);
    final march = _sample.month(DateTime(2026, 3));
    expect(march.comics.map((e) => e.comic.title), ['漫画乙', '漫画甲']);
    expect(march.chapters, 3);
    expect(march.milliseconds, 60000);
    expect(_sample.month(DateTime(2026, 1)).days, 0);
  });

  test('没有逐章记录的旧历史也算看过', () {
    final stats = _compute([_history('甲', _march1)]);
    expect(stats.days[_march1]!.single.lastChapter, '第1话');
    expect(stats.chapters, 1);
  });

  test('类型和作者按漫画数排，一部里重复的只算一次', () {
    final stats = _compute([
      _history(
        '甲',
        _march1,
        metadata: {
          'author': ['一'],
          'tags': ['全彩', '校园', '全彩', ' '],
        },
      ),
      _history(
        '乙',
        _march1,
        metadata: {
          'tag:artist': ['一'],
          'tag:female': ['校园'],
          'tag:language': ['中文'],
        },
      ),
      // 资料里没有作者，只有作者栏。
      _history('丙', _march1)
        ..creator = emptyComicCreator.copyWith(
          name: '二',
          onTap: const {'type': 'openSearch'},
        ),
    ]);
    expect(stats.tags.map((e) => e.name), ['校园', '全彩']);
    expect(stats.authors.map((e) => e.name), ['一', '二']);
    expect(stats.authors.last.onTap, {'type': 'openSearch'});
  });

  test('类型名用错的插件以显示名称为准', () {
    ComicInfoMetadata entry(String type, String name, String value) =>
        ComicInfoMetadata(
          type: type,
          name: name,
          value: [ComicInfoActionItem(name: value)],
        );
    final history = _history('甲', _march1)
      ..metadata = [
        entry('categories', '标签', '冒险'),
        entry('categories', '分类', '少年'),
        entry('types', '分类', '治愈'),
        entry('tags', '状态', '连载中'),
        entry('tags', '標籤', '奇幻'),
      ];
    expect(
      _compute([history]).tags.map((e) => e.name),
      unorderedEquals(['冒险', '治愈', '奇幻']),
    );
  });

  group('StatsView', () {
    setUp(() {
      LocaleSettings.setLocale(AppLocale.zhCn);
      resetGlobalSettingForTest();
    });

    Future<void> pump(WidgetTester tester, ReadingStats stats) async {
      // 手机宽度，内容一屏放下。
      tester.view.physicalSize = const Size(360, 2400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          theme: CalmTheme.build(brightness: Brightness.light),
          locale: const Locale('zh', 'CN'),
          supportedLocales: const [Locale('zh', 'CN')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: Scaffold(
            body: StatsView(stats: stats, now: DateTime(2026, 3, 2, 8)),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    testWidgets('没有数据时显示空状态', (tester) async {
      await pump(tester, _compute([]));
      expect(find.text(t.stats.empty), findsOneWidget);
    });

    testWidgets('可以翻到上个月，点一天看当天的漫画', (tester) async {
      await pump(tester, _sample);
      expect(tester.takeException(), isNull);
      expect(find.text('3月'), findsOneWidget);
      expect(
        find.text('看了 2 部漫画，一共 3 章，大约 1 分钟。\n2 天里有 1 天在看。'),
        findsOneWidget,
      );
      expect(find.text('2025年3月8日看了第一部漫画，到现在一共看过 2 部、5 章。'), findsOneWidget);
      expect(find.text('全彩'), findsOneWidget);
      expect(find.text('作者一'), findsOneWidget);

      await tester.tap(find.byTooltip(t.stats.previousMonth));
      await tester.pumpAndSettle();
      expect(find.text('2月'), findsOneWidget);
      expect(
        find.text('看了 1 部漫画，一共 3 章，大约 1 小时。\n28 天里有 1 天在看。'),
        findsOneWidget,
      );

      await tester.tap(find.text('28'));
      await tester.pumpAndSettle();
      expect(find.text('2026年2月28日星期六'), findsOneWidget);
      expect(find.text('看了 3 章，看到 第3话'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  });
}
