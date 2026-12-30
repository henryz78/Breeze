# 自托管 Web 端

在 NAS、小主机或服务器上运行一个容器，用浏览器访问完整的 Breeze：插件、收藏、历史、
下载、同步等都由服务端完成，换设备打开看到的是同一份数据。一个实例只有一个用户，用密码登录。

## 用 Docker 部署

```bash
git clone --depth 1 -b web https://github.com/henryz78/Breeze.git
cd Breeze
docker compose up -d
```

会直接下载构建好的镜像（`ghcr.io/henryz78/breeze-web`，支持 amd64 与 arm64）。
下载不了时会自动改为在本机构建，也可以加 `--build` 主动构建：要下载 Flutter SDK 并编译前后端，
耗时较长，建议预留 4 GB 内存和 15 GB 磁盘。

打开 `http://<服务器地址>:8080`，第一次访问会要求设置密码（至少 8 位）。**请部署后马上设置**：
设置之前，任何能访问这个端口的人都可以抢先设置。也可以在 `docker-compose.yml` 里用
`BREEZE_PASSWORD` 指定密码，这时网页上不能修改密码。

插件不预装，与 App 一致，登录后在「发现 → 插件商店」安装。

### 装在自己的电脑上

Windows 与 macOS 先安装并启动 [Docker Desktop](https://www.docker.com/products/docker-desktop/)。
不需要下载源码，一条命令就能启动：

```bash
docker run -d --name breeze --restart unless-stopped -p 8080:8080 -v breeze_data:/data ghcr.io/henryz78/breeze-web:latest
```

然后打开 `http://localhost:8080` 设置密码。同一局域网的手机用 `http://<电脑的局域网 IP>:8080` 访问；
只想本机使用时，把 `-p 8080:8080` 换成 `-p 127.0.0.1:8080:8080`。电脑关机或睡眠时无法访问。

用这种方式安装的，更新时先拉取新镜像、删掉旧容器，再执行一次上面的命令，数据在 `breeze_data` 卷里，不会丢：

```bash
docker pull ghcr.io/henryz78/breeze-web:latest
docker rm -f breeze
```

需要代理才能访问漫画站时，登录后在「设置 → 内容与网络」里填写代理地址。容器里的 `127.0.0.1` 是容器自己，
代理软件装在同一台电脑上时要填 `host.docker.internal`，并在代理软件里允许局域网连接。

### 更新

```bash
docker compose pull
docker compose up -d
```

数据库会自动升级。更新前建议先备份数据。

每次推送到 `web` 分支，通过测试后都会更新 `latest`，并另存一个带日期和提交号的标签
（如 `20261226-675d2cd`）。新版本有问题时，把 `docker-compose.yml` 里的 `latest` 换成旧标签即可退回。

### 管理页面

「更多 → 管理」可以查看运行状态、AI 用量、登录的设备和最近的错误，也能备份、恢复或清空数据。

下面两节的环境变量都能在这里修改：

- 保存后立即生效，存在 `settings.json`，优先于环境变量；改过的项可以恢复成部署时填的值。
- 密钥只能换成新的，不会显示，也不进备份。
- 能登录的人都能进入这个页面。要给别人用时请留意。

AI 用量从装上这个版本后开始记，保留 30 天。最近的错误在重启后清空。

### 下载位置与缓存上限

| 环境变量 | 默认 | 说明 |
|----------|------|------|
| `BREEZE_DOWNLOAD_TARGET` | `server` | `server` 把漫画存在服务器；`device` 由浏览器存到打开网页的设备。二选一，没选的那种会被拒绝 |
| `BREEZE_CACHE_LIMIT_MB` | 不限 | 图片缓存最多占多少 MB；网页设置里的上限更小时按网页的 |

用 `device` 时：

- 漫画存进**浏览器**，和平时一样出现在「书架 → 下载」和「下载任务」里，先放在书架根目录。
- 联网打开过一次网页（多等十几秒让它存好）之后，断网时也能打开，看下载的漫画；收藏和历史显示上次看到的，搜索、在线阅读和 AI 用不了。断网时的阅读进度会在下次联网打开时补交。
- 需要 HTTPS 或 localhost；用 `http://` 的局域网地址访问时，改为每本下载成一个 ZIP，与「导出漫画」同格式，可以导入 App。
- 下载时要留在这个网页，切走或锁屏会暂停，回来后继续；没下完的那一章要重新下载。
- 这些漫画只在下载它的那台设备上，**不需要密码就能打开**，退出登录也不会删除；清除浏览器的网站数据会一起清掉。iPhone 要先添加到主屏幕，再从那个图标打开和下载。
- 图片仍经过服务器转发，只是不写磁盘，流量照常计算。
- 「导出漫画」由浏览器打包成 ZIP，不经过服务器，单本最多 4 GB。
- 之前存在服务器上的漫画不受影响，仍可阅读、导出和删除；导入漫画仍会存在服务器。

缓存每半小时检查一次，期间可能暂时超过上限；磁盘快满时会提前清理。

### AI 找漫画

设置下面前三项后才会出现：

- **找漫画**：入口在「发现」页和搜索页。用一句话或一张图找，可以指定角色、标签、语言和不要的内容；只推荐已启用的漫画源里能搜到的。不够时点「再来几部」。
- **按口味推荐**：根据收藏、阅读记录和你说过的长期喜好推荐。长期喜好会自动记下，点页面右上角的爱心可以查看和修改。
- **值不值得看**：在漫画详情页，读完标签、简介和评论后给出结论。


| 环境变量 | 说明 |
|----------|------|
| `BREEZE_AI_BASE_URL` | OpenAI 兼容接口的地址，不含 `/chat/completions`，如 `https://api.commandcode.ai/provider/v1` |
| `BREEZE_AI_KEY` | 接口的密钥 |
| `BREEZE_AI_MODEL` | 模型名；要能调用工具，用图片找漫画还要能看图。可以填多个，用逗号隔开，第一个是默认的 |
| `BREEZE_TAVILY_KEY` | 可不填。[Tavily](https://tavily.com) 的密钥，填了才会联网搜索 |
| `BREEZE_AI_EXTRA_BODY` | 可不填。附加到每个模型请求里的参数，写成 JSON，写法以服务商为准，如 `{"temperature":0.5}` |

- 这些也可以在「更多 → 管理」里填。填好地址和密钥后，点「AI 模型」里的「拉取模型」就能搜索和勾选；服务商标明不能用这种接口对话的模型不会列出来。
- 勾选了多个模型时，在对话页面的输入框上方切换，随时能换；「值不值得看」用默认的模型。每个模型的价格和能力不同，不能调用工具的模型用不了。
- 「思考」默认关闭，回答更快。有的模型关不掉，会改成想得最少（`reasoning_effort` 为 `low`）；在附加参数里写了 `reasoning_effort` 时，这个开关不起作用。
- 费用由密钥所属的账号承担；能登录的人都能用，没有次数限制。
- 用户说的话、上传的图片、长期喜好和搜到的漫画资料会发给模型服务商；搜索词会发给 [Bangumi](https://bgm.tv)、Tavily 和漫画源。
- 要求按口味推荐时，收藏和看过的漫画的书名、标签和作者会发给模型服务商。
- 用「值不值得看」时，这部漫画的资料和评论会发给模型服务商，不含评论者的名字。
- 对话存在服务器上，刷新网页或换设备可以接着聊，也会随备份导出。右上角的「对话记录」可以打开或删除以前的对话。图片不保存。
- 对话太长时，较早的部分会自动压缩成摘要，再发给模型服务商。

### 数据与备份

数据都在容器的 `/data`（`docker-compose.yml` 里的 `breeze_data` 卷）：

| 路径 | 内容 |
|------|------|
| `breeze.sqlite3` | 收藏、历史、插件、设置 |
| `downloads/` | 已下载与导入的漫画 |
| `files/` | 自定义字体等 |
| `auth.json` | 登录密码的哈希与登录状态 |
| `settings.json` | 在管理页面改过的设置，含密钥 |
| `cache/`、`temp/` | 图片缓存与临时文件，可以随时删除 |

「设置 → 存储 → 数据导入/导出」导出的备份与 App 通用，可以在两边互相导入。

想把数据放到指定目录时，把卷改成 `- /你的目录:/data`。容器以 UID 1000 运行，
需要先执行 `chown -R 1000:1000 /你的目录`。

### 忘记密码

用 `BREEZE_PASSWORD` 指定密码的，改掉它再重新创建容器即可。否则删除 `auth.json` 后重启，再打开网页重新设置：

```bash
docker compose exec breeze rm /data/auth.json
docker compose restart
```

## 用 Unikraft Cloud 部署

推送到 `web` 分支时，CI 会顺带把镜像转成 Unikraft 的格式上传到 `<组织>/breeze-web:latest`
（平台不能直接运行 ghcr 上的镜像）。仓库里需要先设置：

- Secret `UKC_TOKEN`：Unikraft Cloud 的访问令牌，没有时跳过这一步；
- Variable `UKC_ORG`：组织名。

创建实例时：

- 服务端口 `443:8080/http+tls`，再加 `80:443/http+redirect`；
- 挂一个卷到 `/data`，否则重建实例后数据会丢；
- 设置 `BREEZE_TRUST_PROXY=1`。磁盘小时再加 `BREEZE_DOWNLOAD_TARGET=device` 与 `BREEZE_CACHE_LIMIT_MB`；
- 关闭 scale-to-zero，否则闲置后追更、同步等后台任务会停下。

实例固定使用创建时的镜像，CI 上传后不会自动更新，只重启也不会换版本：要先停止实例，把镜像重新设为
`<组织>/breeze-web:latest`，再启动。数据在卷里，不受影响。

忘记密码时，给实例加上环境变量 `BREEZE_PASSWORD` 再重启，就会换成新密码并退出所有设备；
去掉它再重启后，密码不变，又可以在网页上修改。

平台限制单次请求最大 8 MB，网页上传大文件时会自动分块。

## 从外网访问

请放在 HTTPS 反向代理后面，不要直接把 8080 端口暴露到公网。HTTPS 下浏览器才会启用多线程渲染，
滚动更流畅。反向代理需要支持 WebSocket，单次请求至少允许 8 MB（网页上传大文件时会分成 4 MB 一块）。

再设置 `BREEZE_TRUST_PROXY=1`，登录限制就按访客的 IP 计算；不设时一个人输错太多次，其他人也要等一分钟才能登录。
代理必须把访客 IP 写在 `X-Forwarded-For` 的最后（下面两种都可以）。能绕过代理直接访问 8080 端口时不要开，访客可以伪造 IP。

Caddy：

```caddyfile
breeze.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Nginx：

```nginx
location / {
    proxy_pass http://127.0.0.1:8080;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_read_timeout 1h;
    client_max_body_size 0;
    proxy_request_buffering off;
}
```

只支持部署在域名根路径，不支持 `https://example.com/breeze/` 这样的子路径。

服务端会替插件访问网络，默认允许访问内网地址（局域网 WebDAV、Komga 等需要）。
只安装你信任的插件；不需要时可以在「设置 → 内容与网络」里关掉「允许服务端访问内网」。

## 与 App 的差别

浏览器做不到、或需要换一种方式的功能：

- **网页登录**：浏览器读不到其他网站的 Cookie。需要网页登录的插件会让你在新标签页登录，
  再把 Cookie 粘贴回来。
- **图片超分**：依赖设备上的原生库，网页端不可用。
- **系统通知**：追更结果只在页面内提示。
- **音量键翻页、应用锁** 依赖系统权限，网页端不可用。
- **动态取色、横屏锁定、状态栏显示** 由系统控制，浏览器改不了，设置里不显示。

## 不用 Docker

```bash
# Web 端：需要 Flutter 3.50.0、Python 3（带 fonttools、brotli 模块）与 brotli
python3 script/web/fetch_fonts.py /tmp/breeze-fonts
flutter build web --wasm --release --no-web-resources-cdn
script/web/package.sh build/web /tmp/breeze-fonts

# 服务端：需要 Rust 与 Clang
cargo build --release --manifest-path rust/Cargo.toml -p breeze-server
rust/target/release/breeze-server --data-dir ./breeze_data --web-dir build/web
```

全部参数与接口见 [`rust/breeze-server/README.md`](../rust/breeze-server/README.md)。
