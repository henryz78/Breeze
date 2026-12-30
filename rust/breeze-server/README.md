# breeze-server

Breeze 的**单用户**后端服务：复用 `../breeze-core`（同一套 SQLite 存储层与 QuickJS 插件运行时），
托管 Web 端，并把插件调用、图片、下载与用户数据以 HTTP + WebSocket 提供给 Web 端和原生客户端的
C/S 模式。

自托管部署见 [`docs/self-hosting.md`](../../docs/self-hosting.md)，本文只讲参数、协议与代码结构。

## 启动

```bash
cd rust
cargo run -p breeze-server -- --host 0.0.0.0 --port 8080 --data-dir ./breeze_data
```

| 参数 | 环境变量 | 默认值 | 说明 |
|------|----------|--------|------|
| `--host` | `BREEZE_HOST` | `0.0.0.0` | 监听地址（必须是 IP） |
| `--port` | `BREEZE_PORT` | `8080` | 监听端口 |
| `--data-dir` | `BREEZE_DATA_DIR` | `./breeze_data` | 数据目录 |
| `--web-dir` | `BREEZE_WEB_DIR` | 无 | Web 端静态文件目录，不填则只提供 API |
| `--no-auth` | `BREEZE_NO_AUTH=1` | 关 | 关闭登录，仅适合前面已有其它认证的部署 |
| — | `BREEZE_PASSWORD` | 无 | 登录密码（至少 8 位）；不设置时在网页上首次访问时设置 |
| — | `BREEZE_TRUST_PROXY=1` | 关 | 登录限制按 `X-Forwarded-For` 的最后一个地址计算；仅适合前面有反向代理的部署 |
| — | `BREEZE_DOWNLOAD_TARGET` | `server` | `device` 时下载由浏览器存到用户的设备，服务端拒绝落盘 |
| — | `BREEZE_CACHE_LIMIT_MB` | 无 | 图片缓存上限（MB），与网页设置取较小的 |
| — | `BREEZE_AI_BASE_URL`、`BREEZE_AI_KEY`、`BREEZE_AI_MODEL` | 无 | 三项都设置后启用「AI 找漫画」和「值不值得看」，接口需兼容 OpenAI Chat Completions；模型可以填多个，用逗号隔开，第一个是默认的 |
| — | `BREEZE_TAVILY_KEY` | 无 | 「AI 找漫画」联网搜索用的 Tavily 密钥 |
| — | `BREEZE_AI_EXTRA_BODY` | 无 | 附加到模型请求里的参数（JSON 对象），不能覆盖 `model`、`messages`、`tools`；不是 JSON 对象时忽略 |

下载位置、缓存上限与 AI 的这几项也能在管理页面修改，存在 `<data-dir>/settings.json`，优先于环境变量，立即生效
（`src/services/settings.rs`）。

启动时：

1. 建目录 → 打开 `<data-dir>/breeze.sqlite3`（与 App 相同的 schema，旧版本自动升级）；
2. 注册 QJS 宿主路由与默认宿主工具（`dart.getAppVersion` / `dart.getLocaleInfo` 返回 Web 端上报的
   版本与语言时区，`flutter.showToast` 转成 `plugin.toast` 事件）；
3. 恢复下载队列，未完成的任务继续下载。

下载资产目录：`<data-dir>/downloads`，布局与 App 的 `DownloadAssetStore` 一致：

```text
downloads/f_<hash(source)>/f_<hash(comicId)>/f_<hash(chapterId)>/f_<hash(assetKey)>
```

`hash` 是 `xxh3_128` 的十进制表示（`encode_path`），因此插件返回的任何外部值都不会
直接进入路径。

## API

全部端点位于 `/api/v1` 下。所有错误都用统一结构返回：

```json
{ "error": { "code": 404, "message": "..." } }
```

