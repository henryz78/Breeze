import 'package:auto_route/auto_route.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/config/router/router.gr.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/object_box/model.dart';
import 'package:zephyr/page/comic_info/models/comic_info_action.dart';
import 'package:zephyr/page/setting/common/setting_ui.dart';
import 'package:zephyr/page/stats/reading_stats.dart';
import 'package:zephyr/type/enum.dart';
import 'package:zephyr/util/text/chinese_convert.dart';
import 'package:zephyr/widgets/comic_cover_transition.dart';
import 'package:zephyr/widgets/comic_entry/models/models.dart';
import 'package:zephyr/widgets/comic_simplify_entry/cover.dart';
import 'package:zephyr/widgets/error_view.dart';

/// 我的阅读：按月看看过哪些漫画，以及常看的类型和作者。
@RoutePage()
class StatsPage extends StatefulWidget {
  const StatsPage({super.key});

  @override
  State<StatsPage> createState() => _StatsPageState();
}

class _StatsPageState extends State<StatsPage> {
  late Future<ReadingStats> _stats = loadReadingStats();

  void _reload() => setState(() => _stats = loadReadingStats());

  @override
  Widget build(BuildContext context) {
    return SettingPageShell(
      title: t.stats.title,
      // 再宽的话，日历里的封面会大到一屏放不下一个月。
      maxContentWidth: 560,
      child: FutureBuilder<ReadingStats>(
        future: _stats,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const Center(child: CalmLoading());
          }
          if (snapshot.hasError) {
            return ErrorView(
              errorMessage: snapshot.error.toString(),
              onRetry: _reload,
            );
          }
          return StatsView(stats: snapshot.requireData, now: DateTime.now());
        },
      ),
    );
  }
}

class StatsView extends StatefulWidget {
  const StatsView({super.key, required this.stats, required this.now});

  final ReadingStats stats;
  final DateTime now;

  @override
  State<StatsView> createState() => _StatsViewState();
}

class _StatsViewState extends State<StatsView> {
  late final _today = DateUtils.dateOnly(widget.now);
  late final _thisMonth = DateTime(_today.year, _today.month);
  late DateTime _month = _thisMonth;

  void _turn(int months) =>
      setState(() => _month = DateUtils.addMonthsToMonthDate(_month, months));

  @override
  Widget build(BuildContext context) {
    final stats = widget.stats;
    if (stats.comics == 0) {
      return Center(
        child: Padding(
          padding: kSettingPagePadding,
          child: CalmEmptyState(
            icon: Icons.auto_stories_outlined,
            title: t.stats.empty,
            subtitle: t.stats.emptyHint,
          ),
        ),
      );
    }
    final c = context.calm;
    final m = context.calmMetrics;
    final dates = MaterialLocalizations.of(context);
    final month = stats.month(_month);
    final firstRead = stats.firstRead;
    return ListView(
      padding: kSettingPagePadding.copyWith(bottom: 40),
      children: [
        Row(
          spacing: 8,
          children: [
            Expanded(
              child: Text(
                _month.year == _today.year
                    ? DateFormat.MMM(
                        Localizations.localeOf(context).toString(),
                      ).format(_month)
                    : dates.formatMonthYear(_month),
                style: TextStyle(
                  fontSize: 30,
                  fontWeight: FontWeight.w600,
                  color: c.text,
                  height: 1.2,
                ),
              ),
            ),
            _MonthButton(
              icon: Icons.chevron_left_rounded,
              tooltip: t.stats.previousMonth,
              onPressed: stats.days.keys.any((day) => day.isBefore(_month))
                  ? () => _turn(-1)
                  : null,
            ),
            _MonthButton(
              icon: Icons.chevron_right_rounded,
              tooltip: t.stats.nextMonth,
              onPressed: _month.isBefore(_thisMonth) ? () => _turn(1) : null,
            ),
          ],
        ),
        const SizedBox(height: 10),
        Text(
          _summary(month),
          style: TextStyle(fontSize: 17, color: c.text2, height: 1.65),
        ),
        const SizedBox(height: 18),
        _Calendar(month: _month, today: _today, days: stats.days),
        if (month.comics.isNotEmpty) ...[
          _Heading(t.stats.topComics),
          _TopComics(comics: month.comics.take(3).toList()),
        ],
        if (stats.tags.isNotEmpty) ...[
          _Heading(t.stats.topTags),
          _Names(stats.tags),
        ],
        if (stats.authors.isNotEmpty) ...[
          _Heading(t.stats.topAuthors),
          _Names(stats.authors),
        ],
        if (firstRead != null) ...[
          const SizedBox(height: 36),
          const CalmDivider(),
          const SizedBox(height: 20),
          Text(
            t.stats.total(
              date: dates.formatShortDate(firstRead),
              comics: dates.formatDecimal(stats.comics),
              chapters: dates.formatDecimal(stats.chapters),
            ),
            style: TextStyle(fontSize: m.body, color: c.text3, height: 1.7),
          ),
        ],
      ],
    );
  }

