import 'dart:math' as math;

import 'package:auto_route/auto_route.dart';
import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/config/router/router.gr.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_auth.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/page/admin/admin_overview.dart';
import 'package:zephyr/page/admin/view/ai_model_picker.dart';
import 'package:zephyr/page/ai_find/ai_find.dart';
import 'package:zephyr/page/setting/common/setting_ui.dart';
import 'package:zephyr/page/setting/global/server_account_section.dart';
import 'package:zephyr/page/setting/global/server_storage_section.dart';
import 'package:zephyr/service/download/download_service_manager.dart';
import 'package:zephyr/service/update/check_update.dart';
import 'package:zephyr/util/platform/page_reload.dart';
import 'package:zephyr/util/platform/platform_compat.dart';
import 'package:zephyr/widgets/error_view.dart';
import 'package:zephyr/widgets/server_login.dart';
import 'package:zephyr/widgets/toast.dart';

/// 管理服务器：运行状态、AI 用量、设置、登录的设备、数据与最近的错误。
@RoutePage()
class AdminPage extends StatefulWidget {
  const AdminPage({super.key});

  @override
  State<AdminPage> createState() => _AdminPageState();
}

class _AdminPageState extends State<AdminPage> {
  final BreezeServerClient _client = ServerSession.instance.requireClient;
  AdminOverview? _overview;
  ServerAuthStatus _status = const ServerAuthStatus();
  String _version = '';
  String _error = '';
  bool _loading = true;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() => _loading = true);
    try {
      final json = await _client.adminOverview();
      final status = await _client.authStatus();
      final version = await getAppVersion();
      if (!mounted) return;
      setState(() {
        _overview = AdminOverview.fromJson(json);
        _status = status;
        _version = version;
        _error = '';
      });
      if (isWeb) {
        DownloadServiceManager.instance.saveToDevice = status.downloadToDevice;
        aiFindAvailable = status.aiEnabled;
      }
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _edit(AdminOption option, AdminOptionState state) async {
    final saved = await showCalmDialog<bool>(
      context,
      title: _titleOf(option),
      icon: Icons.tune_rounded,
      bodyBuilder: (_) =>
          _OptionForm(client: _client, option: option, state: state),
    );
    if (saved != true) return;
    showSuccessToast(t.admin.saved);
    await _load();
  }

  Future<void> _signOut(AdminSession session) async {
    final confirmed = await showCalmDialog<bool>(
      context,
      title: t.serverAuth.logout,
      subtitle: _deviceName(session),
      icon: Icons.logout_rounded,
      bodyBuilder: (_) => CalmStatusBanner(title: t.admin.signOutConfirm),
      actionsBuilder: (dialogContext) => [
        CalmButton(
          label: t.common.cancel,
          variant: CalmButtonVariant.ghost,
          onPressed: () => Navigator.of(dialogContext).pop(false),
        ),
        CalmButton(
          label: t.serverAuth.logout,
          variant: CalmButtonVariant.danger,
          onPressed: () => Navigator.of(dialogContext).pop(true),
        ),
      ],
    );
    if (confirmed != true) return;
    try {
      await _client.deleteSession(session.id);
      await _load();
    } catch (error) {
      showErrorToast('$error');
    }
  }

  Future<void> _reset() async {
    final done = await showCalmDialog<bool>(
      context,
      title: t.admin.reset,
      icon: Icons.delete_forever_outlined,
      tone: CalmTone.danger,
      bodyBuilder: (_) =>
          _ResetForm(client: _client, needsPassword: _status.required),
    );
    if (done != true) return;
    showSuccessToast(t.admin.resetDone);
    // 页面里还留着旧的设置和收藏，要重新加载。
    reloadPage();
  }

  @override
  Widget build(BuildContext context) {
    final overview = _overview;
    return SettingPageShell(
      title: t.admin.title,
      actions: [
        CalmIconButton(
          icon: Icons.refresh_rounded,
          tooltip: t.common.refresh,
          loading: _loading,
          onPressed: _loading ? null : _load,
        ),
      ],
      child: switch (overview) {
        _ when _error.isNotEmpty => ErrorView(
          errorMessage: _error,
          onRetry: _load,
        ),
        null => const Center(child: CalmLoading()),
        final overview? => ListView(
          padding: kSettingPagePadding,
          children: [
            settingSectionTitle(context, t.admin.status),
            _StatusCard(overview: overview, version: _version),
            const SizedBox(height: 12),
            const ServerStorageSection(
              fields: [
                ServerStorageField.cache,
                ServerStorageField.downloads,
                ServerStorageField.database,
              ],
            ),
            settingSectionTitle(context, t.admin.aiUsage),
            _AiUsageCard(days: overview.aiUsage),
            settingSectionTitle(context, t.admin.settings),
            settingCardGroup([
              for (final MapEntry(key: option, value: state)
                  in overview.options.entries)
                settingActionTile(
                  icon: _iconOf(option),
                  title: _titleOf(option),
                  subtitle: _valueText(option, state),
                  trailing: state.edited
                      ? CalmBadge(label: t.admin.edited)
                      : null,
                  onTap: () => _edit(option, state),
                ),
            ]),
            _Note(t.admin.settingsHint),
            if (_status.required) ...[
              settingSectionTitle(context, t.admin.devices),
              settingCardGroup([
                for (final session in overview.sessions)
                  settingActionTile(
                    icon: Icons.devices_rounded,
                    title: _deviceName(session),
                    subtitle: [
                      t.admin.lastSeen(time: _timeText(session.lastSeenAt)),
                      if (session.ip.isNotEmpty) session.ip,
                    ].join(' · '),
                    trailing: session.isCurrent
                        ? CalmBadge(label: t.admin.thisDevice)
                        : CalmButton(
                            label: t.admin.signOut,
                            size: CalmButtonSize.xs,
                            onPressed: () => _signOut(session),
                          ),
                  ),
              ]),
            ],
            const ServerAccountSection(),
            settingSectionTitle(context, t.admin.data),
            settingCardGroup([
              settingActionTile(
                icon: Icons.archive_outlined,
                title: t.dataBackup.title,
                subtitle: t.admin.backupSubtitle,
                onTap: () => context.pushRoute(const DataBackupRoute()),
              ),
              settingActionTile(
                icon: Icons.delete_forever_outlined,
                title: t.admin.reset,
                subtitle: t.admin.resetSubtitle,
                onTap: _reset,
              ),
            ]),
            settingSectionTitle(context, t.admin.errors),
            _ErrorsCard(errors: overview.errors),
            _Note(t.admin.errorsHint),
          ],
        ),
      },
    );
  }
}

