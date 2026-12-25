/// 原生：数据库函数由 FRB 直接调用。
library;

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';

export 'package:zephyr/src/rust/api/database.dart';

/// 主键列表参数。
Int64List dbIds(List<int> ids) => Int64List.fromList(ids);
