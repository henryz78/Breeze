import 'dart:async';
import 'dart:typed_data';

import 'package:auto_route/auto_route.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:intl/intl.dart';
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
import 'package:zephyr/util/text/chinese_convert.dart';
import 'package:zephyr/widgets/comic_cover_transition.dart';
import 'package:zephyr/widgets/comic_simplify_entry/comic_simplify_entry_info.dart';
import 'package:zephyr/widgets/comic_simplify_entry/cover.dart';
import 'package:zephyr/widgets/comic_simplify_entry/detail_columns.dart';
import 'package:zephyr/widgets/comic_simplify_entry/favorite_badge.dart';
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
  Uint8List? _image;

  /// 可以切换的模型，第一个是默认的；读不到时不显示，由服务器用默认的。
  List<String> _models = const [];
  AiFindOptions _options = const AiFindOptions();

  double _keyboardHeight = 0;

  /// 正在进行的查找；取消订阅会断开连接，服务器随之停止。
  AiFindTurn? _current;
  StreamSubscription<Map<String, dynamic>>? _subscription;

  List<AiFindTurn> get _turns => _chat.turns;

  /// 选过的模型可能已经被管理员取消。
  String get _model => _models.contains(_options.model)
      ? _options.model
      : _models.firstOrNull ?? '';

  @override
  void initState() {
    super.initState();
    unawaited(_loadOptions());
    // 接着上次的聊。
    unawaited(
      _open(() async {
        final chats = await AiFindChat.list();
        return chats.isEmpty
            ? AiFindChat()
            : await AiFindChat.load(chats.first.id);
      }),
    );
  }

  /// 键盘弹出时，把最后的内容留在输入框上方。
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final height = MediaQuery.viewInsetsOf(context).bottom;
    if (height > _keyboardHeight) _scrollToEnd();
    _keyboardHeight = height;
  }

  Future<void> _loadOptions() => _try(() async {
    final models = await ServerSession.instance.requireClient.aiModels();
    final options = await AiFindOptions.load();
    if (!mounted) return;
    setState(() {
      _models = models;
      _options = options;
    });
  });

  void _setOptions(AiFindOptions options) {
    setState(() => _options = options);
    unawaited(_try(options.save));
  }

  /// 换成另一段对话；正在进行的查找随之停止。
  Future<void> _open(Future<AiFindChat> Function() load) async {
    _stop();
    setState(() => _isLoading = true);
    await _try(() async {
      final chat = await load();
      if (mounted) _chat = chat;
    });
    if (!mounted) return;
    setState(() => _isLoading = false);
    _scrollToEnd();
  }

  void _startNew() => unawaited(_open(() async => AiFindChat()));

  Future<void> _showHistory() async {
    List<AiFindChatInfo>? chats;
    await _try(() async => chats = await AiFindChat.list());
    if (chats == null || !mounted) return;
    final id = await showCalmDialog<String>(
      context,
      title: t.aiFind.history,
      icon: Icons.history_rounded,
      bodyBuilder: (_) => _History(
        chats: chats!,
        currentId: _chat.sessionId,
        onDeleted: (id) {
          if (id == _chat.sessionId) _startNew();
        },
      ),
    );
    if (id == null || id == _chat.sessionId || !mounted) return;
    await _open(() => AiFindChat.load(id));
  }

  Future<void> _try(Future<void> Function() action) async {
    try {
      await action();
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
    _closeKeyboard();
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
        'model': _model,
        'thinking': _options.thinking,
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
          if (turn.reply != null) unawaited(_try(_chat.save));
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

  void _closeKeyboard() => FocusManager.instance.primaryFocus?.unfocus();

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
        CalmIconButton(
          icon: Icons.history_rounded,
          tooltip: t.aiFind.history,
          onPressed: _isLoading ? null : _showHistory,
        ),
        if (_turns.isNotEmpty)
          CalmIconButton(
            icon: Icons.add_comment_outlined,
            tooltip: t.aiFind.newChat,
            onPressed: _isLoading ? null : _startNew,
          ),
      ],
      body: Column(
        children: [
          Expanded(
            // 滑动时不收键盘，点一下空白处才收。
            child: GestureDetector(
              behavior: HitTestBehavior.translucent,
              onTap: _closeKeyboard,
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
          ),
          _buildComposer(context),
        ],
      ),
    );
  }

  Widget _buildOptions() {
    final model = _model;
    return Row(
      children: [
        Flexible(
          child: CalmPopupMenuButton<String>(
            entries: [
              for (final name in _models)
                CalmPopupMenuEntry.item(
                  value: name,
                  label: name,
                  icon: name == model
                      ? Icons.radio_button_checked_rounded
                      : Icons.radio_button_off_rounded,
                ),
            ],
            onSelected: (name) => _setOptions(
              AiFindOptions(model: name, thinking: _options.thinking),
            ),
            // 点击由菜单处理，这里只借用按钮的样子。
            child: IgnorePointer(
              child: FittedBox(
                fit: BoxFit.scaleDown,
                child: CalmButton(
                  // 斜杠前面是厂商，菜单里有全名。
                  label: model.split('/').last,
                  trailingIcon: Icons.expand_more_rounded,
                  size: CalmButtonSize.xs,
                  onPressed: () {},
                ),
              ),
            ),
          ),
        ),
        const SizedBox(width: 8),
        Tooltip(
          message: t.aiFind.thinkHint,
          child: CalmFilterChip(
            label: t.aiFind.think,
            selected: _options.thinking,
            onSelected: (thinking) => _setOptions(
              AiFindOptions(model: _options.model, thinking: thinking),
            ),
          ),
        ),
      ],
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
          if (_models.isNotEmpty)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: _buildOptions(),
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
                  onTapOutside: (_) {},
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

/// 对话记录：点一下接着聊，也可以删除。
class _History extends StatefulWidget {
  const _History({
    required this.chats,
    required this.currentId,
    required this.onDeleted,
  });

  final List<AiFindChatInfo> chats;
  final String currentId;
  final ValueChanged<String> onDeleted;

  @override
  State<_History> createState() => _HistoryState();
}

class _HistoryState extends State<_History> {
  late final List<AiFindChatInfo> _chats = [...widget.chats];

  Future<void> _delete(AiFindChatInfo chat) async {
    final confirmed = await showCalmDialog<bool>(
      context,
      title: t.aiFind.deleteChat,
      subtitle: chat.title,
      icon: Icons.delete_outline_rounded,
      tone: CalmTone.danger,
      bodyBuilder: (_) => Text(t.aiFind.deleteChatConfirm),
      actionsBuilder: (dialogContext) => [
        CalmButton(
          label: t.common.cancel,
          variant: CalmButtonVariant.ghost,
          onPressed: () => Navigator.of(dialogContext).pop(false),
        ),
        CalmButton(
          label: t.common.delete,
          variant: CalmButtonVariant.danger,
          onPressed: () => Navigator.of(dialogContext).pop(true),
        ),
      ],
    );
    if (confirmed != true) return;
    try {
      await AiFindChat.delete(chat.id);
    } catch (error) {
      showErrorToast('$error');
      return;
    }
    widget.onDeleted(chat.id);
    if (mounted) setState(() => _chats.remove(chat));
  }

  @override
  Widget build(BuildContext context) {
    if (_chats.isEmpty) return CalmStatusBanner(title: t.aiFind.noHistory);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final chat in _chats)
          CalmListTile(
            title: chat.title,
            subtitle: DateFormat('yyyy/M/d HH:mm').format(chat.time),
            trailing: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (chat.id == widget.currentId)
                  CalmBadge(label: t.aiFind.currentChat),
                CalmIconButton(
                  icon: Icons.delete_outline_rounded,
                  tooltip: t.aiFind.deleteChat,
                  onPressed: () => _delete(chat),
                ),
              ],
            ),
            onTap: () => Navigator.of(context).pop(chat.id),
          ),
      ],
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
          if (turn.picks.isNotEmpty) _Picks(picks: turn.picks),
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

