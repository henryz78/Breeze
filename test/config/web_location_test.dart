import 'package:auto_route/auto_route.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:zephyr/config/router/router.gr.dart';
import 'package:zephyr/config/router/web_location.dart';
import 'package:zephyr/type/enum.dart';

RouteData _data(PageRouteInfo page) => _FakeRouteData(page);

class _FakeRouteData extends Fake implements RouteData {
  _FakeRouteData(this._page);

  final PageRouteInfo _page;

  @override
  String get name => _page.routeName;

  @override
  Object? get args => _page.args;
}

void main() {
  test('漫画详情的地址可以还原成同样的参数', () {
    final location = webLocationOf([
      _data(const NavigationBar()),
      _data(
        ComicInfoRoute(
          comicId: 'a/b?c=1&d',
          from: 'plugin-uuid',
          type: ComicEntryType.favorite,
          extern: const {'名字': '值', 'n': 1},
        ),
      ),
    ]);
    final page = pageOfWebLocation(Uri.parse(location));
    final args = page!.args! as ComicInfoRouteArgs;
    expect(args.comicId, 'a/b?c=1&d');
    expect(args.from, 'plugin-uuid');
    expect(args.type, ComicEntryType.favorite);
    expect(args.extern, {'名字': '值', 'n': 1});
  });

  test('栈顶不能独立打开时取下面最近的页面', () {
    final location = webLocationOf([
      _data(const NavigationBar()),
      _data(const AboutRoute()),
      _data(const PageRouteInfo<Object?>('SomethingElse')),
    ]);
    expect(pageOfWebLocation(Uri.parse(location))!.routeName, AboutRoute.name);
  });

  test('统计页与管理页的地址可以直接打开', () {
    for (final (location, page) in const [
      ('/stats', StatsRoute()),
      ('/admin', AdminRoute()),
    ]) {
      expect(webLocationOf([_data(page)]), location);
      expect(pageOfWebLocation(Uri.parse(location))!.routeName, page.routeName);
    }
  });

  test('首页与无效地址不指向任何页面', () {
    expect(webLocationOf([_data(const NavigationBar())]), '/');
    for (final location in ['/', '', '/nope', '/comic', '/comic?from=a']) {
      expect(pageOfWebLocation(Uri.parse(location)), isNull, reason: location);
    }
    final broken = pageOfWebLocation(
      Uri.parse('/comic?from=a&id=b&type=x&extern=%7B'),
    );
    final args = broken!.args! as ComicInfoRouteArgs;
    expect(args.type, ComicEntryType.normal);
    expect(args.extern, isNull);
  });
}