String _titleOf(AdminOption option) => switch (option) {
  AdminOption.aiBaseUrl => t.admin.aiBaseUrl,
  AdminOption.aiModel => t.admin.aiModel,
  AdminOption.aiKey => t.admin.aiKey,
  AdminOption.aiExtraBody => t.admin.aiExtraBody,
  AdminOption.tavilyKey => t.admin.tavilyKey,
  AdminOption.downloadTarget => t.admin.downloadTarget,
  AdminOption.cacheLimit => t.admin.cacheLimit,
};

IconData _iconOf(AdminOption option) => switch (option) {
  AdminOption.aiBaseUrl => Icons.link_rounded,
  AdminOption.aiModel => Icons.auto_awesome_outlined,
  AdminOption.aiKey => Icons.key_outlined,
  AdminOption.aiExtraBody => Icons.data_object_rounded,
  AdminOption.tavilyKey => Icons.travel_explore_rounded,
  AdminOption.downloadTarget => Icons.download_outlined,
  AdminOption.cacheLimit => Icons.bolt_outlined,
};

String _valueText(AdminOption option, AdminOptionState state) {
  if (option == AdminOption.downloadTarget) {
    return _savesToDevice(state) ? t.admin.toDevice : t.admin.toServer;
  }
  if (!state.filled) {
    return option == AdminOption.cacheLimit
        ? t.admin.unlimited
        : t.admin.notFilled;
  }
  if (option == AdminOption.aiModel) return _modelsOf(state).join('、');
  return option.isSecret ? t.admin.filled : state.value;
}

/// 多个模型用逗号隔开，第一个是默认的。
List<String> _modelsOf(AdminOptionState state) => [
  for (final model in state.value.split(','))
    if (model.trim().isNotEmpty) model.trim(),
];

bool _savesToDevice(AdminOptionState state) => state.value.trim() == 'device';

String _deviceName(AdminSession session) {
  final name = deviceNameOf(session.device);
  return name.isEmpty ? t.admin.unknownDevice : name;
}