/// 推荐的漫画排成小卡片，宽屏两列，同一行一样高。
class _Picks extends StatelessWidget {
  const _Picks({required this.picks});

  final List<AiFindPick> picks;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final columns = detailColumnCount(constraints.maxWidth);
        return Column(
          children: [
            for (var start = 0; start < picks.length; start += columns)
              Padding(
                padding: const EdgeInsets.only(top: 10),
                child: IntrinsicHeight(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: 10,
                    children: [
                      for (var i = start; i < start + columns; i++)
                        Expanded(
                          child: i < picks.length
                              ? _PickCard(pick: picks[i])
                              : const SizedBox.shrink(),
                        ),
                    ],
                  ),
                ),
              ),
          ],
        );
      },
    );
  }
}

class _PickCard extends ConsumerWidget {
  const _PickCard({required this.pick});

  final AiFindPick pick;

  void _open(
    BuildContext context,
    ComicSimplifyEntryInfo comic, {
    ComicCoverFlight? coverFlight,
  }) {
    context.pushRoute(
      ComicInfoRoute(
        coverFlight: coverFlight,
        comicId: comic.id,
        type: ComicEntryType.normal,
        from: comic.from,
      ),
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final c = context.calm;
    final m = context.calmMetrics;
    final registry = ref.watch(pluginRegistryProvider);
    final comic = pick.comic;
    // 资料形如「分类: 校园 / 恋爱」「状态: END」：多个值的当作标签，单个值的跟在作者后面。
    final facts = [comic.author.trim()];
    final tags = <String>[];
    for (final line in comic.metadata) {
      final value = line.substring(line.indexOf(': ') + 1).trim();
      if (value.contains(' / ')) {
        tags.addAll(value.split(' / '));
      } else {
        facts.add(switch (value) {
          'END' => t.aiFind.ended,
          'ONGOING' => t.aiFind.ongoing,
          _ => value,
        });
      }
    }
    facts.removeWhere((fact) => fact.isEmpty);
    tags.addAll(pick.tags);
    final small = TextStyle(fontSize: m.label, color: c.text2, height: 1.4);
    return CalmCard(
      padding: EdgeInsets.zero,
      radius: 14,
      child: Material(
        type: MaterialType.transparency,
        child: InkWell(
          borderRadius: BorderRadius.circular(14),
          onTap: () => _open(
            context,
            comic,
            coverFlight: CoverWidget.flightFrom(context, title: comic.title),
          ),
          child: Padding(
            padding: const EdgeInsets.all(8),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    spacing: 12,
                    children: [
                      Align(
                        alignment: Alignment.topCenter,
                        child: SizedBox(
                          width: 96,
                          height: 128,
                          child: CoverWidget(
                            fileServer: comic.fileServer,
                            path: comic.path,
                            id: comic.id,
                            pictureType: comic.pictureType,
                            from: comic.from,
                            cornerRadius: 8,
                            width: 96,
                            height: 128,
                            foreground: Stack(
                              children: [
                                Positioned(
                                  left: 6,
                                  top: 6,
                                  child: ComicFavoriteBadge(
                                    from: comic.from,
                                    comicId: comic.id,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                          children: [
                            Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              spacing: 4,
                              children: [
                                Text(
                                  convertChineseForDisplay(comic.title),
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: m.body,
                                    fontWeight: FontWeight.w600,
                                    color: c.text,
                                    height: 1.3,
                                  ),
                                ),
                                if (facts.isNotEmpty)
                                  Text(
                                    convertChineseForDisplay(facts.join(' · ')),
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: small,
                                  ),
                                Text(
                                  pick.reason,
                                  maxLines: 6,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: m.bodyCompact,
                                    color: c.text,
                                    height: 1.5,
                                  ),
                                ),
                              ],
                            ),
                            Padding(
                              padding: const EdgeInsets.only(top: 6),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                spacing: 2,
                                children: [
                                  if (tags.isNotEmpty)
                                    Text(
                                      convertChineseForDisplay(tags.join(' · ')),
                                      maxLines: 2,
                                      overflow: TextOverflow.ellipsis,
                                      style: small,
                                    ),
                                  Text(
                                    t.aiFind.source(
                                      name: registry.pluginName(comic.from),
                                    ),
                                    style: small,
                                  ),
                                ],
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
                if (pick.others.isNotEmpty) ...[
                  Divider(height: 17, color: c.border),
                  Text(t.aiFind.versions, style: small),
                ],
                for (final other in pick.others)
                  InkWell(
                    borderRadius: BorderRadius.circular(8),
                    onTap: () => _open(context, other.comic),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(vertical: 5),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        spacing: 2,
                        children: [
                          // 版本常常只写在书名里，照原样显示，不转换。
                          Text.rich(
                            TextSpan(
                              children: [
                                TextSpan(
                                  text: registry.pluginName(other.comic.from),
                                  style: TextStyle(
                                    color: c.accent,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                                TextSpan(text: '  ${other.comic.title}'),
                              ],
                            ),
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: small.copyWith(color: c.text),
                          ),
                          if (other.tags.isNotEmpty)
                            Text(
                              convertChineseForDisplay(other.tags.join(' · ')),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: small,
                            ),
                        ],
                      ),
                    ),
                  ),
              ],
            ),
          ),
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