### 登录

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/auth/status` | 是否需要登录、是否已设置密码、当前是否已登录 |
| POST | `/api/v1/auth/setup` | 首次设置密码并登录，已设置过时拒绝 |
| POST | `/api/v1/auth/login` | 登录 |
| POST | `/api/v1/auth/logout` | 退出当前设备 |
| POST | `/api/v1/auth/password` | 修改密码，其它设备会退出登录 |

- 浏览器用 `HttpOnly` Cookie，原生客户端用 `Authorization: Bearer <token>`。除健康检查与登录接口外，
  未登录一律 `401`（`reason: auth_required`）。
- 密码用 Argon2 哈希，会话令牌只存摘要，都在 `<data-dir>/auth.json`；连续输错会限速。
- 不开放跨域：Web 端与接口同源，其它网站发起的请求（含 WebSocket）直接 `403`
  （`reason: cross_site`），见 `src/routes/auth.rs`。

**浏览器下载**：导出端点返回 `Content-Disposition: attachment; filename="<ASCII 兜底>";
filename*=UTF-8''<百分号编码原名>`，保证中文标题能正确命名。

### 管理

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/admin` | 运行状态、设置、AI 用量、登录的设备、最近的错误；密钥只返回是否填写 |
| PUT | `/api/v1/admin/settings` | `{环境变量名: 值}`，`null` 恢复部署时的值；值不对时 `400`（`reason: invalid_setting`） |
| GET | `/api/v1/admin/ai-models` | 从 AI 服务商拉取可以用的模型 |
| DELETE | `/api/v1/admin/sessions/{id}` | 让一台设备退出登录 |
| POST | `/api/v1/admin/reset` | `{password}`，清空所有数据；保留密码、登录状态与上面的设置 |

### Web 端专用接口

Web 端没有本地数据库、文件系统与插件运行时，下面几组接口让它直接复用 App 的业务代码：

| 方法 | 路径 | 说明 |
|------|------|------|
| POST | `/api/v1/db/{name}` | 数据库 RPC：`breeze_core::db::repos` 的函数，`{handle, args}`；接口表由 `script/codegen/db_rpc_generate.dart` 生成 |
| POST | `/api/v1/files/{operation}` | 文件操作（列目录、复制、移动、解压等） |
| GET/PUT | `/api/v1/files/content` | 读写文件内容；`PUT` 带 `offset` 时接着已有内容写，用于分块上传 |
| POST | `/api/v1/plugins/{uuid}/image/sizes` | 批量读取已存在服务端的图片尺寸 |
| PUT | `/api/v1/runtime/client-info` | 上报客户端版本、语言与时区，供插件读取 |
| POST | `/api/v1/runtime/decompress` | 解压 brotli 数据（本地安装 `.cjs.br` 插件） |
| GET | `/api/v1/ai/models` | 可以选用的模型，第一个是默认的 |
| POST | `/api/v1/ai/find` | AI 找漫画，SSE：`step` 是进度，最后是 `result` 或 `error` |
| POST | `/api/v1/ai/review` | 总结一部漫画值不值得看 |
| POST | `/api/v1/runtime/log` | 把网页端日志 `{level, message}` 转发到设置里的日志转发地址 |

文件接口只能访问三个虚拟目录：`/downloads`、`/files`（长期文件，如字体）和 `/cache`（临时文件），
不会暴露服务器上的真实路径。

### 健康与自省

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/health` | 版本、schema 版本、运行时长；登录后才返回数据目录 |
| GET | `/api/v1/collections` | 用户数据表清单（字段白名单 / 是否软删除） |

### 插件与在线代理

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/plugins?includeDeleted=` | 插件元数据列表（不含脚本正文） |
| POST | `/api/v1/plugins/install` | `{uuid, name?, version?, script, revision?, debug?, debugUrl?}` |
| PATCH | `/api/v1/plugins/{uuid}` | `{isEnabled?, debug?, debugUrl?, sortOrder?, name?, version?, script?}` |
| DELETE | `/api/v1/plugins/{uuid}` | 软删除（墓碑）+ 释放 runtime |
| GET | `/api/v1/plugins/{uuid}/config` | 插件配置对象 |
| PUT | `/api/v1/plugins/{uuid}/config` | 覆盖配置对象（`{config:{...}}` 或裸对象） |
| POST | `/api/v1/plugins/{uuid}/call` | `{fnPath, args, runtimeName?}`；首次调用会懒安装 bundle 并跑 `init` |
| GET | `/api/v1/plugins/{uuid}/image?url=&deobfuscate=&timeoutMs=` | 代理拉图（默认对禁漫插件反混淆） |
| POST | `/api/v1/plugins/{uuid}/image` | 同上，参数在 body |

`call` 的返回值：插件返回 JSON 时是 `{source, fnPath, data}`；返回二进制
（`Uint8Array`）时直接透传 `application/octet-stream`。

### 插件远端抓取代理

