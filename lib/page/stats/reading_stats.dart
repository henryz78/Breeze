import 'dart:async';

import 'package:zephyr/main.dart';
import 'package:zephyr/model/comic_info_meta.dart';
import 'package:zephyr/object_box/model.dart';
import 'package:zephyr/service/reader/reading_time_service.dart';

typedef StatsDay = ({DateTime day, int milliseconds, int chapters});
typedef StatsRank = ({String name, int count});

/// 统计页要展示的全部数字。
class ReadingStats {
  const ReadingStats({
    required this.todayMilliseconds,
    required this.totalMilliseconds,
    required this.comics,
    required this.chapters,
    required this.favorites,
    required this.follows,
    required this.days,
    required this.tags,
    required this.authors,
    required this.sources,
  });

  final int todayMilliseconds;
  final int totalMilliseconds;
  final int comics;
  final int chapters;
  final int favorites;
  final int follows;

  /// 最近 [recentDays] 天，从早到晚，最后一项是今天。
  final List<StatsDay> days;

  /// 以下排行都按看过的漫画数计，每部只算一次。
  final List<StatsRank> tags;
  final List<StatsRank> authors;

  /// 名称是插件 uuid，显示时再换成插件名。
  final List<StatsRank> sources;

  bool get isEmpty =>
      totalMilliseconds == 0 &&
      comics == 0 &&
      chapters == 0 &&
      favorites == 0 &&
      follows == 0;
}

const int recentDays = 30;
const int _rankLimit = 10;

Future<ReadingStats> loadReadingStats() async {
  final (histories, chapters, favorites, follows, time) = await (
    database.histories.listActiveInWorker(),
    database.readChapters.getAll(),
    database.favorites.listActiveKeys(),
    database.follows.listActiveInWorker(),
    ReadingTimeStore.loadAll(),
  ).wait;
  return computeReadingStats(
    histories: histories,
    chapterReadTimes: [for (final chapter in chapters) chapter.readAt],
    favorites: favorites.length,
    follows: follows.length,
    readingTime: time,
    now: DateTime.now(),
  );
}

ReadingStats computeReadingStats({
  required List<UnifiedComicHistory> histories,
  required List<DateTime> chapterReadTimes,
  required int favorites,
  required int follows,
  required Map<String, int> readingTime,
  required DateTime now,
}) {
  final chaptersByDay = <String, int>{};
  for (final time in chapterReadTimes) {
    _increase(chaptersByDay, ReadingTimeStore.dayKey(time));
  }

  final tags = <String, int>{};
  final authors = <String, int>{};
  final sources = <String, int>{};
  for (final history in histories) {
    _increase(sources, history.source);
    _namesOf(history.metadata, _isTag).forEach((e) => _increase(tags, e));
    _namesOf(history.metadata, _isAuthor).forEach((e) => _increase(authors, e));
  }

  return ReadingStats(
    todayMilliseconds: readingTime[ReadingTimeStore.dayKey(now)] ?? 0,
    totalMilliseconds: readingTime.values.fold(0, (sum, value) => sum + value),
    comics: histories.length,
    chapters: chapterReadTimes.length,
    favorites: favorites,
    follows: follows,
    days: [
      for (var ago = recentDays - 1; ago >= 0; ago--)
        _dayOf(
          DateTime(now.year, now.month, now.day - ago),
          readingTime,
          chaptersByDay,
        ),
    ],
    tags: _top(tags),
    authors: _top(authors),
    sources: _top(sources),
  );
}

StatsDay _dayOf(
  DateTime day,
  Map<String, int> readingTime,
  Map<String, int> chapters,
) {
  final key = ReadingTimeStore.dayKey(day);
  return (
    day: day,
    milliseconds: readingTime[key] ?? 0,
    chapters: chapters[key] ?? 0,
  );
}

// 各插件对同一类信息的叫法不同；E-Hentai 的标签按分组记成 `tag:分组名`。
bool _isTag(String type) => const {
  'tag',
  'tags',
  'tag:female',
  'tag:male',
  'tag:mixed',
  'tag:other',
}.contains(type);

bool _isAuthor(String type) => const {
  'author',
  'authors',
  'artist',
  'artists',
  'tag:artist',
}.contains(type);

/// 一部漫画里某一类的名称，去重。
Set<String> _namesOf(
  List<ComicInfoMetadata> metadata,
  bool Function(String type) matches,
) => {
  for (final entry in metadata)
    if (matches(entry.type.trim().toLowerCase()))
      for (final item in entry.value)
        if (item.name.trim().isNotEmpty) item.name.trim(),
};

void _increase(Map<String, int> counts, String key) =>
    counts.update(key, (value) => value + 1, ifAbsent: () => 1);

List<StatsRank> _top(Map<String, int> counts) {
  final ranks = [
    for (final entry in counts.entries) (name: entry.key, count: entry.value),
  ];
  // 数量相同时按名称排，每次打开顺序一致。
  ranks.sort((a, b) {
    final byCount = b.count.compareTo(a.count);
    return byCount != 0 ? byCount : a.name.compareTo(b.name);
  });
  return ranks.take(_rankLimit).toList();
}
