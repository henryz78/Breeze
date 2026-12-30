import 'dart:async';

import 'package:zephyr/main.dart';
import 'package:zephyr/model/comic_info_meta.dart';
import 'package:zephyr/object_box/model.dart';
import 'package:zephyr/service/reader/reading_time_service.dart';

/// 常看的类型或作者；点开搜索用的动作和来源取自最近看过的那部。
typedef StatsName = ({String name, String source, Map<String, dynamic> onTap});

/// 一段时间里看过的一部漫画。
class ComicReading {
  ComicReading(this.comic);

  final UnifiedComicHistory comic;
  final Set<String> chapters = {};
  int milliseconds = 0;

  /// 看到的最后一章的标题，不知道时为空。
  String lastChapter = '';

  /// 看得多的在前；一样多时次序固定，每次打开都相同。
  static int _compare(ComicReading a, ComicReading b) {
    final byChapters = b.chapters.length.compareTo(a.chapters.length);
    if (byChapters != 0) return byChapters;
    final byTime = b.milliseconds.compareTo(a.milliseconds);
    return byTime != 0 ? byTime : a.comic.uniqueKey.compareTo(b.comic.uniqueKey);
  }
}

typedef MonthReading = ({
  List<ComicReading> comics,
  int chapters,
  int milliseconds,
  int days,
});

/// 「我的阅读」要展示的全部内容。删掉历史的漫画不计入。
class ReadingStats {
  const ReadingStats({
    required this.days,
    required this.comics,
    required this.chapters,
    required this.firstRead,
    required this.tags,
    required this.authors,
    required this.untitledTime,
  });

  /// 有阅读的日子（当地零点）→ 当天看过的漫画，看得多的在前。
  final Map<DateTime, List<ComicReading>> days;

  final int comics;
  final int chapters;
  final DateTime? firstRead;
  final List<StatsName> tags;
  final List<StatsName> authors;

  /// 早期只记了每天的总时长，不知道看的是哪部。
  final Map<DateTime, int> untitledTime;

  MonthReading month(DateTime month) {
    bool isInMonth(DateTime day) =>
        day.year == month.year && day.month == month.month;
    final comics = <String, ComicReading>{};
    var milliseconds = 0;
    var dayCount = 0;
    for (final MapEntry(key: day, value: readings) in days.entries) {
      if (!isInMonth(day)) continue;
      dayCount++;
      for (final reading in readings) {
        milliseconds += reading.milliseconds;
        (comics[reading.comic.uniqueKey] ??= ComicReading(reading.comic))
          ..chapters.addAll(reading.chapters)
          ..milliseconds += reading.milliseconds;
      }
    }
    untitledTime.forEach((day, time) {
      if (isInMonth(day)) milliseconds += time;
    });
    return (
      comics: comics.values.toList()..sort(ComicReading._compare),
      chapters: comics.values.fold(0, (sum, e) => sum + e.chapters.length),
      milliseconds: milliseconds,
      days: dayCount,
    );
  }
}

const int _nameLimit = 10;

Future<ReadingStats> loadReadingStats() async {
  final (histories, chapters, log) = await (
    database.histories.listActiveInWorker(),
    database.readChapters.getAll(),
    ReadingTimeStore.loadAll(),
  ).wait;
  return computeReadingStats(
    histories: histories,
    chapters: chapters,
    log: log,
  );
}

