import 'dart:async';
import 'dart:typed_data';

import 'package:auto_route/auto_route.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/config/global/global_setting.dart';
import 'package:zephyr/config/router/router.gr.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/page/ai_find/ai_find.dart';
import 'package:zephyr/plugin/local_comic_plugin.dart';
import 'package:zephyr/provider/plugin_registry_provider.dart';
import 'package:zephyr/type/enum.dart';
import 'package:zephyr/ui/ui.dart';
import 'package:zephyr/widgets/comic_simplify_entry/comic_simplify_entry.dart';
import 'package:zephyr/widgets/comic_simplify_entry/comic_simplify_entry_info.dart';
import 'package:zephyr/widgets/toast.dart';

const int _maxImageBytes = 10 * 1024 * 1024;

/// AI 找漫画：用一句话或一张图描述，结果都是漫画源里能打开的。
@RoutePage()
class AiFindPage extends ConsumerStatefulWidget {
  const AiFindPage({super.key});

  @override
  ConsumerState<AiFindPage> createState() => _AiFindPageState();
}

class _AiFindPageState extends ConsumerState<AiFindPage> {
  final _input = TextEditingController();
  final _scroll = ScrollController();
  AiFindChat _chat = AiFindChat();
  bool _isLoading = true;

  /// 上次的对话没有读出来时不保存，免得把它盖掉。
  bool _canSave = false;
  Uint8List? _image;

  /// 正在进行的查找；取消订阅会断开连接，服务器随之停止。
  AiFindTurn? _current;
  StreamSubscription<Map<String, dynamic>>? _subscription;

