import 'package:auto_route/auto_route.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/page/setting/common/setting_ui.dart';
import 'package:zephyr/page/stats/reading_stats.dart';
import 'package:zephyr/provider/plugin_registry_provider.dart';
import 'package:zephyr/widgets/error_view.dart';

/// 阅读统计：总数、最近 30 天，以及标签、作者、来源排行。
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
          return StatsView(stats: snapshot.requireData);
        },
      ),
    );
  }
}

class StatsView extends StatelessWidget {
  const StatsView({super.key, required this.stats});

  final ReadingStats stats;

  @override
  Widget build(BuildContext context) {
    if (stats.isEmpty) {
      return Center(
        child: Padding(
          padding: kSettingPagePadding,
          child: CalmEmptyState(
            icon: Icons.bar_chart_rounded,
            title: t.stats.empty,
            subtitle: t.stats.emptyHint,
          ),
        ),
      );
    }
    return ListView(
      padding: kSettingPagePadding,
      children: [
        _Totals(stats: stats),
        settingSectionTitle(context, t.stats.recent),
        _RecentDays(days: stats.days),
        _Ranking(title: t.stats.topTags, ranks: stats.tags),
        _Ranking(title: t.stats.topAuthors, ranks: stats.authors),
        Consumer(
          builder: (context, ref, _) {
            final plugins = ref.watch(pluginRegistryProvider);
            return _Ranking(
              title: t.stats.topSources,
              ranks: [
                for (final rank in stats.sources)
                  (name: plugins.pluginName(rank.name), count: rank.count),
              ],
            );
          },
        ),
      ],
    );
  }
}

String _durationText(int milliseconds) {
  final minutes = milliseconds ~/ Duration.millisecondsPerMinute;
  if (milliseconds > 0 && minutes == 0) return t.stats.lessThanMinute;
  if (minutes < 60) return t.stats.minutes(m: minutes);
  return t.stats.hoursMinutes(h: minutes ~/ 60, m: minutes % 60);
}

class _Totals extends StatelessWidget {
  const _Totals({required this.stats});

  final ReadingStats stats;

  @override
  Widget build(BuildContext context) {
    final tiles = [
      (t.stats.today, _durationText(stats.todayMilliseconds)),
      (t.stats.total, _durationText(stats.totalMilliseconds)),
      (t.stats.comics, '${stats.comics}'),
      (t.stats.chapters, '${stats.chapters}'),
      (t.stats.favorites, '${stats.favorites}'),
      (t.stats.follows, '${stats.follows}'),
    ];
    const gap = 10.0;
    return LayoutBuilder(
      builder: (context, constraints) {
        final columns = constraints.maxWidth >= 520 ? 3 : 2;
        final width = (constraints.maxWidth - gap * (columns - 1)) / columns;
        return Wrap(
          spacing: gap,
          runSpacing: gap,
          children: [
            for (final (label, value) in tiles)
              SizedBox(
                // 向下取整，避免小数误差让最后一格换行。
                width: width.floorToDouble(),
                child: _TotalTile(label: label, value: value),
              ),
          ],
        );
      },
    );
  }
}

class _TotalTile extends StatelessWidget {
  const _TotalTile({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    final c = context.calm;
    final m = context.calmMetrics;
    return CalmCard(
      child: MergeSemantics(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              label,
              style: TextStyle(fontSize: m.caption, color: c.text3),
            ),
            const SizedBox(height: 6),
            FittedBox(
              fit: BoxFit.scaleDown,
              child: Text(
                value,
                style: TextStyle(
                  fontSize: m.titleLarge,
                  fontWeight: FontWeight.w600,
                  color: c.text,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _RecentDays extends StatefulWidget {
  const _RecentDays({required this.days});

  final List<StatsDay> days;

  @override
  State<_RecentDays> createState() => _RecentDaysState();
}

class _RecentDaysState extends State<_RecentDays> {
  bool _showChapters = false;

  int _valueOf(StatsDay day) => _showChapters ? day.chapters : day.milliseconds;

  String _textOf(int value) =>
      _showChapters ? t.stats.chapterCount(n: value) : _durationText(value);

  @override
  Widget build(BuildContext context) {
    final c = context.calm;
    final caption = TextStyle(
      fontSize: context.calmMetrics.caption,
      color: c.text3,
    );
    final date = DateFormat('M/d');
    final days = widget.days;
    final peak = days.map(_valueOf).reduce((a, b) => a > b ? a : b);
    return CalmCard(
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              CalmSegmentedControl<bool>(
                value: _showChapters,
                onChanged: (value) => setState(() => _showChapters = value),
                options: [
                  (value: false, label: t.stats.byTime, icon: null),
                  (value: true, label: t.stats.byChapters, icon: null),
                ],
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Text(
                  t.stats.peak(value: _textOf(peak)),
                  textAlign: TextAlign.end,
                  style: caption,
                ),
              ),
            ],
          ),
          const SizedBox(height: 16),
          SizedBox(
            height: 120,
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final day in days)
                  Expanded(
                    child: Tooltip(
                      message:
                          '${date.format(day.day)}  ${_textOf(_valueOf(day))}',
                      triggerMode: TooltipTriggerMode.tap,
                      preferBelow: false,
                      child: _Bar(
                        fraction: peak == 0 ? 0 : _valueOf(day) / peak,
                      ),
                    ),
                  ),
              ],
            ),
          ),
          const CalmDivider(),
          const SizedBox(height: 6),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              for (final day in [days.first, days[days.length ~/ 2], days.last])
                Text(date.format(day.day), style: caption),
            ],
          ),
          const SizedBox(height: 10),
          Text(
            _showChapters ? t.stats.chaptersNote : t.stats.timeNote,
            style: caption,
          ),
        ],
      ),
    );
  }
}

/// 一天的柱子；透明部分也能触发提示。
class _Bar extends StatelessWidget {
  const _Bar({required this.fraction});

  final double fraction;

  @override
  Widget build(BuildContext context) {
    return Container(
      color: Colors.transparent,
      alignment: Alignment.bottomCenter,
      padding: const EdgeInsets.symmetric(horizontal: 1),
      child: LayoutBuilder(
        builder: (context, constraints) => Container(
          // 有数据的日子至少 3 像素，免得看上去像没有。
          height: fraction == 0
              ? 0
              : (constraints.maxHeight * fraction).clamp(
                  3.0,
                  constraints.maxHeight,
                ),
          decoration: BoxDecoration(
            color: context.calm.accent,
            borderRadius: const BorderRadius.vertical(top: Radius.circular(4)),
          ),
        ),
      ),
    );
  }
}

class _Ranking extends StatelessWidget {
  const _Ranking({required this.title, required this.ranks});

  final String title;
  final List<StatsRank> ranks;

  @override
  Widget build(BuildContext context) {
    if (ranks.isEmpty) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        settingSectionTitle(context, title),
        CalmCard(
          child: Column(
            children: [
              for (final (index, rank) in ranks.indexed) ...[
                if (index > 0) const SizedBox(height: 14),
                CalmProgressBar(
                  value: rank.count / ranks.first.count,
                  label: rank.name,
                  trailingText: t.stats.comicCount(n: rank.count),
                ),
              ],
            ],
          ),
        ),
      ],
    );
  }
}