Web 端与原生客户端的 C/S 模式下插件列表、插件资源与更新清单都由
**服务端**去拉：客户端不直连 GitHub / CDN，第三方 CORS 问题因此消失，而服务端的
HTTP / SOCKS5 代理、DoH 与 TLS 设置对插件抓取同样生效。所有出站请求都走
`services/plugin_fetch.rs`，它与插件运行时共用 `current_http_client_config()`
（`allow_private_network = false` 时拒绝内网 / 保留地址，与插件 `fetch` 的拦截语义一致）。

| 方法 | 路径 | 说明 |
|------|------|------|
| POST | `/api/v1/plugins/fetch-url` | `{url, urls?, headers?, timeoutMs?, acceptErrorStatus?}` → `{url, status, ok, contentType, contentEncoding, brotliDecoded, text}` |
| GET | `/api/v1/plugins/cloud-list?sourceUrl=` | 云端插件列表原文（`payload`）；不带 `sourceUrl` 时走完整降级链 |
| POST | `/api/v1/plugins/check-update` | `{npmName?, updateUrl?}` → `{version, channel, url}` |
| POST | `/api/v1/plugins/inspect` | `{script}` → `{info}`（服务端跑一次 `getInfo`） |

- `fetch-url` 按 `url` → `urls` 的顺序尝试候选，返回**第一个 2xx 且非空**的结果；
  `acceptErrorStatus=true` 时非 2xx 也原样返回状态码与正文，供调用方按状态码降级
  （GitHub Release 的 `404` / `403` 限流判定需要读错误正文）。只允许 `http` / `https`，
  其它协议 `400`。
- `.cjs.br` 这类 brotli 资源由服务端解压（`brotliDecoded: true`），浏览器不需要 brotli 能力；
  解压失败时退回原文并保持 `brotliDecoded: false`。
- `cloud-list` 的降级顺序与客户端一致：自建接口 → 版本指针 + GitHub CDN 镜像 → 直链候选
  （GitHub 地址自动套 gh-proxy 加速）。返回原文，客户端自己 `jsonDecode`。
- `check-update`：`npmName` 走 npmmirror → jsdelivr → npmjs 的 latest 链；否则抓 `updateUrl`
  的 release（GitHub API 自动套 gh-proxy 并回退直连），错误文案与客户端
  `fetchReleaseData` 一致（`HTTP <code> <message>`、`GitHub API 限流`）。
- `inspect` 用一次性 runtime 跑 `getInfo`，不落库、不常驻：Web 端没有本地 QJS，
  安装 / 更新插件时解析 uuid 与版本只能由服务端代跑。

**调试 bundle**：`debug = true` 且填了 `debugUrl` 的插件，运行时用服务端抓到的远端脚本
（`services/plugin_runtime.rs::resolve_bundle`），拉取失败或内容为空时回退数据库里的脚本；
`PATCH` 改 `debug` / `debugUrl` 会释放 runtime，下一次调用立刻按新地址重新加载。

### 服务端存储

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/storage/stats` | `{cacheBytes, downloadsBytes, databaseBytes, totalBytes}` |
| POST | `/api/v1/storage/clear-cache` | 清空缓存类目录 → `{clearedBytes, remainingCacheBytes}` |

统计与删除都在 `tokio::task::spawn_blocking` 里做，不阻塞事件循环。`cacheBytes` 覆盖
`<data-dir>/cache` 与 `<data-dir>/temp`；`databaseBytes` 含 SQLite 的 `-wal` / `-shm`。
清理只删这两个缓存目录里的条目（目录本身保留），**不会**动 `<data-dir>/downloads`
的下载资产，也不会动数据库文件。

### 运行时网络

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/runtime/network` | 当前代理 / DoH / TLS / 内网放行 / 请求阻断 |
| PUT | `/api/v1/runtime/network` | 局部覆盖，只改请求里出现的字段；立刻落库 |

配置持久化在服务端 SQLite 的 `app_meta`（键 `server.network_config`），
`AppState::new` 启动时读回并应用，所以重启 `breeze-server` 不会丢代理 / DoH /
TLS 设置。写入顺序是「先应用到全局 HTTP 客户端，成功后再落库」。

```json
{
  "proxy": "http://127.0.0.1:7890",
  "socks5Proxy": "",
  "dohEnabled": false,
  "dohProviders": [],
  "tlsVerify": false,
  "allowPrivateNetwork": true,
  "requestsBlocked": false
}
```

