import 'package:material_ui/material_ui.dart';
import 'package:zephyr/config/client_mode/app_client_mode.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_auth.dart';
import 'package:zephyr/network/server/server_session.dart';
import 'package:zephyr/page/setting/common/setting_ui.dart';
import 'package:zephyr/widgets/server_login.dart';
import 'package:zephyr/widgets/toast.dart';

/// 设置里的「账号与登录」：修改密码与退出登录。
class ServerAccountSection extends StatefulWidget {
  const ServerAccountSection({super.key, this.client});

  /// 可注入的客户端；为空时取当前会话。
  final BreezeServerClient? client;

  @override
  State<ServerAccountSection> createState() => _ServerAccountSectionState();
}

class _ServerAccountSectionState extends State<ServerAccountSection> {
  late final BreezeServerClient? _client =
      widget.client ?? ServerSession.instance.client;
  ServerAuthStatus? _status;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final status = await _client?.authStatus();
      if (mounted) setState(() => _status = status);
    } catch (_) {
      // 读不到状态时不展示这一节。
    }
  }

  Future<void> _changePassword() async {
    final client = _client;
    if (client == null) return;
    final changed = await showCalmDialog<bool>(
      context,
      title: t.serverAuth.changePassword,
      subtitle: t.serverAuth.changePasswordSubtitle,
      icon: Icons.key_rounded,
      bodyBuilder: (_) => _ChangePasswordForm(client: client),
    );
    if (changed == true) showSuccessToast(t.serverAuth.passwordChanged);
  }

  Future<void> _logout() async {
    final confirmed = await showCalmDialog<bool>(
      context,
      title: t.serverAuth.logout,
      icon: Icons.logout_rounded,
      bodyBuilder: (_) => CalmStatusBanner(title: t.serverAuth.logoutConfirm),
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
      await _client?.logout();
      ServerAuthEvents.notifyExpired(AppClientModeStore.serverUrl);
    } catch (error) {
      showErrorToast(describeServerAuthError(error));
    }
  }

  @override
  Widget build(BuildContext context) {
    final status = _status;
    if (status == null) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        settingSectionTitle(
          context,
          t.serverAuth.accountTitle,
          icon: Icons.lock_outline_rounded,
        ),
        if (!status.required)
          CalmStatusBanner(
            title: t.serverAuth.disabledHint,
            tone: CalmTone.warning,
          )
        else ...[
          settingCardGroup([
            if (!status.managed)
              settingActionTile(
                icon: Icons.key_outlined,
                title: t.serverAuth.changePassword,
                subtitle: t.serverAuth.changePasswordSubtitle,
                onTap: _changePassword,
              ),
            settingActionTile(
              icon: Icons.logout_rounded,
              title: t.serverAuth.logout,
              subtitle: t.serverAuth.logoutConfirm,
              onTap: _logout,
            ),
          ]),
          if (status.managed) ...[
            const SizedBox(height: 8),
            CalmStatusBanner(title: t.serverAuth.managedHint),
          ],
        ],
      ],
    );
  }
}

class _ChangePasswordForm extends StatefulWidget {
  const _ChangePasswordForm({required this.client});

  final BreezeServerClient client;

  @override
  State<_ChangePasswordForm> createState() => _ChangePasswordFormState();
}

class _ChangePasswordFormState extends State<_ChangePasswordForm> {
  final TextEditingController _current = TextEditingController();
  final TextEditingController _next = TextEditingController();
  final TextEditingController _confirm = TextEditingController();
  String _error = '';
  bool _submitting = false;

  @override
  void dispose() {
    _current.dispose();
    _next.dispose();
    _confirm.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_submitting) return;
    if (_next.text.length < kServerPasswordMinLength) {
      setState(
        () => _error = t.serverAuth.passwordTooShort(
          min: kServerPasswordMinLength,
        ),
      );
      return;
    }
    if (_next.text != _confirm.text) {
      setState(() => _error = t.serverAuth.passwordMismatch);
      return;
    }
    setState(() {
      _submitting = true;
      _error = '';
    });
    try {
      await widget.client.changePassword(
        currentPassword: _current.text,
        newPassword: _next.text,
      );
      if (mounted) Navigator.of(context).pop(true);
    } catch (error) {
      if (!mounted) return;
      setState(() => _error = describeServerAuthError(error));
    } finally {
      if (mounted) setState(() => _submitting = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    Widget field(
      TextEditingController controller,
      String hint,
      String autofill,
    ) => Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: CalmTextField(
        controller: controller,
        hintText: hint,
        obscureText: true,
        autofillHints: <String>[autofill],
        onSubmitted: (_) => _submit(),
      ),
    );

    return AutofillGroup(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          field(_current, t.serverAuth.currentPassword, AutofillHints.password),
          field(_next, t.serverAuth.newPassword, AutofillHints.newPassword),
          field(
            _confirm,
            t.serverAuth.confirmPassword,
            AutofillHints.newPassword,
          ),
          if (_error.isNotEmpty) ...[
            CalmStatusBanner(title: _error, tone: CalmTone.danger),
            const SizedBox(height: 12),
          ],
          CalmButton(
            label: t.serverAuth.changePassword,
            variant: CalmButtonVariant.primary,
            expand: true,
            loading: _submitting,
            onPressed: _submitting ? null : _submit,
          ),
        ],
      ),
    );
  }
}