  List<AiFindTurn> get _turns => _chat.turns;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final chat = await AiFindChat.load();
      if (!mounted) return;
      _chat = chat;
      _canSave = true;
    } catch (error) {
      if (!mounted) return;
      showErrorToast('$error');
    }
    setState(() => _isLoading = false);
    _scrollToEnd();
  }

  Future<void> _save() async {
    if (!_canSave) return;
    try {
      await _chat.save();
    } catch (error) {
      showErrorToast('$error');
    }
  }

  @override
  void dispose() {
    _current = null;
    unawaited(_subscription?.cancel());
    _input.dispose();
    _scroll.dispose();
    super.dispose();
  }

  Future<void> _pickImage() async {
    const images = XTypeGroup(
      label: 'images',
      extensions: ['jpg', 'jpeg', 'png', 'webp', 'gif'],
      mimeTypes: ['image/jpeg', 'image/png', 'image/webp', 'image/gif'],
      uniformTypeIdentifiers: ['public.image'],
    );
    final file = await openFile(acceptedTypeGroups: const [images]);
    final bytes = await file?.readAsBytes();
    if (bytes == null || !mounted) return;
    if (bytes.length > _maxImageBytes) {
      showWarningToast(t.aiFind.imageTooLarge);
      return;
    }
    setState(() => _image = bytes);
  }

  void _send() {
    final text = _input.text.trim();
    if (_isLoading || _current != null) return;
    if (text.isEmpty && _image == null) return;
    final turn = AiFindTurn(text: text, image: _image);
    _turns.add(turn);
    _input.clear();
    _image = null;
    unawaited(_run(turn));
  }

  /// 不经过输入框，直接问一句。
  void _ask(String text) {
    final turn = AiFindTurn(text: text);
    _turns.add(turn);
    unawaited(_run(turn));
  }

  Future<void> _run(AiFindTurn turn) async {
    setState(() {
      turn.restart();
      _current = turn;
    });
    _scrollToEnd();
    try {
      final events = await ServerSession.instance.requireClient.findComics({
        'sessionId': _chat.sessionId,
        'today': DateTime.now().toIso8601String().substring(0, 10),
        'blocked': globalSetting.maskedKeywords,
        'shown': _chat.shown(turn),
        'summary': _chat.summary,
        'messages': _chat.messages(turn),
      });
      // 等待期间可能已经停止或离开。
      if (_current != turn) {
        unawaited(events.listen(null).cancel());
        return;
      }
      _subscription = events.listen(
        (event) {
          setState(() => _chat.apply(turn, event));
          if (turn.isRunning) _scrollToEnd();
          if (turn.reply != null) unawaited(_save());
        },
        onError: (Object error) => _finish(turn, '$error'),
        onDone: () => _finish(turn, t.aiFind.disconnected),
        cancelOnError: true,
      );
    } catch (error) {
      _finish(turn, '$error');
    }
  }

  /// 结束一次查找；还没有结果时按 [reason] 显示失败。
  void _finish(AiFindTurn turn, String reason) {
    if (_current != turn) return;
    setState(() {
      if (turn.isRunning) turn.error = reason;
      _current = null;
    });
  }

  void _stop() {
    unawaited(_subscription?.cancel());
    if (_current case final turn?) _finish(turn, t.aiFind.stopped);
  }

  Future<void> _editTaste() async {
    final String saved;
    try {
      saved = await AiTaste.load();
    } catch (error) {
      showErrorToast('$error');
      return;
    }
    if (!mounted) return;
    final controller = TextEditingController(text: saved);
    final notes = await showCalmDialog<String>(
      context,
      title: t.aiFind.taste,
      subtitle: t.aiFind.tasteHint,
      icon: Icons.favorite_outline_rounded,
      bodyBuilder: (_) => CalmTextArea(
        controller: controller,
        hintText: t.aiFind.tasteExample,
        minLines: 4,
        maxLines: 10,
        maxLength: 1000,
      ),
      actionsBuilder: (dialogContext) => [
        CalmButton(
          label: t.common.cancel,
          variant: CalmButtonVariant.ghost,
          onPressed: () => Navigator.of(dialogContext).pop(),
        ),
        CalmButton(
          label: t.common.save,
          variant: CalmButtonVariant.primary,
          onPressed: () => Navigator.of(dialogContext).pop(controller.text),
        ),
      ],
    );
    if (notes == null || notes == saved) return;
    try {
      await AiTaste.save(notes);
    } catch (error) {
      showErrorToast('$error');
    }
  }

  void _startOver() {
    _stop();
    setState(() => _chat = AiFindChat());
    _canSave = true;
    unawaited(_save());
  }

  void _scrollToEnd() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_scroll.hasClients) return;
      final end = _scroll.position.maxScrollExtent;
      if (_scroll.offset == end) return;
      _scroll.jumpTo(end);
      // 没显示过的内容高度是估计的，滚过去才知道真正的末尾。
      _scrollToEnd();
    });
  }

  @override
  Widget build(BuildContext context) {
    return CalmPageScaffold(
      title: t.aiFind.title,
      actions: [
        CalmIconButton(
          icon: Icons.favorite_outline_rounded,
          tooltip: t.aiFind.taste,
          onPressed: _editTaste,
        ),
        if (_turns.isNotEmpty)
          CalmIconButton(
            icon: Icons.add_comment_outlined,
            tooltip: t.aiFind.startOver,
            onPressed: _startOver,
          ),
      ],
      body: Column(
        children: [
          Expanded(
            child: _isLoading
                ? const Center(child: CalmLoading())
                : _turns.isEmpty
                ? _Welcome(
                    onExample: (text) => _input.text = text,
                    onByTaste: () => _ask(t.aiFind.byTaste),
                  )
                : ListView(
                    controller: _scroll,
                    padding: const EdgeInsets.fromLTRB(16, 16, 16, 8),
                    children: [
                      for (final turn in _turns)
                        _TurnView(
                          key: ObjectKey(turn),
                          turn: turn,
                          onRetry: turn == _turns.last && _current == null
                              ? () => _run(turn)
                              : null,
                          onMore: turn == _turns.last && _current == null
                              ? () => _ask(t.aiFind.more)
                              : null,
                        ),
                    ],
                  ),
          ),
          _buildComposer(context),
        ],
      ),
    );
  }

  Widget _buildComposer(BuildContext context) {
    final running = _current != null;
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 6, 12, 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (_image case final image?)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  _Picture(bytes: image, height: 72),
                  const SizedBox(width: 6),
                  CalmIconButton(
                    icon: Icons.close_rounded,
                    tooltip: t.aiFind.removeImage,
                    onPressed: () => setState(() => _image = null),
                  ),
                ],
              ),
            ),
          Row(
            children: [
              CalmIconButton(
                icon: Icons.add_photo_alternate_outlined,
                tooltip: t.aiFind.addImage,
                onPressed: _pickImage,
              ),
              const SizedBox(width: 6),
              Expanded(
                child: CalmTextField(
                  controller: _input,
                  hintText: t.aiFind.hint,
                  onSubmitted: (_) => _send(),
                ),
              ),
              const SizedBox(width: 6),
              CalmIconButton(
                icon: running ? Icons.stop_rounded : Icons.send_rounded,
                tooltip: running ? t.aiFind.stop : t.aiFind.send,
                onPressed: running ? _stop : _send,
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _Welcome extends ConsumerWidget {
  const _Welcome({required this.onExample, required this.onByTaste});

  final ValueChanged<String> onExample;
  final VoidCallback onByTaste;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final plugins = ref.watch(pluginRegistryProvider).plugins.values;
    final hasSources = plugins.any(
      (plugin) => plugin.isActive && !isLocalComicPluginId(plugin.uuid),
    );
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(16),
        child: CalmEmptyState(
          icon: Icons.auto_awesome_rounded,
          title: t.aiFind.welcome,
          subtitle: hasSources ? t.aiFind.welcomeHint : t.aiFind.noSources,
          action: !hasSources
              ? const _InstallSourcesButton()
              : Wrap(
                  alignment: WrapAlignment.center,
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    CalmButton(
                      label: t.aiFind.byTaste,
                      icon: Icons.favorite_outline_rounded,
                      variant: CalmButtonVariant.tonal,
                      onPressed: onByTaste,
                    ),
                    for (final example in [
                      t.aiFind.example1,
                      t.aiFind.example2,
                      t.aiFind.example3,
                    ])
                      CalmButton(
                        label: example,
                        onPressed: () => onExample(example),
                      ),
                  ],
                ),
        ),
      ),
    );
  }
}