  String _summary(MonthReading month) {
    if (month.days == 0) return t.stats.noReading;
    final comics = month.comics.length;
    final chapters = month.chapters;
    final minutes = month.milliseconds ~/ Duration.millisecondsPerMinute;
    final total = _month == _thisMonth
        ? _today.day
        : DateUtils.getDaysInMonth(_month.year, _month.month);
    return [
      // 以前的月份没有记时长。
      minutes == 0
          ? t.stats.summary(comics: comics, chapters: chapters)
          : t.stats.summaryWithTime(
              comics: comics,
              chapters: chapters,
              time: minutes < 60
                  ? t.stats.minutes(m: minutes)
                  : t.stats.hours(h: (minutes / 60).round()),
            ),
      t.stats.daysRead(total: total, days: month.days),
    ].join('\n');
  }
}

class _MonthButton extends StatelessWidget {
  const _MonthButton({
    required this.icon,
    required this.tooltip,
    required this.onPressed,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) => Opacity(
    opacity: onPressed == null ? 0.35 : 1,
    child: CalmIconButton(
      icon: icon,
      size: 40,
      iconSize: 22,
      tooltip: tooltip,
      onPressed: onPressed,
    ),
  );
}

class _Heading extends StatelessWidget {
  const _Heading(this.title);

  final String title;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 34, bottom: 14),
    child: Text(
      title,
      style: TextStyle(
        fontSize: 18,
        fontWeight: FontWeight.w600,
        color: context.calm.text,
        height: 1.3,
      ),
    ),
  );
}

/// 一个月的日历，看过漫画的日子放当天看得最多的封面。
class _Calendar extends StatelessWidget {
  const _Calendar({
    required this.month,
    required this.today,
    required this.days,
  });

  static const double _gap = 6;

  final DateTime month;
  final DateTime today;
  final Map<DateTime, List<ComicReading>> days;

  @override
  Widget build(BuildContext context) {
    // 从星期日开始排列。
    final weekdays = MaterialLocalizations.of(context).narrowWeekdays;
    final labelStyle = TextStyle(
      fontSize: 12,
      color: context.calm.text3,
      height: 1.4,
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        // 向下取整，避免小数误差让最后一格换行。
        final width = ((constraints.maxWidth - _gap * 6) / 7).floorToDouble();
        final size = Size(width, (width * 4 / 3).roundToDouble());
        return Wrap(
          spacing: _gap,
          runSpacing: _gap,
          children: [
            for (var i = 1; i <= 7; i++)
              SizedBox(
                width: width,
                child: Text(
                  weekdays[i % 7],
                  textAlign: TextAlign.center,
                  style: labelStyle,
                ),
              ),
            for (var i = 1; i < month.weekday; i++) SizedBox(width: width),
            for (
              var day = 1;
              day <= DateUtils.getDaysInMonth(month.year, month.month);
              day++
            )
              _dayCell(DateTime(month.year, month.month, day), size),
          ],
        );
      },
    );
  }

  Widget _dayCell(DateTime day, Size size) => _Day(
    key: ValueKey(day),
    day: day,
    size: size,
    isToday: day == today,
    isFuture: day.isAfter(today),
    comics: days[day] ?? const [],
  );
}

