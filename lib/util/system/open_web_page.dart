import 'dart:async';

import 'package:auto_route/auto_route.dart';
import 'package:flutter/widgets.dart';
import 'package:zephyr/config/router/router.gr.dart';
import 'package:zephyr/util/platform/platform_compat.dart';
import 'package:zephyr/util/system/external_link.dart';

/// 打开网页：App 内用内置浏览器，网页端大多数网站禁止嵌入，直接开新标签页。
void openWebPage(
  BuildContext context, {
  required String title,
  required String url,
}) {
  final uri = Uri.tryParse(url);
  if (isWeb && uri != null) {
    unawaited(openExternalUrl(uri));
    return;
  }
  unawaited(context.pushRoute(WebViewRoute(info: [title, url])));
}