String _timeText(DateTime time) => DateFormat('M/d HH:mm').format(time);

String _uptimeText(Duration uptime) => uptime.inDays > 0
    ? t.admin.daysHours(d: uptime.inDays, h: uptime.inHours % 24)
    : t.stats.hoursMinutes(h: uptime.inHours, m: uptime.inMinutes % 60);

class _Note extends StatelessWidget {
  const _Note(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(6, 6, 6, 0),
      child: Text(
        text,
        style: TextStyle(
          fontSize: context.calmMetrics.caption,
          color: context.calm.text3,
        ),
      ),
    );
  }
}

class _StatusCard extends StatelessWidget {
  const _StatusCard({required this.overview, required this.version});

  final AdminOverview overview;
  final String version;

  @override
  Widget build(BuildContext context) {
    return settingCardGroup([
      CalmListTile(
        leading: settingTileIcon(Icons.dns_outlined),
        title: t.admin.uptime(time: _uptimeText(overview.uptime)),
        subtitle: t.admin.version(version: version),
      ),
      for (final (title, space) in [
        (t.admin.memory, overview.memory),
        (t.admin.disk, overview.disk),
      ])
        if (space != null && space.total > 0)
          Padding(
            padding: const EdgeInsets.all(14),
            child: CalmProgressBar(
              value: math.min(1, space.used / space.total),
              label: title,
              trailingText:
                  '${formatServerStorageSize(space.used)} / '
                  '${formatServerStorageSize(space.total)}',
            ),
          ),
    ]);
  }
}

class _AiUsageCard extends StatelessWidget {
  const _AiUsageCard({required this.days});

  final List<AiUsageDay> days;

  @override
  Widget build(BuildContext context) {
    if (days.every((day) => day.calls == 0)) {
      return CalmStatusBanner(title: t.admin.aiUsageNone);
    }
    final peak = days.map((day) => day.tokens).reduce(math.max);
    final number = NumberFormat.decimalPattern();
    return CalmCard(
      child: Column(
        children: [
          for (final (index, day) in days.indexed) ...[
            if (index > 0) const SizedBox(height: 14),
            CalmProgressBar(
              value: peak == 0 ? 0 : day.tokens / peak,
              label: DateFormat('M/d').format(day.day),
              trailingText: [
                t.admin.calls(n: day.calls),
                t.admin.tokens(n: number.format(day.tokens)),
                if (day.failures > 0) t.admin.failures(n: day.failures),
              ].join(' · '),
            ),
          ],
        ],
      ),
    );
  }
}

class _ErrorsCard extends StatelessWidget {
  const _ErrorsCard({required this.errors});

  final List<AdminError> errors;

  @override
  Widget build(BuildContext context) {
    if (errors.isEmpty) {
      return CalmStatusBanner(
        title: t.admin.noErrors,
        tone: CalmTone.success,
      );
    }
    final c = context.calm;
    final m = context.calmMetrics;
    return settingCardGroup([
      for (final error in errors)
        Padding(
          padding: const EdgeInsets.all(12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                [
                  _timeText(error.at),
                  if (error.count > 1) t.admin.times(n: error.count),
                ].join(' · '),
                style: TextStyle(fontSize: m.caption, color: c.text3),
              ),
              const SizedBox(height: 4),
              // 可以选中复制。
              SelectableText(
                error.message,
                style: TextStyle(fontSize: m.bodyCompact, color: c.text2),
              ),
            ],
          ),
        ),
    ]);
  }
}

class _OptionForm extends StatefulWidget {
  const _OptionForm({
    required this.client,
    required this.option,
    required this.state,
  });

  final BreezeServerClient client;
  final AdminOption option;
  final AdminOptionState state;

  @override
  State<_OptionForm> createState() => _OptionFormState();
}