### 下载库与资产

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/downloads/comics?limit=&offset=` | 轻量列表（不含 `chapters` / `detailJson`） |
| GET | `/api/v1/downloads/comics/{source}/{comicId}` | 详情 + 章节摘要 |
| GET | `/api/v1/downloads/comics/{source}/{comicId}/chapters/{chapterKey}` | 章节分页 + `assetUrl` |
| DELETE | `/api/v1/downloads/comics/{source}/{comicId}` | 取消未完成任务，删除记录与文件，书架链接留墓碑供同步 |
| DELETE | `/api/v1/downloads/comics/{source}/{comicId}/chapters/{chapterKey}` | 删除单章与文件；该章还有未完成任务时拒绝 |
| GET | `/api/v1/downloads/assets?source=&comicId=&chapterId=&path=` | 图片字节，带 `Content-Type` / `ETag` / `Cache-Control: immutable` |
| GET | `/api/v1/downloads/comics/{source}/{comicId}/export?format=zip\|cbz&chapters=a,b` | **流式** Store 模式 ZIP/CBZ（不落临时文件） |

`assetUrl` 形如
`/api/v1/downloads/assets?source=…&comicId=…&chapterId=…&path=…`，可直接给 `<img src>`。
重复请求可带 `ETag` 查询参数或 `If-None-Match` 头，命中返回 `304`。

导出包与 App 导出的 ZIP 同格式，可以再导入：`comic_info.json`、
`processed_comic_info.json`、封面以及 `<序号>.<章节名>/<页序号>.<扩展名>` 的图片，
全部 `Store`（不二次压缩）。

### 下载到本机

仅在 `BREEZE_DOWNLOAD_TARGET=device` 时可用，此时下载队列拒绝新任务；
`GET /api/v1/auth/status` 的 `downloadToDevice` 告诉网页用哪一种。

| 方法 | 路径 | 说明 |
|------|------|------|
| POST | `/api/v1/downloads/device` | `{source, comicId, chapters?}` → `{id, source, comicId, title, chapters}`，一小时内有效；`chapters` 与包内目录的顺序一致 |
| GET | `/api/v1/downloads/device/{id}?format=zip\|frames` | 边取图边打包的 ZIP（默认），格式同上；中途出错时直接断开连接 |

`frames` 供网页边收边存进浏览器：内容与 ZIP 相同，每个文件依次是名字长度、名字、内容长度、内容，长度为大端 u32；
每章的图片前面多一个 `pages.json`（`{count}`），用来显示进度。

### 下载队列

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/downloads/tasks` | 全部任务，按整本漫画汇总 |
| POST | `/api/v1/downloads/tasks` | `{source, comicId, title?, chapters?, deobfuscate?, imageTimeoutMs?}` → `202` |
| POST | `/api/v1/downloads/tasks/{taskKey}/cancel` | 取消整本的未完成任务 |
| POST | `/api/v1/downloads/tasks/{taskKey}/retry` | 重跑已结束的任务：有失败的章节只重试失败的，否则全部重下 |
| DELETE | `/api/v1/downloads/tasks/{taskKey}` | 从队列移除（仅限已结束任务），不删文件 |
| POST | `/api/v1/downloads/queue/cancel` | `{ids}` → `{cancelled}`，按 `DownloadTask.id` 取消单章任务 |

队列就是 SQLite 的 `DownloadTask` 表，一行一章，格式与 App 相同。Web 端直接往表里写任务，
服务端发现后开始下载，关掉浏览器也不影响；重启后未完成的任务自动续下，已存好的图片直接复用。

上面的 `/tasks` 接口把同一本漫画的各章汇总成一个任务，`taskKey` = `{source}:{comicId}`
（非路径安全字符替换为 `_`）。`POST` 不带 `chapters` 表示整本，这本已有未完成的任务时
直接返回现有任务；带 `chapters` 时会补上队列里缺的章节，不用先取消。

任务逐章执行，章内图片按插件声明的并发下载（禁漫自动反混淆），完成后写入 `UnifiedComicDownload`。

### 实时事件（WebSocket）

| 方法 | 路径 | 说明 |
|------|------|------|
| GET (WS) | `/api/v1/ws` | WebSocket 订阅：`hello` / `download.task` / `download.progress` / `download.chapter` / `db.change` / `plugin.toast` / `sync.started` / `sync.succeeded` / `sync.failed` / `pong` |

连接建立后首帧推送 `hello`，之后按 `{"kind","at","data"}` 推送实时事件；客户端可发送 `{"type":"ping"}` 或 `{"type":"subscribe","kinds":[...]}` 过滤订阅。`db.change` 来自 SQLite 的 `update_hook`（`ChangeBus`），`data.tables` 是本次提交写过的表名，可用于让客户端与 Web 端精准失效缓存。

