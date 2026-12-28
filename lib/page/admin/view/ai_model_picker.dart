import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/ui/ui.dart';

/// 从服务商拉取模型后勾选，也可以直接输入模型名；第一个是默认的。
class AiModelPicker extends StatefulWidget {
  const AiModelPicker({
    super.key,
    required this.client,
    required this.selected,
    required this.onChanged,
  });

  final BreezeServerClient client;
  final List<String> selected;
  final ValueChanged<List<String>> onChanged;

  @override
  State<AiModelPicker> createState() => _AiModelPickerState();
}

class _AiModelPickerState extends State<AiModelPicker> {
  final TextEditingController _query = TextEditingController();

  /// 已选的排在前面；勾选时不重新排序，免得点一下就跳走。
  late List<({String id, String name})> _models = [
    for (final id in widget.selected) (id: id, name: ''),
  ];
  String _error = '';
  bool _fetching = false;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _fetch() async {
    setState(() {
      _fetching = true;
      _error = '';
    });
    try {
      final models = await widget.client.fetchAiModels();
      if (!mounted) return;
      final names = {for (final model in models) model.id: model.name};
      setState(() {
        _models = [
          for (final id in widget.selected) (id: id, name: names[id] ?? ''),
          for (final model in models)
            if (!widget.selected.contains(model.id)) model,
        ];
      });
    } catch (error) {
      if (!mounted) return;
      final needsAddress =
          error is BreezeServerException && error.reason == 'ai_not_configured';
      setState(
        () => _error = needsAddress ? t.admin.modelsNeedAddress : '$error',
      );
    } finally {
      if (mounted) setState(() => _fetching = false);
    }
  }

  void _toggle(String id, bool isSelected) => widget.onChanged([
    for (final model in widget.selected)
      if (model != id) model,
    if (isSelected) id,
  ]);

  void _add(String id) {
    if (id.isEmpty) return;
    if (_models.every((model) => model.id != id)) {
      _models.insert(0, (id: id, name: ''));
    }
    _query.clear();
    _toggle(id, true);
  }

  @override
  Widget build(BuildContext context) {
    final selected = widget.selected;
    final query = _query.text.trim();
    final keyword = query.toLowerCase();
    final shown = [
      for (final model in _models)
        if ('${model.id}\n${model.name}'.toLowerCase().contains(keyword)) model,
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: CalmTextField(
                controller: _query,
                hintText: t.admin.modelSearch,
                onChanged: (_) => setState(() {}),
              ),
            ),
            const SizedBox(width: 8),
            CalmButton(
              label: t.admin.fetchModels,
              variant: CalmButtonVariant.tonal,
              loading: _fetching,
              onPressed: _fetching ? null : _fetch,
            ),
          ],
        ),
        const SizedBox(height: 8),
        if (_error.isNotEmpty) ...[
          CalmStatusBanner(title: _error, tone: CalmTone.danger),
          const SizedBox(height: 8),
        ],
        ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 280),
          child: ListView.builder(
            shrinkWrap: true,
            itemCount: shown.length,
            itemBuilder: (_, index) {
              final (:id, :name) = shown[index];
              return CalmCheckboxTile(
                label: name.isEmpty ? id : name,
                subtitle: name.isEmpty ? null : id,
                value: selected.contains(id),
                onChanged: (value) => _toggle(id, value),
              );
            },
          ).withWindowsWheel(),
        ),
        if (query.isNotEmpty && _models.every((model) => model.id != query))
          CalmButton(
            label: t.admin.addModel(name: query),
            icon: Icons.add_rounded,
            variant: CalmButtonVariant.ghost,
            onPressed: () => _add(query),
          ),
        if (selected.length > 1)
          CalmPopupMenuButton<String>(
            entries: [
              for (final id in selected)
                CalmPopupMenuEntry.item(value: id, label: id),
            ],
            onSelected: (id) => widget.onChanged([
              id,
              for (final model in selected)
                if (model != id) model,
            ]),
            child: CalmListTile(
              title: t.admin.defaultModel,
              subtitle: selected.first,
              trailing: Icon(
                Icons.expand_more_rounded,
                size: 18,
                color: context.calm.text3,
              ),
            ),
          ),
      ],
    );
  }
}