class _Day extends StatelessWidget {
  const _Day({
    super.key,
    required this.day,
    required this.size,
    required this.isToday,
    required this.isFuture,
    required this.comics,
  });

  static const double _radius = 8;

  /// 一天看了几部时，后面那张封面露出的宽度。
  static const double _peek = 4;

  final DateTime day;
  final Size size;
  final bool isToday;
  final bool isFuture;
  final List<ComicReading> comics;

  @override
  Widget build(BuildContext context) {
    final c = context.calm;
    final inset = comics.length > 1 ? _peek : 0.0;
    final coverSize = Size(size.width - inset, size.height - inset);
    Widget cell = SizedBox.fromSize(
      size: size,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          if (comics.isEmpty)
            Positioned.fill(
              child: Container(
                decoration: BoxDecoration(
                  color: isFuture ? null : c.text.withValues(alpha: 0.035),
                  borderRadius: BorderRadius.circular(_radius),
                ),
                alignment: Alignment.center,
                child: Text(
                  '${day.day}',
                  style: TextStyle(
                    fontSize: 12,
                    color: c.text3.withValues(alpha: isFuture ? 0.45 : 1),
                  ),
                ),
              ),
            ),
          if (comics.length > 1)
            Positioned(
              right: 0,
              bottom: 0,
              child: Opacity(
                opacity: 0.55,
                child: _Cover(comics[1].comic, coverSize, radius: _radius),
              ),
            ),
          if (comics.isNotEmpty) ...[
            Positioned(
              left: 0,
              top: 0,
              child: _Cover(comics.first.comic, coverSize, radius: _radius),
            ),
            Positioned(
              left: 0,
              right: inset,
              bottom: inset,
              child: Container(
                padding: const EdgeInsets.fromLTRB(5, 9, 0, 3),
                decoration: const BoxDecoration(
                  borderRadius: BorderRadius.vertical(
                    bottom: Radius.circular(_radius),
                  ),
                  gradient: LinearGradient(
                    begin: Alignment.topCenter,
                    end: Alignment.bottomCenter,
                    colors: [Color(0x00000000), Color(0x9E000000)],
                  ),
                ),
                child: Text(
                  '${day.day}',
                  style: const TextStyle(
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                    color: Colors.white,
                    height: 1.1,
                  ),
                ),
              ),
            ),
          ],
          if (isToday)
            Positioned(
              left: -3,
              top: -3,
              right: -3,
              bottom: -3,
              child: IgnorePointer(
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    border: Border.all(color: c.accent, width: 2),
                    borderRadius: BorderRadius.circular(_radius + 3),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
    if (comics.isEmpty) return cell;
    final date = MaterialLocalizations.of(context).formatFullDate(day);
    return Semantics(
      button: true,
      label: [date, for (final e in comics) e.comic.title].join('\n'),
      excludeSemantics: true,
      onTap: () => _open(context, date),
      child: _Tappable(onTap: () => _open(context, date), child: cell),
    );
  }

  Future<void> _open(BuildContext context, String date) async {
    final comic = await showCalmSheet<UnifiedComicHistory>(
      context,
      title: date,
      builder: (sheetContext) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final reading in comics)
            CalmListTile(
              title: convertChineseForDisplay(reading.comic.title),
              subtitle: _dayText(reading),
              leading: _Cover(reading.comic, const Size(51, 68), radius: 8),
              onTap: () => Navigator.of(sheetContext).pop(reading.comic),
            ),
        ],
      ),
    );
    if (comic != null && context.mounted) _openComic(context, comic);
  }