class _InstallSourcesButton extends StatelessWidget {
  const _InstallSourcesButton();

  @override
  Widget build(BuildContext context) {
    return CalmButton(
      label: t.aiFind.installSources,
      icon: Icons.storefront_outlined,
      variant: CalmButtonVariant.tonal,
      onPressed: () => context.pushRoute(const PluginStoreRoute()),
    );
  }
}

class _TurnView extends StatelessWidget {
  const _TurnView({super.key, required this.turn, this.onRetry, this.onMore});

  final AiFindTurn turn;
  final VoidCallback? onRetry;
  final VoidCallback? onMore;

  @override
  Widget build(BuildContext context) {
    final c = context.calm;
    final m = context.calmMetrics;
    return Padding(
      padding: const EdgeInsets.only(bottom: 20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Align(
            alignment: Alignment.centerRight,
            child: Container(
              margin: const EdgeInsets.only(left: 48, bottom: 12),
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
              decoration: BoxDecoration(
                color: c.accentSoft,
                borderRadius: BorderRadius.circular(16),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  if (turn.image case final image?)
                    _Picture(bytes: image, height: 160),
                  if (turn.image != null && turn.text.isNotEmpty)
                    const SizedBox(height: 8),
                  if (turn.text.isNotEmpty)
                    Text(
                      turn.text,
                      style: TextStyle(
                        fontSize: m.body,
                        color: c.text,
                        height: 1.5,
                      ),
                    ),
                ],
              ),
            ),
          ),
          if (turn.isRunning) ...[
            for (final step in turn.steps)
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: Text(
                  _stepText(step.tool, step.query),
                  style: TextStyle(fontSize: m.label, color: c.text2),
                ),
              ),
            CalmLoading(label: t.aiFind.thinking),
          ],
          if (turn.error case final error?) ...[
            CalmStatusBanner(
              title: t.aiFind.failed,
              tone: CalmTone.danger,
              trailing: onRetry == null
                  ? null
                  : CalmButton(
                      label: t.common.retry,
                      size: CalmButtonSize.xs,
                      onPressed: onRetry,
                    ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 5, 4, 0),
              child: Text(
                error,
                style: TextStyle(fontSize: m.caption, color: c.text2),
              ),
            ),
          ],
          if (turn.reply case final reply? when reply.isNotEmpty)
            Text(
              reply,
              style: TextStyle(fontSize: m.body, color: c.text, height: 1.6),
            ),
          if (turn.remembered.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Text(
                t.aiFind.remembered(note: turn.remembered),
                style: TextStyle(fontSize: m.label, color: c.text2),
              ),
            ),
          // 闲聊或反问时没有查过漫画源，不提示。
          if (turn.reply != null &&
              turn.picks.isEmpty &&
              turn.steps.any(
                (step) =>
                    step.tool == 'search_sources' ||
                    step.tool == 'search_by_tags',
              ))
            const Align(
              alignment: Alignment.centerLeft,
              child: Padding(
                padding: EdgeInsets.only(top: 12),
                child: _InstallSourcesButton(),
              ),
            ),
          for (final pick in turn.picks) _PickView(pick: pick),
          if (onMore != null && turn.picks.isNotEmpty)
            Align(
              alignment: Alignment.centerLeft,
              child: Padding(
                padding: const EdgeInsets.only(top: 14),
                child: CalmButton(
                  label: t.aiFind.more,
                  variant: CalmButtonVariant.tonal,
                  onPressed: onMore,
                ),
              ),
            ),
        ],
      ),
    );
  }

  String _stepText(String tool, String query) => switch (tool) {
    'search_database' => t.aiFind.stepDatabase(query: query),
    'web_search' => t.aiFind.stepWeb(query: query),
    'search_sources' => t.aiFind.stepSources(query: query),
    'search_by_tags' => t.aiFind.stepTags(query: query),
    'get_reading_taste' => t.aiFind.stepTaste,
    'summarize' => t.aiFind.stepSummary,
    _ => query,
  };
}

