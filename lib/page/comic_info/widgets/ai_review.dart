import 'package:material_ui/material_ui.dart';
import 'package:uuid/uuid.dart';
import 'package:zephyr/config/global/global_setting.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/ui/ui.dart';
import 'package:zephyr/util/json/json_value.dart';

/// 「值不值得看」：点一下，让 AI 读完标签、简介和评论后给出结论。
class AiReviewCard extends StatefulWidget {
  const AiReviewCard({
    super.key,
    required this.from,
    required this.comicId,
    this.extern,
  });

  final String from;
  final String comicId;
  final Map<String, dynamic>? extern;

  @override
  State<AiReviewCard> createState() => _AiReviewCardState();
}

class _AiReviewCardState extends State<AiReviewCard> {
  bool _loading = false;
  Map<String, dynamic>? _review;
  String? _error;

  Future<void> _load() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    Map<String, dynamic>? review;
    String? error;
    try {
      review = await ServerSession.instance.requireClient.reviewComic({
        'sessionId': const Uuid().v4(),
        'source': widget.from,
        'comicId': widget.comicId,
        'extern': widget.extern ?? const <String, dynamic>{},
        'language': LocaleSettings.currentLocale.languageTag,
        'blocked': globalSetting.maskedCommentKeywords,
      });
    } catch (e) {
      error = '$e';
    }
    if (!mounted) return;
    setState(() {
      _loading = false;
      _review = review;
      _error = error;
    });
  }

  @override
  Widget build(BuildContext context) {
    final c = context.calm;
    final m = context.calmMetrics;
    return SizedBox(
      width: double.infinity,
      child: CalmCard(
        radius: 16,
        padding: const EdgeInsets.fromLTRB(14, 12, 14, 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            CalmSectionHeader(title: t.aiFind.reviewTitle),
            const SizedBox(height: 8),
            if (_loading)
              CalmLoading(label: t.aiFind.reviewLoading)
            else if (_review case final review?)
              ..._buildReview(context, review)
            else ...[
              if (_error case final error?) ...[
                CalmStatusBanner(
                  title: t.aiFind.reviewFailed,
                  tone: CalmTone.danger,
                ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 5, 4, 0),
                  child: Text(
                    error,
                    style: TextStyle(fontSize: m.caption, color: c.text2),
                  ),
                ),
              ] else
                Text(
                  t.aiFind.reviewHint,
                  style: TextStyle(
                    fontSize: m.body,
                    color: c.text2,
                    height: 1.5,
                  ),
                ),
              const SizedBox(height: 10),
              CalmButton(
                label: _error == null ? t.aiFind.reviewStart : t.common.retry,
                icon: Icons.auto_awesome_rounded,
                variant: CalmButtonVariant.tonal,
                onPressed: _load,
              ),
            ],
          ],
        ),
      ),
    );
  }

  List<Widget> _buildReview(BuildContext context, Map<String, dynamic> review) {
    final c = context.calm;
    final m = context.calmMetrics;
    final about = '${review['about'] ?? ''}';
    final score = review['score'];
    return [
      SelectableText(
        '${review['verdict']}',
        style: TextStyle(
          fontSize: m.body,
          fontWeight: FontWeight.w600,
          color: c.text,
          height: 1.6,
        ),
      ),
      if (about.isNotEmpty) ...[
        const SizedBox(height: 6),
        SelectableText(
          about,
          style: TextStyle(fontSize: m.body, color: c.text2, height: 1.6),
        ),
      ],
      _Points(
        title: t.aiFind.reviewGood,
        icon: Icons.thumb_up_outlined,
        color: c.success,
        points: asJsonList(review['good']),
      ),
      _Points(
        title: t.aiFind.reviewBad,
        icon: Icons.thumb_down_outlined,
        color: c.danger,
        points: asJsonList(review['bad']),
      ),
      _Points(
        title: t.aiFind.reviewNotes,
        icon: Icons.info_outline_rounded,
        color: c.accent,
        points: asJsonList(review['notes']),
      ),
      const SizedBox(height: 12),
      Text(
        [
          t.aiFind.reviewBasis,
          t.aiFind.reviewComments(count: review['comments'] ?? 0),
          if (score != null) t.aiFind.reviewScore(score: score as Object),
        ].join(' · '),
        style: TextStyle(fontSize: m.caption, color: c.text2),
      ),
    ];
  }
}

class _Points extends StatelessWidget {
  const _Points({
    required this.title,
    required this.icon,
    required this.color,
    required this.points,
  });

  final String title;
  final IconData icon;
  final Color color;
  final List<dynamic> points;

  @override
  Widget build(BuildContext context) {
    if (points.isEmpty) return const SizedBox.shrink();
    final c = context.calm;
    final m = context.calmMetrics;
    return Padding(
      padding: const EdgeInsets.only(top: 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Icon(icon, size: 16, color: color),
              const SizedBox(width: 6),
              Text(
                title,
                style: TextStyle(
                  fontSize: m.label,
                  fontWeight: FontWeight.w600,
                  color: c.text,
                ),
              ),
            ],
          ),
          for (final point in points)
            Padding(
              padding: const EdgeInsets.only(left: 22, top: 4),
              child: Text(
                '$point',
                style: TextStyle(fontSize: m.body, color: c.text, height: 1.5),
              ),
            ),
        ],
      ),
    );
  }
}
