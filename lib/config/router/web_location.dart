/// 地址栏与 App 路由之间的转换（Web 使用）。
///
/// 路由参数里有对象和回调，无法整栈还原，因此地址只记录能独立打开的页面：
/// 漫画详情与没有参数的页面。阅读器记成它所属的漫画详情，刷新后从
/// 「继续阅读」回到原来的位置。
library;

import 'dart:convert';

import 'package:auto_route/auto_route.dart';
import 'package:zephyr/config/router/router.gr.dart';
import 'package:zephyr/type/enum.dart';

const String kWebHomeLocation = '/';
const String _comicPath = '/comic';

const Map<String, PageRouteInfo> _plainPages = <String, PageRouteInfo>{
  '/downloads': DownloadTaskRoute(),
  '/updates': ComicFollowRoute(),
  '/search-bookmarks': SearchBookmarkRoute(),
  '/stats': StatsRoute(),
  '/ai-find': AiFindRoute(),
  '/admin': AdminRoute(),
  '/plugins': PluginStoreRoute(),
  '/about': AboutRoute(),
  '/changelog': ChangelogRoute(),
  '/settings/appearance': AppearanceSettingRoute(),
  '/settings/comic-detail': ComicDetailSettingRoute(),
  '/settings/content-network': ContentNetworkSettingRoute(),
  '/settings/doh': DohSettingRoute(),
  '/settings/sync': SyncSettingRoute(),
  '/settings/behavior': AppBehaviorSettingRoute(),
  '/settings/e-ink': EInkSettingRoute(),
  '/settings/storage': StorageSettingRoute(),
  '/settings/cache': CacheSettingRoute(),
  '/settings/bookshelf': BookshelfSettingRoute(),
  '/settings/backup': DataBackupRoute(),
};

/// 当前页面栈对应的地址：取栈里最上面一个能独立打开的页面。
String webLocationOf(Iterable<RouteData> stack) {
  for (final route in stack.toList().reversed) {
    final args = route.args;
    if (args is ComicInfoRouteArgs) return _comicLocation(args);
    for (final entry in _plainPages.entries) {
      if (entry.value.routeName == route.name) return entry.key;
    }
  }
  return kWebHomeLocation;
}

String _comicLocation(ComicInfoRouteArgs args) {
  var extern = '';
  if (args.extern?.isNotEmpty ?? false) {
    try {
      extern = jsonEncode(args.extern);
    } on JsonUnsupportedObjectError {
      // 插件参数里混入了不能序列化的内容：地址里省略，详情页仍可按 id 打开。
    }
  }
  return Uri(
    path: _comicPath,
    queryParameters: <String, String>{
      'from': args.from,
      'id': args.comicId,
      if (args.type != ComicEntryType.normal) 'type': args.type.name,
      if (extern.isNotEmpty) 'extern': extern,
    },
  ).toString();
}

/// 地址对应的页面；首页或不认识的地址返回 null。
PageRouteInfo? pageOfWebLocation(Uri location) {
  if (location.path != _comicPath) return _plainPages[location.path];
  final params = location.queryParameters;
  final from = params['from']?.trim() ?? '';
  final comicId = params['id']?.trim() ?? '';
  if (from.isEmpty || comicId.isEmpty) return null;
  return ComicInfoRoute(
    from: from,
    comicId: comicId,
    type:
        ComicEntryType.values.asNameMap()[params['type']] ??
        ComicEntryType.normal,
    extern: _decodeExtern(params['extern']),
  );
}

Map<String, dynamic>? _decodeExtern(String? text) {
  if (text == null || text.isEmpty) return null;
  try {
    final decoded = jsonDecode(text);
    return decoded is Map<String, dynamic> ? decoded : null;
  } on FormatException {
    return null;
  }
}
