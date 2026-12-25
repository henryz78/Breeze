import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/network/server/breeze_server_client.dart';
import 'package:zephyr/network/server/server_auth.dart';
import 'package:zephyr/ui/ui.dart';

/// 服务端要求的密码最短长度，见 `breeze-server` 的 `MIN_PASSWORD_LENGTH`。
const int kServerPasswordMinLength = 8;

/// 把登录相关的错误翻译成界面文案。
String describeServerAuthError(Object error) {
  if (error is BreezeServerException) {
    final message = switch (error.reason) {
      'wrong_password' => t.serverAuth.wrongPassword,
      'too_many_attempts' => t.serverAuth.tooManyAttempts,
      'invalid_password' => t.serverAuth.passwordTooShort(
        min: kServerPasswordMinLength,
      ),
      'already_configured' => t.serverAuth.alreadyConfigured,
      _ => null,
    };
    if (message != null) return message;
  }
  return t.serverAuth.failed(error: '$error');
}

/// 登录界面。首次使用时让用户设置密码，之后输入密码登录。
///
/// 与 `ServerSetupApp` 一样是独立的最小应用：此时还没有打开数据层，
/// 主题、路由与用户设置都不可用。
class ServerLoginApp extends StatelessWidget {
  const ServerLoginApp({
    super.key,
    required this.client,
    required this.status,
    required this.onAuthenticated,
  });

  final BreezeServerClient client;
  final ServerAuthStatus status;

  /// 登录成功后调用，由调用方继续启动流程。
  final Future<void> Function() onAuthenticated;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: CalmTheme.build(brightness: Brightness.light),
      darkTheme: CalmTheme.build(brightness: Brightness.dark),
      home: Builder(
        builder: (context) => Scaffold(
          backgroundColor: context.calm.bg,
          body: SafeArea(
            child: Center(
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(24),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 400),
                  child: ServerLoginForm(
                    client: client,
                    status: status,
                    onAuthenticated: onAuthenticated,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// 登录 / 首次设置密码的表单，登录页与弹窗共用。
class ServerLoginForm extends StatefulWidget {
  const ServerLoginForm({
    super.key,
    required this.client,
    required this.status,
    required this.onAuthenticated,
    this.showHeader = true,
  });

  final BreezeServerClient client;
  final ServerAuthStatus status;
  final Future<void> Function() onAuthenticated;
  final bool showHeader;

  @override
  State<ServerLoginForm> createState() => _ServerLoginFormState();
}

class _ServerLoginFormState extends State<ServerLoginForm> {
  final TextEditingController _password = TextEditingController();
  final TextEditingController _confirm = TextEditingController();

  late bool _isSetup = !widget.status.configured;
  String _error = '';
  bool _submitting = false;

  @override
  void dispose() {
    _password.dispose();
    _confirm.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    if (_submitting) return;
    final password = _password.text;
    if (_isSetup) {
      if (password.length < kServerPasswordMinLength) {
        setState(
          () => _error = t.serverAuth.passwordTooShort(
            min: kServerPasswordMinLength,
          ),
        );
        return;
      }
      if (password != _confirm.text) {
        setState(() => _error = t.serverAuth.passwordMismatch);
        return;
      }
    } else if (password.isEmpty) {
      return;
    }

    setState(() {
      _submitting = true;
      _error = '';
    });
    try {
      if (_isSetup) {
        await widget.client.setupPassword(password);
      } else {
        await widget.client.login(password);
      }
      // 通知浏览器 / 系统的密码管理器保存。
      TextInput.finishAutofillContext();
      await widget.onAuthenticated();
    } catch (error) {
      if (!mounted) return;
      setState(() {
        // 另一台设备抢先设置了密码：改成登录。
        if (error is BreezeServerException &&
            error.reason == 'already_configured') {
          _isSetup = false;
        }
        _error = describeServerAuthError(error);
      });
    } finally {
      if (mounted) setState(() => _submitting = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return AutofillGroup(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (widget.showHeader) ...[
            CalmEmptyState(
              icon: _isSetup ? Icons.key_rounded : Icons.lock_rounded,
              title: _isSetup
                  ? t.serverAuth.setupTitle
                  : t.serverAuth.loginTitle,
              subtitle: _isSetup
                  ? t.serverAuth.setupSubtitle
                  : t.serverAuth.loginSubtitle,
            ),
            const SizedBox(height: 18),
          ],
          CalmTextField(
            controller: _password,
            hintText: t.serverAuth.password,
            prefixIcon: Icons.lock_outline_rounded,
            obscureText: true,
            autofocus: true,
            autofillHints: <String>[
              _isSetup ? AutofillHints.newPassword : AutofillHints.password,
            ],
            errorText: _error.isEmpty ? null : _error,
            onSubmitted: (_) => _submit(),
          ),
          if (_isSetup) ...[
            const SizedBox(height: 12),
            CalmTextField(
              controller: _confirm,
              hintText: t.serverAuth.confirmPassword,
              prefixIcon: Icons.lock_outline_rounded,
              obscureText: true,
              autofillHints: const <String>[AutofillHints.newPassword],
              onSubmitted: (_) => _submit(),
            ),
          ],
          const SizedBox(height: 16),
          CalmButton(
            label: _isSetup
                ? t.serverAuth.setupAction
                : t.serverAuth.loginAction,
            icon: Icons.login_rounded,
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

/// 需要登录时弹窗输入密码；已登录、无需登录或登录成功返回 true。
Future<bool> ensureServerLogin(
  BuildContext context,
  BreezeServerClient client,
) async {
  final status = await client.authStatus();
  if (!status.needsLogin) return true;
  if (!context.mounted) return false;
  final authenticated = await showCalmDialog<bool>(
    context,
    title: status.configured
        ? t.serverAuth.loginTitle
        : t.serverAuth.setupTitle,
    subtitle: status.configured
        ? t.serverAuth.loginSubtitle
        : t.serverAuth.setupSubtitle,
    icon: Icons.lock_rounded,
    bodyBuilder: (dialogContext) => ServerLoginForm(
      client: client,
      status: status,
      showHeader: false,
      onAuthenticated: () async {
        if (dialogContext.mounted) Navigator.of(dialogContext).pop(true);
      },
    ),
  );
  return authenticated == true;
}