class _OptionFormState extends State<_OptionForm> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.state.value,
  );
  late bool _toDevice = _savesToDevice(widget.state);
  late List<String> _models = _modelsOf(widget.state);
  String _error = '';
  bool _saving = false;

  AdminOption get _option => widget.option;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _submit() {
    if (_option == AdminOption.downloadTarget) {
      _save(_toDevice ? 'device' : 'server');
      return;
    }
    if (_option == AdminOption.aiModel) {
      _save(_models.join(','));
      return;
    }
    final value = _controller.text.trim();
    // 看不到原来的密钥，空着提交多半是误点。
    if (_option.isSecret && value.isEmpty) return;
    _save(value);
  }

  /// `null` 表示恢复部署时填的值。
  Future<void> _save(String? value) async {
    if (_saving) return;
    setState(() {
      _saving = true;
      _error = '';
    });
    try {
      await widget.client.updateAdminSettings({_option.envName: value});
      if (mounted) Navigator.of(context).pop(true);
    } catch (error) {
      if (!mounted) return;
      final isInvalid =
          error is BreezeServerException && error.reason == 'invalid_setting';
      setState(() {
        _saving = false;
        _error = isInvalid ? t.admin.invalid : '$error';
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_option == AdminOption.downloadTarget)
          CalmSegmentedControl<bool>(
            value: _toDevice,
            onChanged: (value) => setState(() => _toDevice = value),
            options: [
              (value: true, label: t.admin.toDevice, icon: null),
              (value: false, label: t.admin.toServer, icon: null),
            ],
          )
        else if (_option == AdminOption.aiModel)
          AiModelPicker(
            client: widget.client,
            selected: _models,
            onChanged: (models) => setState(() => _models = models),
          )
        else
          CalmTextField(
            controller: _controller,
            hintText: switch (_option) {
              AdminOption.aiBaseUrl => 'https://example.com/v1',
              AdminOption.aiExtraBody => '{"temperature":0.5}',
              AdminOption.aiKey ||
              AdminOption.tavilyKey => t.admin.secretHint,
              AdminOption.cacheLimit => t.admin.unlimited,
              _ => null,
            },
            obscureText: _option.isSecret,
            keyboardType: _option == AdminOption.cacheLimit
                ? TextInputType.number
                : null,
            onSubmitted: (_) => _submit(),
          ),
        if (_option.isSecret) _Note(t.admin.secretNote),
        if (_option == AdminOption.aiModel) _Note(t.admin.modelsHint),
        const SizedBox(height: 12),
        if (_error.isNotEmpty) ...[
          CalmStatusBanner(title: _error, tone: CalmTone.danger),
          const SizedBox(height: 12),
        ],
        CalmButton(
          label: t.common.save,
          variant: CalmButtonVariant.primary,
          expand: true,
          loading: _saving,
          onPressed: _saving ? null : _submit,
        ),
        if (widget.state.edited) ...[
          const SizedBox(height: 8),
          CalmButton(
            label: t.admin.restore,
            variant: CalmButtonVariant.ghost,
            expand: true,
            onPressed: _saving ? null : () => _save(null),
          ),
        ],
      ],
    );
  }
}

class _ResetForm extends StatefulWidget {
  const _ResetForm({required this.client, required this.needsPassword});

  final BreezeServerClient client;
  final bool needsPassword;

  @override
  State<_ResetForm> createState() => _ResetFormState();
}

class _ResetFormState extends State<_ResetForm> {
  final TextEditingController _password = TextEditingController();
  String _error = '';
  bool _clearing = false;

  @override
  void dispose() {
    _password.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_clearing) return;
    setState(() {
      _clearing = true;
      _error = '';
    });
    try {
      await widget.client.resetServerData(_password.text);
      if (mounted) Navigator.of(context).pop(true);
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _clearing = false;
        _error = switch (error) {
          BreezeServerException(reason: 'wrong_password') ||
          BreezeServerException(
            reason: 'too_many_attempts',
          ) => describeServerAuthError(error),
          _ => '$error',
        };
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        CalmStatusBanner(title: t.admin.resetWarning, tone: CalmTone.warning),
        const SizedBox(height: 12),
        if (widget.needsPassword) ...[
          CalmTextField(
            controller: _password,
            hintText: t.serverAuth.currentPassword,
            obscureText: true,
            autofillHints: const [AutofillHints.password],
            onSubmitted: (_) => _submit(),
          ),
          const SizedBox(height: 12),
        ],
        if (_error.isNotEmpty) ...[
          CalmStatusBanner(title: _error, tone: CalmTone.danger),
          const SizedBox(height: 12),
        ],
        CalmButton(
          label: t.admin.reset,
          variant: CalmButtonVariant.danger,
          expand: true,
          loading: _clearing,
          onPressed: _clearing ? null : _submit,
        ),
      ],
    );
  }
}