同步事件（客户端据此刷新追更 / 插件 / 全局设置，并在 `syncNotify` 打开时提示）：

```json
{ "kind": "sync.started",   "data": { "mode": "auto", "manual": false } }
{ "kind": "sync.succeeded", "data": { "mode": "auto", "manual": true, "summary": { "comicUploaded": true } } }
{ "kind": "sync.failed",    "data": { "mode": "auto", "manual": false, "error": "...", "decryptionFailed": false } }
```

### 云同步

同步在**服务端**执行：客户端只查状态、触发动作，WebDAV / S3 的加解密与合并都由
服务端完成（因此代理 / DoH / TLS 与自签证书设置对同步同样生效）。

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/sync/status` | `{status: {...}}`：运行中 / 最近结果 / 设备 ID / 是否已配置 / 自动同步间隔 |
| POST | `/api/v1/sync/run` | `{mode?, syncSettings?, syncPlugins?}` → `{status, summary}` |

`mode` 取 `auto`（下拉 → 合并 → 上传，缺省）/ `upload`（本地覆盖云端，设置与插件仍合并）/
`forceUpload`（跳过解密预检，直接以服务端为准覆盖云端）/ `download`（只下拉合并）/
`test`（只做连接测试，不改状态；可用 `syncSetting` 传入还没保存的配置）。`syncSettings` / `syncPlugins` 是针对本次调用的覆盖，
不传则用 `UserSetting.globalSettingData.syncSetting` 里保存的开关。

```json
{
  "status": {
    "running": false,
    "lastStatus": "succeeded",
    "lastError": null,
    "lastSyncedAt": 1700000000000,
    "lastMode": "auto",
    "deviceId": "…",
    "configured": true,
    "autoSync": true,
    "intervalSeconds": 600,
    "service": "webdav",
    "syncSettings": true,
    "syncPlugins": false
  },
  "summary": { "comicUploaded": true, "comicMergedRecords": 12 }
}
```

失败时错误体额外带 `error.reason`，客户端按它分支而不是匹配文案：

| 状态码 | `error.reason` | 场景 |
|--------|----------------|------|
| `409` | `sync_decryption_failed` | 云端数据无法用当前密钥解密（提示改用 `forceUpload`） |
| `409` | `sync_already_running` | 已有同步在跑（同一时刻只允许一次） |
| `400` | `sync_not_configured` | 未选服务或没填凭据 |
| `400` | — | `mode` 非法（可用值在报错信息里列出） |

设备 ID 与设置块元数据持久化在 `app_meta`（`server.sync_device_id` /
`server.sync_settings_block_meta_v3` / `server.sync_last_status`），所以重启不会换设备身份、
也不会丢「最近一次同步」。后台排期器按 `syncSetting.syncInterval*` 循环（下限 5 秒），
`UserSetting` 变更会立刻重排；未配置或关掉自动同步时只等设置变更事件，不做轮询。

### 数据备份

| 方法 | 路径 | 说明 |
|------|------|------|
| GET | `/api/v1/backup/export?includeDownloads=` | 整库 JSON 附件 |
| POST | `/api/v1/backup/import?restoreDownloads=` | 请求体是备份 JSON，单个事务内清库 + 恢复 |

导出的备份体形如：

```json
{
  "version": "0.1.0",
  "exportedAt": "2024-01-01T00:00:00.000Z",
  "includeDownloads": true,
  "objectbox": { "unifiedComicFavorite": [], "userSetting": [], "...": [] }
}
```

导入端接受完整信封，也接受「只有 `objectbox` 内层内容」的裸对象，方便直接吃旧备份；
`includeDownloads` / `restoreDownloads` 控制是否带上（恢复）下载库目录结构。恢复前会校验
JSON 形态（`objectbox` 不是对象、既没有 `objectbox` 也没有任何已知表键时 `400`），失败时保留
导入前的数据。返回 `{restored, restoreDownloads, restoredGlobalSetting}`，其中
`restoredGlobalSetting` 为真表示备份里带了全局设置并已在服务端生效，客户端应重新拉取设置。

### 用户数据

十张表形状一致，共用一对端点：

```text
GET    /api/v1/{collection}?includeDeleted=&all=&limit=&offset=
GET    /api/v1/{collection}/{key}
PUT    /api/v1/{collection}/{key}     返回 201（新建）/ 200（更新）
DELETE /api/v1/{collection}/{key}
```

| `{collection}` | 表 | 主键 | 删除语义 |
|----------------|----|------|----------|
| `favorites` | `UnifiedComicFavorite` | `uniqueKey` | 软删除 + 清展示字段 |
| `histories` | `UnifiedComicHistory` | `uniqueKey` | 软删除 + 清展示字段 |
| `folders` | `ComicFolder` | `uniqueKey` | 写 `deletedAt` |
| `links` | `ComicLink` | `uniqueKey` | 写 `deletedAt` |
| `follows` | `ComicFollow` | `uniqueKey` | 软删除 |
| `read-preferences` | `ComicReadPreference` | `uniqueKey` | 软删除 |
| `read-chapters` | `ComicReadChapter` | `uniqueKey` | 物理删除（无墓碑列） |
| `search-bookmarks` | `SearchBookmark` | `uniqueKey` | 物理删除（无墓碑列） |
| `search-subscriptions` | `SearchSubscription` | `uniqueKey` | 软删除 |
| `settings` | `UserSetting` | `id` | 物理删除 |

写入的列名必须在白名单内（见 `/api/v1/collections`），未知列直接 `400`，避免拼写错误
被静默忽略，也避免 SQL 注入。

## 代码结构

```text
src/
├── main.rs                  # 参数解析 + 启动 + 优雅退出
├── lib.rs                   # 模块导出与 app(state)
├── config.rs                # CLI / 环境变量 / 默认值 / 路径
├── state.rs                 # AppState：各服务与共享状态
├── download_model.rs        # 下载章节与记录的数据规则，与 App 一致（无 IO）
├── error.rs                 # ApiError → 统一 JSON 错误
├── events.rs                # 广播总线 + ChangeBus 桥接
├── db/
│   ├── mod.rs               # Db：打开、迁移、JSON 参数化读写
│   ├── plugins.rs           # PluginInfo / PluginScript / PluginConfig
│   ├── downloads.rs         # UnifiedComicDownload 与 chapters JSON
│   ├── download_tasks.rs    # DownloadTask 下载队列的状态迁移
│   ├── settings.rs          # app_meta 里的服务端设置
│   └── userdata.rs          # 十张表的 TableSpec + 通用读写
├── services/
│   ├── auth.rs              # 密码、会话与登录限制
│   ├── files.rs             # Web 端的文件操作
│   ├── image_store.rs       # 图片读取：已下载 → 缓存 → 在线拉取
│   ├── log_forward.rs       # 日志转发
│   ├── memory.rs            # 归还空闲内存、释放闲置插件
│   ├── plugin_runtime.rs    # 懒安装 bundle / init / call / fetchImage / debugUrl
│   ├── plugin_fetch.rs      # 插件远端抓取（云列表 / 资源 / npm / release）
│   ├── storage.rs           # 服务端存储统计与缓存清理
│   ├── download_worker.rs   # 下载队列 worker + 进度事件
│   ├── download_worker/device_download.rs # 下载到本机（不落盘）
│   ├── sync_service.rs      # 设备 ID / 块元数据 / 同步执行 / 状态机 / 自动排期
│   ├── export.rs            # 流式 ZIP/CBZ
│   └── image.rs             # 魔数嗅探 Content-Type
└── routes/                  # 见 mod.rs；web.rs 托管静态文件，auth.rs 负责登录检查，
                             # db_rpc.rs / files.rs 是 Web 端专用接口
```

`../breeze-core/src` 里与同步相关的部分：

```text
webdav/          # WebDAV 客户端（自签证书、代理、DoH 走统一 HTTP 栈）
sync/            # 同步协议：codec（加密 / 块元数据）、paths、remote、s3、settings、
                 # plugins、comic 与 tests；server 与 App 共用同一套实现
```

## 测试

```bash
cd rust
cargo test -p breeze-server     # 单元 + 集成（含本地 mock 图源、ZIP 校验、路径穿越拒绝）
cargo test -p breeze-core       # 内核：schema 初始化与迁移、路径编码、QJS
```

集成测试用 `tower::ServiceExt::oneshot` 在进程内调用路由（不起端口），下载链路的
mock 图源用临时 axum 监听器；导出结果用 `zip::ZipArchive` 校验。
`tests/plugin_proxy_storage.rs` 用临时 axum 监听器冒充远端 CDN / npm registry，
覆盖抓取代理、候选降级、brotli 解压、内网拦截、`getInfo` 解析、`debugUrl` 优先
与存储统计 / 缓存清理，全程不访问公网。