ReadingStats computeReadingStats({
  required List<UnifiedComicHistory> histories,
  required List<ComicReadChapter> chapters,
  required Map<String, DayReading> log,
}) {
  final comics = {for (final history in histories) history.uniqueKey: history};
  final days = <DateTime, Map<String, ComicReading>>{};
  final untitledTime = <DateTime, int>{};

  void record(DateTime day, String comic, String chapter, [int time = 0]) {
    final history = comics[comic];
    if (history == null) return;
    final reading = (days[day] ??= {})[comic] ??= ComicReading(history);
    reading.milliseconds += time;
    if (chapter.isNotEmpty) reading.chapters.add(chapter);
  }

  for (final MapEntry(:key, value: reading) in log.entries) {
    final day = DateTime.tryParse(key);
    if (day == null) continue;
    for (final MapEntry(key: comic, value: chapters) in reading.entries) {
      chapters.forEach((chapter, time) {
        if (comic.isEmpty) {
          untitledTime[day] = (untitledTime[day] ?? 0) + time;
        } else {
          record(day, comic, chapter, time);
        }
      });
    }
  }
  // 已读和历史只有最后一次的日期，用来补上开始按天记录之前的日子。
  final titles = <(String, String), (int, String)>{};
  for (final chapter in chapters) {
    final comic = '${chapter.source}:${chapter.comicId}';
    record(_dayOf(chapter.readAt), comic, chapter.chapterId);
    titles[(comic, chapter.chapterId)] = (
      chapter.chapterOrder,
      chapter.chapterTitle,
    );
  }
  DateTime? firstRead;
  for (final history in histories) {
    record(_dayOf(history.lastReadAt), history.uniqueKey, history.chapterId);
    titles.putIfAbsent(
      (history.uniqueKey, history.chapterId),
      () => (history.chapterOrder, history.chapterTitle),
    );
    if (firstRead == null || history.createdAt.isBefore(firstRead)) {
      firstRead = history.createdAt;
    }
  }

  final chaptersRead = <(String, String)>{};
  for (final readings in days.values) {
    for (final MapEntry(key: comic, value: reading) in readings.entries) {
      var lastOrder = -1;
      for (final chapter in reading.chapters) {
        chaptersRead.add((comic, chapter));
        final (order, title) = titles[(comic, chapter)] ?? (-1, '');
        if (order <= lastOrder) continue;
        lastOrder = order;
        reading.lastChapter = title.trim();
      }
    }
  }

  final byRecent = [...histories]
    ..sort((a, b) => b.lastReadAt.compareTo(a.lastReadAt));
  return ReadingStats(
    days: {
      for (final MapEntry(key: day, value: readings) in days.entries)
        day: readings.values.toList()..sort(ComicReading._compare),
    },
    comics: comics.length,
    chapters: chaptersRead.length,
    firstRead: firstRead?.toLocal(),
    tags: _top(byRecent, (history) => _itemsOf(history, _isTag)),
    authors: _top(byRecent, _authorsOf),
    untitledTime: untitledTime,
  );
}

DateTime _dayOf(DateTime time) {
  final local = time.toLocal();
  return DateTime(local.year, local.month, local.day);
}

// 各插件的类型名不统一：E-Hentai 按分组记成 `tag:分组名`，再漫画的题材记成
// `types`；有的插件把状态、语言也记成 tags，真正的标签却记在 categories，
// 所以还要看显示名称。
const _tagTypes = {
  'tag',
  'tags',
  'types',
  'tag:female',
  'tag:male',
  'tag:mixed',
  'tag:other',
};
const _tagLabels = {'标签', '標籤'};
const _notTagLabels = {'状态', '狀態', '信息', '语言', '語言'};
const _authorTypes = {'author', 'authors', 'artist', 'artists', 'tag:artist'};

bool _isTag(ComicInfoMetadata entry) {
  final label = entry.name.trim();
  if (_tagLabels.contains(label)) return true;
  return _tagTypes.contains(entry.type) && !_notTagLabels.contains(label);
}

bool _isAuthor(ComicInfoMetadata entry) => _authorTypes.contains(entry.type);

Iterable<ComicInfoActionItem> _itemsOf(
  UnifiedComicHistory history,
  bool Function(ComicInfoMetadata entry) matches,
) => history.metadata.where(matches).expand((entry) => entry.value);

/// 有的插件不把作者写进资料，只写在作者栏。
Iterable<ComicInfoActionItem> _authorsOf(UnifiedComicHistory history) {
  final authors = _itemsOf(history, _isAuthor);
  final creator = history.creator;
  return authors.any((author) => author.name.trim().isNotEmpty)
      ? authors
      : [ComicInfoActionItem(name: creator.name, onTap: creator.onTap)];
}

/// 出现在最多漫画里的名称，每部只算一次。
List<StatsName> _top(
  List<UnifiedComicHistory> histories,
  Iterable<ComicInfoActionItem> Function(UnifiedComicHistory history) itemsOf,
) {
  final found = <String, (int, StatsName)>{};
  for (final history in histories) {
    final items = {
      for (final item in itemsOf(history))
        if (item.name.trim().isNotEmpty) item.name.trim(): item.onTap,
    };
    items.forEach((name, onTap) {
      final entry = (name: name, source: history.source, onTap: onTap);
      final (count, first) = found[name] ?? (0, entry);
      found[name] = (count + 1, first);
    });
  }
  // 数量相同时按名称排，每次打开顺序一致。
  final sorted = found.values.toList()
    ..sort((a, b) {
      final byCount = b.$1.compareTo(a.$1);
      return byCount != 0 ? byCount : a.$2.name.compareTo(b.$2.name);
    });
  return [for (final (_, name) in sorted.take(_nameLimit)) name];
}
