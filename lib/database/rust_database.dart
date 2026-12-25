/// 数据库 Rust API 的平台入口。
///
/// 数据库层统一从这里取 `dbXxx` 函数，同一套仓库实现因此可以在两端运行：
/// - 原生：`rust_database_io.dart`，FRB 直接调用本机的 SQLite；
/// - Web：`rust_database_web.dart`，经 HTTP 由 `breeze-server` 执行同一份
///   `breeze_core::db::repos`。
library;

export 'package:zephyr/database/rust_database_io.dart'
    if (dart.library.js_interop) 'package:zephyr/database/rust_database_web.dart';
