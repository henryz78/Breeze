/// Web：用纯 Dart 实现顶替 FRB 动态库。
///
/// 数据库、插件执行、图片、下载与导出都在 `breeze-server` 上，不经过这里；
/// 剩下的零散 FRB 调用（简繁转换、语言时区、网络开关等）由 [WebRustApi] 应答，
/// 业务代码因此不需要逐处判断平台。
library;

import 'package:zephyr/src/rust/frb_generated.dart';
import 'package:zephyr/util/rust/web_rust_api.dart';

bool _ready = false;

/// 幂等，签名与原生实现一致。
Future<void> initRustLib({bool silent = false}) async {
  if (_ready) return;
  RustLib.initMock(api: WebRustApi.instance);
  _ready = true;
}