  static String _dayText(ComicReading reading) {
    final chapters = reading.chapters.length;
    if (reading.lastChapter.isEmpty) return t.stats.dayChapters(n: chapters);
    return t.stats.dayChaptersUpTo(
      n: chapters,
      chapter: convertChineseForDisplay(reading.lastChapter),
    );
  }
}

void _openComic(
  BuildContext context,
  UnifiedComicHistory comic, {
  ComicCoverFlight? coverFlight,
}) => context.pushRoute(
  ComicInfoRoute(
    coverFlight: coverFlight,
    comicId: comic.comicId,
    from: comic.source,
    type: ComicEntryType.normal,
  ),
);

/// 整块可点。封面加载失败时自带「重试」点击，这里不让它抢走。
class _Tappable extends StatelessWidget {
  const _Tappable({required this.onTap, required this.child});

  final VoidCallback onTap;
  final Widget child;

  @override
  Widget build(BuildContext context) => MouseRegion(
    cursor: SystemMouseCursors.click,
    child: GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: IgnorePointer(child: child),
    ),
  );
}

class _Cover extends StatelessWidget {
  const _Cover(this.comic, this.size, {required this.radius});

  final UnifiedComicHistory comic;
  final Size size;
  final double radius;

  @override
  Widget build(BuildContext context) {
    final info = unifiedComicFromUnifiedHistory(comic).toSimplifyEntryInfo();
    return SizedBox.fromSize(
      size: size,
      child: CoverWidget(
        fileServer: info.fileServer,
        path: info.path,
        id: info.id,
        pictureType: info.pictureType,
        from: info.from,
        cornerRadius: radius,
        width: size.width,
        height: size.height,
      ),
    );
  }
}

/// 三部并排；不足三部时靠左，封面大小不变。
class _TopComics extends StatelessWidget {
  const _TopComics({required this.comics});

  static const double _gap = 12;

  final List<ComicReading> comics;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final width = ((constraints.maxWidth - _gap * 2) / 3).floorToDouble();
      return Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: _gap,
        children: [
          for (final reading in comics)
            SizedBox(
              width: width,
              // 封面飞入详情页的动画要从这张卡片里找封面。
              child: Builder(
                builder: (context) => _card(context, reading, width),
              ),
            ),
        ],
      );
    },
  );

  Widget _card(BuildContext context, ComicReading reading, double width) {
    final c = context.calm;
    final m = context.calmMetrics;
    final title = convertChineseForDisplay(reading.comic.title);
    return _Tappable(
      onTap: () => _openComic(
        context,
        reading.comic,
        coverFlight: CoverWidget.flightFrom(context, title: title),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _Cover(
            reading.comic,
            Size(width, (width * 4 / 3).roundToDouble()),
            radius: 10,
          ),
          const SizedBox(height: 8),
          Text(
            title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: TextStyle(
              fontSize: m.body,
              fontWeight: FontWeight.w500,
              color: c.text,
              height: 1.4,
            ),
          ),
          Text(
            t.stats.chapterCount(n: reading.chapters.length),
            style: TextStyle(fontSize: m.label, color: c.text3, height: 1.4),
          ),
        ],
      ),
    );
  }
}

/// 点一下就在它所在的来源里搜索。
class _Names extends StatelessWidget {
  const _Names(this.names);

  final List<StatsName> names;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: 8,
    runSpacing: 8,
    children: [
      for (final (:name, :source, :onTap) in names)
        CalmFilterChip(
          label: convertChineseForDisplay(name),
          selected: false,
          onSelected: (_) => handleComicInfoAction(
            context,
            // 没有给出动作，或动作是打开外部网页时，按名称搜索。
            const {'openSearch', 'openComicList'}.contains(onTap['type'])
                ? onTap
                : {
                    'type': 'openSearch',
                    'payload': {'keyword': name},
                  },
            fallbackPluginId: source,
          ),
        ),
    ],
  );
}
