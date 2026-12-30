# Web 端现状

给接手 `web` 分支的人看：做到了什么、还有哪些已知问题、哪些路试过不用再试。
部署见 [`self-hosting.md`](self-hosting.md)，协议见 [`rust/breeze-server/README.md`](../rust/breeze-server/README.md)，
代码约定见根目录 `AGENTS.md` 的「Web 端与后端服务」。以下结果截至 2026-12-26。

## 完成情况

单用户、密码登录的完整网页版已经可用：插件、搜索、阅读、收藏、历史、下载、追更、同步、备份导入导出。
另有两个官方版没有的功能：「更多 → 我的阅读」（`lib/page/stats`），按月用封面日历显示每天看了哪些漫画，以及看得最多的漫画、常看的类型和作者。
「AI 找漫画」（`lib/page/ai_find`、`rust/breeze-server/src/services/ai_find.rs`）用一句话或一张图找漫画，也能按口味推荐（`ai_taste.rs`），入口在「发现」页和搜索页；漫画详情页的「值不值得看」由 `ai_review.rs` 总结。都要先[配置](self-hosting.md#ai-找漫画)。
「更多 → 管理」（`lib/page/admin`、`rust/breeze-server/src/routes/admin.rs`）查看运行状态、AI 用量、登录的设备和最近的错误，也能修改部分环境变量、清空数据。
界面与业务代码和 App 是同一份。浏览器做不到的功能列在 `self-hosting.md` 的「与 App 的差别」。

## 插件测试结果

30 个插件都测过，有问题的与官方 App（Linux 版）对照过，没有发现「官方能用、Web 端不能用」的：

| 情况 | 插件 |
|------|------|
| 插件本身过期，官方也一样 | hitomi（图片打不开）、Toomics |
| 测试环境连不上，未能验证 | 漫画柜、蛙漫3、包子漫画 Plus |
| 需要账号，未能验证 | 哔咔漫画、NoyAcg |
| 需要先填自己的服务器地址 | WebDAV 漫画 |

在 Unikraft（美国圣何塞）上又测了上面 8 个，都能安装和启动，没有变成完全可用的：

- Toomics：排行、详情、图片正常，搜索没有结果；
- hitomi：搜索和页面列表正常，图片域名已失效；
- 漫画柜：服务器连接超时，家里的网络能打开；蛙漫3：把服务器跳转到 Google；包子漫画 Plus：要求人机验证；
- 哔咔漫画、NoyAcg：登录界面正常，没有账号未继续；WebDAV 漫画：需要服务器地址。

其余能用，部分有源站或插件自身的小毛病。

## 已知问题

- 插件设置里的「内存缓存」改动后，要停用再启用插件才生效。
- 启动时控制台偶尔有一条 `RenderBox was not laid out`，界面没有异常。
- 网页上传大文件时断网不会续传，要重新上传。
- 用 http 访问、下载只能存成 ZIP 时，源站没有响应的话，页面先提示已开始，约一分钟后浏览器才显示失败。
- 下载到浏览器的漫画在 iPhone 上能否长期保存还没有实测。
- 每天的阅读记录不参与云同步，只随完整备份导出。2026-12-26 之前没有时长；开始按天记录之前重看过的章节，只算在最后一次看的那天。
- 自动阅读时修改设置曾崩溃过一次，没能复现。
- `test262` 的 Temporal 用例有 335 个不通过，是 temporal-polyfill 自身不支持的部分，不是回归。

## 资源占用

服务端启动约 14 MB；30 个插件全部搜索后约 150 MB，闲置 10 分钟后插件会释放，降到约 40 MB。
镜像下载约 81 MB。浏览器打开首页约 520 MB，桌面端长时间看漫画约 1150 MB。

已经做过的优化：

- 限制 glibc 内存池数量并主动归还内存（`services/memory.rs`）
- 闲置插件自动释放（`services/plugin_runtime.rs`）
- 插件的宿主脚本只编译一次、所有插件共用，Temporal 用到才加载（`rquickjs_playground/src/web_runtime.rs`）
- Web 图片解码缓存上限 100 MB（`lib/main.dart`）
- 运行镜像从 `scratch` 拼装，大文件只留压缩版（`Dockerfile`、`script/web/package.sh`）

试过或评估过，不值得做的：

| 方案 | 结论 |
|------|------|
| fat LTO | 程序只小 4.5 MB，编译多花约 3 分钟 |
| jemalloc / mimalloc | jemalloc 与现方案接近，mimalloc 更费内存，都要多一个依赖 |
| 预编译插件脚本 | 内存没有下降；大插件的内存花在自带的标签翻译词典上 |
| 去掉中日韩字体 | 省 38 MB，但部分文字会显示成方块 |
| 移植到 Cloudflare Workers | 服务端接近重写，且需要付费版；只想外网访问时用 Cloudflare Tunnel 即可 |

## 本地跑测试

```bash
# 服务端
cargo test --manifest-path rust/Cargo.toml -p breeze-core -p breeze-server

# 插件引擎；兼容性用例需要先安装依赖
(cd rust/rquickjs_playground/pnpm_demo && pnpm install --frozen-lockfile)
(cd rust/rquickjs_playground && cargo test --lib)

# 界面（Linux）：要能找到本机编译的 libwindcore.so，否则会大量失败
LD_LIBRARY_PATH=$PWD/build/native_assets/linux flutter test

# 镜像
docker build -t breeze-web:test . && script/web/smoke_test.sh breeze-web:test
```

编译本机库时不要中途打断：残留的增量缓存会导致链接报错 `undefined hidden symbol`，
删掉 `.dart_tool/hooks_runner` 重新编译即可。
