import 'package:material_ui/material_ui.dart';
import 'package:zephyr/i18n/strings.g.dart';
import 'package:zephyr/page/plugin_settings/method/cookie_text.dart';
import 'package:zephyr/page/plugin_settings/method/plugin_settings_web_login.dart';
import 'package:zephyr/ui/ui.dart';
import 'package:zephyr/util/system/external_link.dart';

/// 网页读不到其他网站的 Cookie，改为在新标签页登录后粘贴回来。
///
/// 返回可以直接提交给插件的 Cookie；用户取消时返回 null。
Future<String?> showCookieLoginDialog(
  BuildContext context,
  PluginWebLoginFlowConfig config,
) => showCalmDialog<String>(
  context,
  title: config.openTitle,
  icon: Icons.cookie_outlined,
  bodyBuilder: (_) => _CookieLoginForm(config: config),
);

class _CookieLoginForm extends StatefulWidget {
  const _CookieLoginForm({required this.config});

  final PluginWebLoginFlowConfig config;

  @override
  State<_CookieLoginForm> createState() => _CookieLoginFormState();
}

class _CookieLoginFormState extends State<_CookieLoginForm> {
  final TextEditingController _controller = TextEditingController();
  String? _error;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _submit() {
    final cookie = buildCookieHeader(
      parseCookieText(_controller.text),
      widget.config,
      nameOf: (snapshot) => snapshot.name as String,
      valueOf: (snapshot) => snapshot.value as String,
      domainOf: (snapshot) => snapshot.domain as String?,
    );
    if (cookie.isEmpty) {
      setState(() => _error = t.web.cookieInvalid);
      return;
    }
    Navigator.of(context).pop(cookie);
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        CalmStatusBanner(title: t.web.cookieHint),
        const SizedBox(height: 12),
        CalmButton(
          label: t.web.cookieOpenSite,
          icon: Icons.open_in_new_rounded,
          variant: CalmButtonVariant.secondary,
          onPressed: () => openExternalUrl(widget.config.openUri),
        ),
        const SizedBox(height: 12),
        CalmTextField(
          controller: _controller,
          hintText: t.web.cookiePaste,
          errorText: _error,
          onSubmitted: (_) => _submit(),
        ),
        const SizedBox(height: 12),
        CalmButton(
          label: t.common.ok,
          variant: CalmButtonVariant.primary,
          onPressed: _submit,
        ),
      ],
    );
  }
}
