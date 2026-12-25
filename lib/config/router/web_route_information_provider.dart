import 'package:auto_route/auto_route.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:zephyr/config/router/web_location.dart';

/// Web 的路由信息提供者：浏览器后退等同于系统返回键。
///
/// 默认实现把每个页面写进浏览器历史，后退时按地址重建页面；而本应用的页面参数
/// 不在地址里，弹窗与返回拦截也不会生效。这里改用引擎的单条目历史：浏览器后退
/// 会变成 `popRoute`，与 Android 返回键走同一条路径。
class WebRouteInformationProvider extends RouteInformationProvider
    with WidgetsBindingObserver, ChangeNotifier {
  WebRouteInformationProvider(this._router) {
    final initial = Uri.tryParse(
      WidgetsBinding.instance.platformDispatcher.defaultRouteName,
    );
    _pending = initial == null ? null : pageOfWebLocation(initial);
  }

  final RootStackRouter _router;
  PageRouteInfo? _pending;
  String _location = '';

  /// 打开网页时地址指向的页面，只取一次。
  PageRouteInfo? takeInitialPage() {
    final page = _pending;
    _pending = null;
    return page;
  }

  /// 应用总是从启动页开始，地址指向的页面等首页就绪后再打开。
  @override
  RouteInformation get value =>
      RouteInformation(uri: Uri(path: kWebHomeLocation));

  @override
  void routerReportsNewRouteInformation(
    RouteInformation routeInformation, {
    RouteInformationReportingType type = RouteInformationReportingType.none,
  }) {
    // 启动完成前保留原地址，否则启动途中刷新会丢失位置。
    if (_pending != null) return;
    final location = webLocationOf(_router.stackData);
    if (location == _location) return;
    _location = location;
    SystemNavigator.selectSingleEntryHistory();
    SystemNavigator.routeInformationUpdated(
      uri: Uri.parse(location),
      replace: true,
    );
  }

  /// 用户在地址栏里改了地址。
  @override
  Future<bool> didPushRouteInformation(
    RouteInformation routeInformation,
  ) async {
    final page = pageOfWebLocation(routeInformation.uri);
    if (page != null) _router.push(page).ignore();
    return true;
  }

  @override
  void addListener(VoidCallback listener) {
    if (!hasListeners) WidgetsBinding.instance.addObserver(this);
    super.addListener(listener);
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (!hasListeners) WidgetsBinding.instance.removeObserver(this);
  }
}
