/// 浏览器里选择文件并上传到服务端的目录（原生平台不使用）。
library;

export 'package:zephyr/util/platform/web_file_picker_stub.dart'
    if (dart.library.js_interop) 'package:zephyr/util/platform/web_file_picker_web.dart';