class _PickView extends ConsumerWidget {
  const _PickView({required this.pick});

  final AiFindPick pick;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final c = context.calm;
    final m = context.calmMetrics;
    final registry = ref.watch(pluginRegistryProvider);
    return Align(
      alignment: Alignment.centerLeft,
      child: Container(
        // 卡片有最大宽度并且居中，不限制的话会和文字对不齐。
        constraints: const BoxConstraints(maxWidth: kDetailRowMaxWidth),
        padding: const EdgeInsets.only(top: 14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            ComicSimplifyEntry(
              info: pick.comic,
              type: ComicEntryType.normal,
              detailed: true,
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(6, 8, 6, 0),
              child: Text(
                pick.reason,
                style: TextStyle(
                  fontSize: m.bodyCompact,
                  color: c.text,
                  height: 1.5,
                ),
              ),
            ),
            if (pick.tags.isNotEmpty)
              Padding(
                padding: const EdgeInsets.fromLTRB(6, 4, 6, 0),
                child: Text(
                  pick.tags.join(' · '),
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: m.label, color: c.text2),
                ),
              ),
            Padding(
              padding: const EdgeInsets.fromLTRB(6, 2, 6, 0),
              child: Text(
                t.aiFind.source(name: registry.pluginName(pick.comic.from)),
                style: TextStyle(fontSize: m.caption, color: c.text2),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _Picture extends StatelessWidget {
  const _Picture({required this.bytes, required this.height});

  final Uint8List bytes;
  final double height;

  @override
  Widget build(BuildContext context) {
    return ClipRRect(
      borderRadius: BorderRadius.circular(10),
      child: Image.memory(
        bytes,
        height: height,
        fit: BoxFit.contain,
        semanticLabel: t.aiFind.image,
        errorBuilder: (_, _, _) =>
            Icon(Icons.broken_image_outlined, color: context.calm.text3),
      ),
    );
  }
}
