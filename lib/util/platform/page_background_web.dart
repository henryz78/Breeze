import 'dart:ui';

import 'package:web/web.dart' as web;

/// 键盘弹出、窗口变化时画布会空一瞬间，露出的是网页底色，要和界面一致才不会闪白。
void setPageBackground(Color color, Brightness brightness) {
  final rgb = color.toARGB32() & 0xFFFFFF;
  final root = web.document.documentElement! as web.HTMLElement;
  root.style
    ..setProperty(
      'background-color',
      '#${rgb.toRadixString(16).padLeft(6, '0')}',
    )
    ..setProperty('color-scheme', brightness.name);
}
