// 让原版界面能用上存在浏览器里的漫画，断网时也能打开：
//   1. 应用文件：直接用 offline_download.js 存好的那一份，不必逐个问服务器有没有更新，打开快得多；
//      新版本在后台存好，下次打开生效。断网又没有存过时退回 offline.html；
//   2. 服务端接口：下载记录、书架链接、下载任务加上本机的，图片优先用本机的；
//   3. 断网时，用最近一次读到的设置、阅读记录等回答，阅读记录先存着，连上后补交。
// 其余请求原样交给服务端。

importScripts('/offline_store.js');

const store = globalThis.breezeStore;
const API = '/api/v1/';
const SHELL = 'breeze-shell';
const APP = 'breeze-app/';
/** 有信号但不通时，请求会一直挂着；有本机数据可用时最多等这么久。 */
const PATIENCE_MS = 8000;
/** 要和服务端数据合并时多等一会：太早放弃，网慢时就会少显示。 */
const MERGE_PATIENCE_MS = 25000;

addEventListener('install', () => skipWaiting());
addEventListener('activate', (event) => event.waitUntil(clients.claim()));
// 强制刷新的页面不归 Service Worker 管，由页面请求接管。
addEventListener('message', (event) => {
  if (event.data === 'claim') event.waitUntil(clients.claim());
});

/** 用存好的应用文件打开的页面 → 那一份的名字：它的其余文件也要用同一份，不能混进新版本。 */
const savedClients = new Map();

addEventListener('fetch', (event) => {
  const { request } = event;
  const { origin, pathname } = new URL(request.url);
  if (origin !== location.origin) return;
  if (pathname.startsWith(API)) {
    const answer = route(request, pathname.slice(API.length));
    if (answer) event.respondWith(answer);
  } else if (pathname.startsWith('/offline')) {
    event.respondWith(loadShell(request, pathname));
  } else if (request.mode === 'navigate') {
    event.respondWith(openApp(event));
  } else if (request.method === 'GET' || request.method === 'HEAD') {
    event.respondWith(loadFile(event, pathname));
  }
});

// ---------------- 应用文件 ----------------

/** 5xx 来自反向代理：它还在，但后面的服务器没有响应。 */
const isDown = (response) => response.status >= 502 && response.status <= 504;

/** 服务器连不上时返回 null。 */
async function tryFetch(request, patience) {
  const options = patience ? { signal: AbortSignal.timeout(patience) } : {};
  const response = await fetch(request, options).catch(() => null);
  return response && !isDown(response) ? response : null;
}

const matchIn = (cacheName, path) => caches.match(path, { cacheName, ignoreVary: true });

/** 最新的、已经存完整的那一份：首页是最后存的。 */
async function appCache() {
  const names = (await caches.keys()).filter((name) => name.startsWith(APP)).reverse();
  for (const name of names) if (await matchIn(name, '/')) return name;
}

async function loadShell(request, pathname) {
  return (await tryFetch(request, PATIENCE_MS)) ?? (await matchIn(SHELL, pathname)) ?? Response.error();
}

/** 用户主动刷新，或 offline_download.js 检查新版本。 */
const wantsLatest = (request) => request.cache === 'no-cache' || request.cache === 'reload';

async function openApp(event) {
  const cache = await appCache();
  const app = cache && (await seen('auth/status'));
  if (app) readEarly();
  if (!app || wantsLatest(event.request)) {
    const response = await tryFetch(event.request, app && PATIENCE_MS);
    if (response) return response;
    if (!app) return (await matchIn(SHELL, '/offline.html')) ?? Response.error();
  }
  savedClients.set(event.resultingClientId, cache);
  return matchIn(cache, '/');
}

async function loadFile(event, pathname) {
  const { request, clientId } = event;
  const find = async (cache) => cache && (await matchIn(cache, pathname));
  let saved = wantsLatest(request) ? null : await find(savedClients.get(clientId));
  if (!saved) {
    const response = await tryFetch(request);
    // 字体和词典用到时才载入，存应用文件的那一刻可能还没有。
    const isLate = /^\/(fonts|opencc|assets)\//.test(pathname) && request.method === 'GET';
    if (response?.ok && isLate) event.waitUntil(saveAsset(request.url, response.clone()));
    if (response) return response;
    saved = (await find(await appCache())) ?? (await matchIn(SHELL, pathname));
  }
  if (!saved) return fetch(request);
  return request.method === 'HEAD' ? new Response(null, saved) : saved;
}

async function saveAsset(url, response) {
  const cache = await appCache();
  if (cache && !(await matchIn(cache, url))) await (await caches.open(cache)).put(url, response);
}

// ---------------- 服务端接口 ----------------

class Offline extends Error {}

/** 服务端拒绝了请求，把它的响应原样交回页面。 */
class Refused extends Error {
  constructor(response) {
    super(`HTTP ${response.status}`);
    this.response = response;
  }
}

function route(request, path) {
  const [first, ...rest] = path.split('/').map(decodeURIComponent);
  const name = `${request.method} ${path}`;
  let handler;
  if (name === 'GET auth/status') handler = readStatus;
  else if (name === 'POST auth/logout') handler = logout;
  else if (name === 'POST downloads/queue/cancel') handler = cancelTasks;
  else if (first === 'db') handler = () => callDatabase(request, rest[0]);
  else if (first === 'plugins' && rest[1] === 'image') {
    if (request.method === 'GET') handler = () => loadImage(request, rest[0]);
    if (name.endsWith('/sizes')) handler = () => readSizes(request, rest[0]);
  } else if (request.method === 'DELETE' && path.startsWith('downloads/comics/')) {
    handler = () => deleteDownload(request, rest.slice(1));
  }
  if (!handler) return null;
  // 资料库出错（如浏览器的存储坏了）时，联网功能要照常能用。
  const original = request.clone();
  return handler(request).catch((error) => {
    if (error instanceof Refused) return error.response;
    if (error instanceof Offline) {
      const isChinese = /^zh/i.test(navigator.language);
      const message = isChinese ? '连不上服务器，现在只能看下载的漫画' : 'Offline: only downloaded comics are available';
      return json({ error: { code: 'offline', message } }, 503);
    }
    console.error('offline library failed', path, error);
    return fetch(original);
  });
}

/** 应用启动时依次要读的数据。一个一个问，手机网络上每个都要多等一个来回，所以打开页面时一起先问。 */
const STARTUP = [
  ['db_user_settings_get', {}],
  ['db_plugins_list_infos', {}],
  ['db_plugins_get_info_by_uuid', { uuid: 'zephyr_local_comic' }],
  ['db_plugins_get_script_by_uuid', { uuid: 'zephyr_local_comic' }],
];
const EARLY_MS = 15000;
const early = new Map();

function readEarly() {
  early.clear();
  const at = Date.now();
  const ask = (key, request) => early.set(key, { at, response: tryFetch(request, PATIENCE_MS) });
  ask('auth/status', new Request(`${API}auth/status`));
  for (const [name, args] of STARTUP) ask(`${name} ${JSON.stringify(args)}`, databaseRequest(name, args));
}

/** 用提前问到的回答；没有、过期或出错时照常去问。和 tryFetch 一样，服务器连不上时返回 null。 */
async function takeEarly(key, ask) {
  const entry = early.get(key);
  if (!entry || Date.now() - entry.at > EARLY_MS) return ask();
  const response = await entry.response;
  // 等待期间可能刚写入过，那份就旧了。
  if (early.get(key) !== entry) return ask();
  if (!response) return null;
  return response.ok ? response.clone() : ask();
}

const json = (value, status = 200) =>
  new Response(JSON.stringify(value), { status, headers: { 'content-type': 'application/json' } });

const seen = (key) => store.get('seen', key);
const remember = (key, text) => store.put('seen', text, key).catch(() => {});

async function readStatus(request) {
  const patience = (await seen('auth/status')) && PATIENCE_MS;
  const response = await takeEarly('auth/status', () => tryFetch(request, patience));
  // 只用一次：登录、退出后要重新问。
  early.delete('auth/status');
  if (!response) {
    const text = await seen('auth/status');
    if (!text) throw new Offline();
    return json({ ...JSON.parse(text), offline: true });
  }
  if (response.ok) {
    const text = await response.clone().text();
    if (JSON.parse(text).authenticated) {
      await remember('auth/status', text);
      await submitOutbox().catch((error) => console.warn('reading records not submitted', error));
    }
  }
  return response;
}

/** 记下的数据里有设置，可能含密码；下载的漫画留着。 */
async function logout(request) {
  await store.transact(['seen', 'outbox'], 'readwrite', async (seen, outbox) => {
    seen.clear();
    outbox.clear();
  });
  return fetch(request);
}

const databaseRequest = (name, args, handle = 0) =>
  new Request(`${API}db/${name}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json; charset=utf-8' },
    body: JSON.stringify({ handle, args }),
  });

/** 调用服务端的数据库函数，返回响应文本，空值为 null。 */
async function askServer(name, args, handle = 0) {
  const response = await tryFetch(databaseRequest(name, args, handle), MERGE_PATIENCE_MS);
  if (!response) throw new Offline();
  if (!response.ok) throw new Refused(response);
  return response.status === 204 ? null : response.text();
}

/** 收藏和历史列表：没有记下过时要报错，显示成空的会让人以为丢了。 */
const SHELVES = /^db_(links_list_shelf_links|histories_list_active)$/;

/** 其余断网时能用旧数据回答的读取。 */
const REPLAYED =
  /^db_(user_settings_get|plugins_list_infos$|plugins_get_(info|script)_by|plugin_config_load|folders_(get|list)|histories_get_by_key$|read_chapters_(get_by_key|list_by_comic)|read_preferences_get|favorites_(get_by_key$|list_active_keys)|follows_(get_by_key|list_active))/;

/** 断网时这些列表只剩本机的部分。收藏的链接本机没有，不在内。 */
const LOCAL = /^db_(downloads|links|download_tasks)_/;
const isReplayed = (name) => REPLAYED.test(name) || SHELVES.test(name);
const isLocal = (name, { typeData = 'download' }) => LOCAL.test(name) && typeData === 'download';

async function callDatabase(request, name) {
  const { handle, args } = await request.clone().json();
  const key = `${name} ${JSON.stringify(args)}`;
  if (!isReplayed(name)) early.clear();
  const server = (otherArgs = args, otherName = name) => askServer(otherName, otherArgs, handle);
  const answer = isLocal(name, args) ? localHandlers[name.replace(LOCAL, '$1.')] : otherHandlers[name];
  let result;
  if (answer) {
    result = await answer(args, server);
  } else {
    // 不涉及本机数据，不限时间：备份、导入等可能很久。
    const patience = isReplayed(name) && (await seen(key)) && PATIENCE_MS;
    const response = await takeEarly(key, () => tryFetch(request, patience));
    if (response) {
      if (response.ok && isReplayed(name)) await remember(key, (await response.clone().text()) || null);
      return response;
    }
    result = await replay(name, key);
  }
  if (result === null || result === undefined) return new Response(null, { status: 204 });
  if (typeof result === 'string') return new Response(result, { headers: { 'content-type': 'text/plain; charset=utf-8' } });
  return json(result);
}

async function replay(name, key) {
  // 断网时没有别人在改，事务只要能走完。
  if (name === 'db_begin') return 1;
  if (name === 'db_commit' || name === 'db_rollback') return null;
  const text = await seen(key);
  if (text !== undefined) return text;
  if (!REPLAYED.test(name)) throw new Offline();
  return /_list_/.test(name) ? [] : null;
}

// ---------------- 下载记录、书架链接、下载任务 ----------------

const { parse } = store;

/** 时间的写法不统一（有没有时区、几位小数），不能直接比较文字。 */
const timeOf = (text) => (text ? Date.parse(text) : 0);
const isBefore = (a, b) => timeOf(a) < timeOf(b);

/** 服务端的那部分；断网时为 `fallback`，只显示本机的。 */
async function serverPart(server, fallback, ...call) {
  try {
    return parse(await server(...call)) ?? fallback;
  } catch (error) {
    if (error instanceof Offline) return fallback;
    throw error;
  }
}

/** 同一本漫画服务端和本机都有时，章节合在一起，记录用服务端的。 */
function joinComic(remote, local) {
  if (!remote || !local) return remote ?? local ?? null;
  const latest = isBefore(remote.downloadedAt, local.downloadedAt) ? local : remote;
  const joined = { ...remote, downloadedAt: latest.downloadedAt };
  if ('chapters' in remote && 'chapters' in local) Object.assign(joined, joinPayload(remote, local));
  return joined;
}

function joinPayload(remote, local) {
  if (!remote || !local) return remote ?? local ?? null;
  const chapters = store.joinChapters(parse(remote.chapters) ?? [], parse(local.chapters) ?? []);
  return store.payloadOf(parse(remote.detailJson) ?? parse(local.detailJson), chapters);
}

function joinComics(remote, local) {
  const byKey = new Map(local.map((row) => [row.uniqueKey, row]));
  const joined = remote.map((row) => {
    const mine = byKey.get(row.uniqueKey);
    byKey.delete(row.uniqueKey);
    return joinComic(row, mine);
  });
  return [...joined, ...byKey.values()];
}

/** 完整的记录；`filter` 先按轻量字段筛选，免得读出全部大字段。 */
async function fullComics(filter) {
  const rows = (await store.all('comics')).filter(filter);
  return Promise.all(rows.map(async (row) => ({ ...row, ...(await store.get('payloads', row.uniqueKey)) })));
}

const comicByKey = async (key) => (await fullComics((row) => row.uniqueKey === key))[0];
const payload = (key) => store.get('payloads', key);

/** 记录只在本机，服务端没有；断网时无法知道，当作只在本机。 */
async function isOnlyHere(server, key) {
  if (!(await store.get('comics', key))) return false;
  const rows = await serverPart(server, [], { uniqueKeys: [key] }, 'db_downloads_get_shelf_by_keys');
  return rows.length === 0;
}

async function putComic(row, server) {
  const mine = await store.get('comics', row.uniqueKey);
  if (!mine) return Number(await server({ recordJson: JSON.stringify(row) }, 'db_downloads_put'));
  const { chapters, detailJson, ...record } = row;
  const isMine = mine.id === row.id;
  await store.transact(['comics', 'payloads'], 'readwrite', async (comics, payloads) => {
    comics.put({ ...record, id: mine.id });
    if (isMine) payloads.put({ chapters, detailJson }, row.uniqueKey);
  });
  store.announce('comics');
  if (isMine) return mine.id;
  // 服务端没有本机的章节，不能写进它的记录里。
  const remote = parse(await server({ uniqueKey: row.uniqueKey }, 'db_downloads_get_by_key'));
  const kept = { ...row, chapters: remote.chapters, detailJson: remote.detailJson };
  return Number(await server({ recordJson: JSON.stringify(kept) }, 'db_downloads_put'));
}

/** 书架一页。本机的排在服务端的前面（倒序）或后面（正序），各自按时间排。 */
async function listShelf(args, server) {
  const { typeData, folderSyncId, allFolders, sort, offset, limit } = args;
  const ascending = sort === 'da' || sort === 'va';
  const comics = new Map((await store.all('comics')).map((row) => [row.uniqueKey, row]));
  const links = (await store.all('links')).filter(
    (link) => link.typeData === typeData && (allFolders || (link.folderSyncId || '') === (folderSyncId || '')),
  );
  if (links.length === 0) return serverPart(server, []);
  const readTime = async (link) => {
    if (sort[0] !== 'v') return timeOf(comics.get(link.comicUniqueKey)?.downloadedAt);
    const history = await seen(`db_histories_get_by_key ${JSON.stringify({ uniqueKey: link.comicUniqueKey })}`);
    return timeOf(parse(history)?.lastReadAt);
  };
  const timed = await Promise.all(links.map(async (link) => ({ link, time: await readTime(link) })));
  timed.sort((a, b) => (a.time - b.time || a.link.id - b.link.id) * (ascending ? 1 : -1));
  const mine = timed.map(({ link }) => link);
  if (ascending) {
    // shortcut: 要知道服务端有多少条才能接上，所以整个取来；服务端的书架有几千本时再改成分页。
    const remote = await serverPart(server, [], { ...args, offset: 0, limit: 1000000 });
    return [...remote, ...mine].slice(offset, offset + limit);
  }
  const page = mine.slice(offset, offset + limit);
  const missing = limit - page.length;
  if (missing === 0) return page;
  const from = Math.max(0, offset - mine.length);
  return [...page, ...(await serverPart(server, [], { ...args, offset: from, limit: missing }))];
}

async function putLink(link, server) {
  const mine = (await store.all('links')).find((row) => row.id === link.id || row.uniqueKey === link.uniqueKey);
  if (!mine && !(link.typeData === 'download' && (await isOnlyHere(server, link.comicUniqueKey)))) {
    return Number(await server({ recordJson: JSON.stringify(link) }, 'db_links_put'));
  }
  const id = mine?.id ?? store.newId();
  await store.transact(['links'], 'readwrite', async (links) => {
    if (mine) links.delete(mine.uniqueKey);
    links.put({ ...link, id });
  });
  store.announce('links');
  return id;
}

const listLinks = (filter) => async (args, server) => [
  ...(await serverPart(server, [])),
  ...(await store.all('links')).filter((link) => filter(link, args)),
];

const inFolder = (link, args) => (link.folderSyncId || '') === (args.folderSyncId || '');
const isType = (link, args) => link.typeData === args.typeData;

async function savesToDevice() {
  // 刚打开网页就点下载时，还没有记下状态。
  if ((await seen('auth/status')) === undefined) await readStatus(new Request(`${API}auth/status`));
  return Boolean(parse(await seen('auth/status'))?.downloadToDevice);
}

async function putTask(task, server) {
  const isMine = task.id > 0 ? await store.get('tasks', task.id) : await savesToDevice();
  if (!isMine) return Number(await server({ recordJson: JSON.stringify(task) }, 'db_download_tasks_put'));
  const id = task.id || store.newId();
  await store.put('tasks', { ...task, id });
  store.announce('tasks');
  return id;
}

const listTasks = (filter) => async (args, server) => [
  ...(await serverPart(server, [])),
  ...(await store.all('tasks')).filter((task) => filter(task, args)),
];

/** 按 id 删除：本机有的在本机删，其余交给服务端。返回删除的数量。 */
const removeByIds = (name) => async (args, server) => {
  const ids = args.ids ?? [args.id];
  const mine = (await store.all(name)).filter((row) => ids.includes(row.id));
  await store.transact([name], 'readwrite', async (rows) => {
    for (const row of mine) rows.delete(row[rows.keyPath]);
  });
  if (mine.length) store.announce(name);
  const rest = ids.filter((id) => !mine.some((row) => row.id === id));
  if (rest.length === 0) return mine.length;
  return mine.length + Number(await server(args.ids ? { ids: rest } : args));
};

async function putMany(rows, putOne, server) {
  const ids = [];
  for (const row of rows) ids.push(await putOne(row, server));
  return ids;
}

/** 全部清空：两边都清。 */
const removeAll = (name) => async (args, server) => {
  const count = (await store.all(name)).length;
  await store.transact([name], 'readwrite', async (rows) => rows.clear());
  store.announce(name);
  return count + Number(await server());
};

const localHandlers = {
  'downloads.get_by_id': async ({ id }, server) => {
    const [mine] = await fullComics((row) => row.id === id);
    if (mine) return mine;
    const remote = await serverPart(server, null);
    return remote && joinComic(remote, await comicByKey(remote.uniqueKey));
  },
  'downloads.get_by_key': async ({ uniqueKey }, server) =>
    joinComic(await serverPart(server, null), await comicByKey(uniqueKey)),
  'downloads.get_by_keys': async ({ uniqueKeys }, server) =>
    joinComics(await serverPart(server, []), await fullComics((row) => uniqueKeys.includes(row.uniqueKey))),
  'downloads.get_shelf_by_keys': async ({ uniqueKeys }, server) =>
    joinComics(
      await serverPart(server, []),
      (await store.all('comics')).filter((row) => uniqueKeys.includes(row.uniqueKey)),
    ),
  'downloads.get_first_by_comic_id': async ({ comicId }, server) =>
    (await serverPart(server, null)) ?? (await fullComics((row) => row.comicId === comicId))[0],
  'downloads.get_all': async (_, server) => joinComics(await serverPart(server, []), await fullComics(() => true)),
  'downloads.list_active': async (_, server) => joinComics(await serverPart(server, []), await fullComics(() => true)),
  'downloads.list_keys_by_source': async ({ source }, server) => {
    const mine = (await store.all('comics')).filter((row) => row.source === source);
    return [...new Set([...(await serverPart(server, [])), ...mine.map((row) => row.uniqueKey)])];
  },
  'downloads.get_chapters_json': async ({ uniqueKey }, server) => {
    const mine = await payload(uniqueKey);
    if (!mine) return server();
    return joinPayload(await serverPart(server, null, { uniqueKey }, 'db_downloads_get_chapter_payload'), mine).chapters;
  },
  'downloads.get_detail_json': async ({ uniqueKey }, server) => {
    const mine = await payload(uniqueKey);
    if (!mine) return server();
    return joinPayload(await serverPart(server, null, { uniqueKey }, 'db_downloads_get_chapter_payload'), mine).detailJson;
  },
  'downloads.get_chapter_payload': async ({ uniqueKey }, server) =>
    joinPayload(await serverPart(server, null), await payload(uniqueKey)),
  'downloads.count': async (_, server) => (await serverPart(server, 0)) + (await store.all('comics')).length,
  'downloads.put': ({ recordJson }, server) => putComic(JSON.parse(recordJson), server),
  'downloads.put_many': ({ recordsJson }, server) => putMany(JSON.parse(recordsJson), putComic, server),
  'downloads.remove_by_id': async ({ id }, server) => {
    const mine = (await store.all('comics')).find((row) => row.id === id);
    // 服务端的记录删掉之后，页面还会删除整本的文件，那时再删本机的。
    if (!mine) return server();
    await store.removeComic(mine.source, mine.comicId);
    return 1;
  },

  'links.get_by_id': async ({ id }, server) =>
    (await store.all('links')).find((link) => link.id === id) ?? server(),
  'links.get_by_unique_key': async ({ uniqueKey }, server) =>
    (await store.get('links', uniqueKey)) ?? serverPart(server, null),
  'links.get_all': listLinks(() => true),
  'links.list_by_type': listLinks(isType),
  'links.list_active_by_type': listLinks(isType),
  'links.list_by_folder': listLinks((link, args) => isType(link, args) && inFolder(link, args)),
  'links.list_active_by_folder': listLinks((link, args) => isType(link, args) && inFolder(link, args)),
  'links.list_by_comic': listLinks((link, args) => link.comicUniqueKey === args.comicUniqueKey),
  'links.list_active_by_comic': listLinks(
    (link, args) => isType(link, args) && link.comicUniqueKey === args.comicUniqueKey,
  ),
  'links.list_shelf_links': listShelf,
  'links.count_active_by_folder': async ({ typeData, sources }, server) => {
    const counts = await serverPart(server, {});
    for (const link of await linksFrom(typeData, sources)) {
      const folder = link.folderSyncId || '';
      counts[folder] = (counts[folder] ?? 0) + 1;
    }
    return counts;
  },
  'links.latest_comic_key_by_folder': async ({ typeData, sources }, server) => {
    const latest = await serverPart(server, {});
    const mine = (await linksFrom(typeData, sources)).sort((a, b) => a.createdAt - b.createdAt);
    for (const link of mine) if (link.folderSyncId) latest[link.folderSyncId] = link.comicUniqueKey;
    return latest;
  },
  'links.put': ({ recordJson }, server) => putLink(JSON.parse(recordJson), server),
  'links.put_many': ({ recordsJson }, server) => putMany(JSON.parse(recordsJson), putLink, server),
  'links.remove_by_id': removeByIds('links'),

  'download_tasks.get_by_id': async ({ id }, server) => (await store.get('tasks', id)) ?? serverPart(server, null),
  'download_tasks.get_all': listTasks(() => true),
  'download_tasks.list_incomplete': listTasks((task) => !task.isCompleted),
  'download_tasks.list_completed': listTasks((task) => task.isCompleted),
  'download_tasks.list_by_comic_id': listTasks((task, { comicId }) => task.comicId === comicId),
  'download_tasks.count': async (_, server) => (await serverPart(server, 0)) + (await store.all('tasks')).length,
  'download_tasks.count_incomplete': async (_, server) =>
    (await serverPart(server, 0)) + (await store.all('tasks')).filter((task) => !task.isCompleted).length,
  'download_tasks.put': ({ recordJson }, server) => putTask(JSON.parse(recordJson), server),
  'download_tasks.put_many': ({ recordsJson }, server) => putMany(JSON.parse(recordsJson), putTask, server),
  'download_tasks.remove_by_id': removeByIds('tasks'),
  'download_tasks.remove_by_ids': removeByIds('tasks'),
  'download_tasks.remove_all': removeAll('tasks'),
};

async function linksFrom(typeData, sources) {
  const comics = new Map((await store.all('comics')).map((row) => [row.uniqueKey, row]));
  return (await store.all('links')).filter((link) => {
    const source = comics.get(link.comicUniqueKey)?.source;
    return link.typeData === typeData && source && (!sources?.length || sources.includes(source));
  });
}

async function cancelTasks(request) {
  const { ids } = await request.clone().json();
  const cancelled = await store.transact(['tasks'], 'readwrite', async (tasks) => {
    const mine = (await store.ask(tasks.getAll())).filter((task) => ids.includes(task.id));
    // 正在下载的那一章，网页发现任务没了就会停下。
    for (const task of mine) if (!task.isCompleted) tasks.delete(task.id);
    return mine.map((task) => task.id);
  });
  if (cancelled.length) store.announce('tasks');
  const rest = ids.filter((id) => !cancelled.includes(id));
  if (rest.length === 0) return json({ cancelled: cancelled.length });
  const response = await fetch(new Request(request, { body: JSON.stringify({ ids: rest }) }));
  if (!response.ok) return response;
  return json({ cancelled: cancelled.length + (await response.json()).cancelled });
}

async function deleteDownload(request, [source, comicId, kind, chapterKey]) {
  if (kind && kind !== 'chapters') return fetch(request);
  const removed = kind
    ? await store.removeChapter(source, comicId, chapterKey)
    : await store.removeComic(source, comicId);
  // 服务端可能也有这一本；没有时它返回 404。
  const response = await tryFetch(request);
  if (removed && (!response || response.status === 404)) return new Response(null, { status: 204 });
  if (!response) throw new Offline();
  return response;
}

// ---------------- 图片 ----------------

async function loadImage(request, source) {
  const query = new URL(request.url).searchParams;
  const comicId = query.get('comicId');
  const path = query.get('path');
  const chapters = [query.get('storageChapterId'), query.get('chapterId')];
  const isCover = query.get('pictureType') === 'cover';
  if (!isCover) {
    const page = await store.findPage(source, comicId, chapters, path);
    const image = page && (await store.readImage(page));
    if (image) return image;
  } else {
    const comic = await store.get('comics', store.keyOf(source, comicId));
    const cover = comic && parse(comic.cover)?.path === path && (await store.readCover(source, comicId));
    if (cover) return cover;
  }
  const response = await tryFetch(request);
  if (response) return response;
  const cover = isCover && (await store.readCover(source, comicId));
  if (cover) return cover;
  throw new Offline();
}

async function readSizes(request, source) {
  const { items } = await request.clone().json();
  const pages = await Promise.all(
    items.map((item) => store.findPage(source, item.comicId, [item.storageChapterId, item.chapterId], item.path)),
  );
  if (pages.every(Boolean)) return json({ sizes: pages.map((page) => page.size) });
  const response = await tryFetch(request);
  if (response && !response.ok) return response;
  const { sizes } = response ? await response.json() : { sizes: [] };
  return json({ sizes: pages.map((page, index) => page?.size ?? sizes[index] ?? null) });
}

// ---------------- 断网时的写入 ----------------

/** 先交给服务端；断网时存着。两种情况都更新记下的那份，之后断网时读到的才是最新的。 */
async function write(server, records, update, isSubmitted) {
  let result;
  try {
    result = parse(await server());
  } catch (error) {
    if (!(error instanceof Offline)) throw error;
    if (isSubmitted) for (const record of records) await store.put('outbox', record, isSubmitted(record));
  }
  for (const record of records) await update(record);
  return result;
}

const historyKey = ({ uniqueKey }) => `db_histories_get_by_key ${JSON.stringify({ uniqueKey })}`;
const updateHistory = (record) => remember(historyKey(record), JSON.stringify(record));
const saveHistory = (record) => `histories ${record.uniqueKey}`;

async function updateReadChapters(record) {
  const { source, comicId, uniqueKey } = record;
  await remember(`db_read_chapters_get_by_key ${JSON.stringify({ uniqueKey })}`, JSON.stringify(record));
  const key = `db_read_chapters_list_by_comic ${JSON.stringify({ source, comicId })}`;
  const others = (parse(await seen(key)) ?? []).filter((row) => row.uniqueKey !== record.uniqueKey);
  await remember(key, JSON.stringify([...others, record]));
}
const saveReadChapter = (record) => `read_chapters ${record.uniqueKey}`;

const updatePreference = (record) =>
  remember(`db_read_preferences_get_by_key ${JSON.stringify({ uniqueKey: record.uniqueKey })}`, JSON.stringify(record));

const favoriteKey = (uniqueKey) => `db_favorites_get_by_key ${JSON.stringify({ uniqueKey })}`;

const otherHandlers = {
  // 收藏页一次读几千本，逐本记下，断网时才能按任意范围回答。
  db_favorites_get_by_keys: async ({ uniqueKeys }, server) => {
    try {
      const rows = parse(await server()) ?? [];
      await store.transact(['seen'], 'readwrite', (seen) => {
        for (const row of rows) seen.put(JSON.stringify(row), favoriteKey(row.uniqueKey));
      });
      return rows;
    } catch (error) {
      if (!(error instanceof Offline)) throw error;
      const texts = await Promise.all(uniqueKeys.map((key) => seen(favoriteKey(key))));
      return texts.filter(Boolean).map(parse);
    }
  },
  db_histories_put: async ({ recordJson }, server) =>
    (await write(server, [JSON.parse(recordJson)], updateHistory, saveHistory)) ?? 1,
  db_read_chapters_put: async ({ recordJson }, server) =>
    (await write(server, [JSON.parse(recordJson)], updateReadChapters, saveReadChapter)) ?? 1,
  db_read_chapters_put_many: async ({ recordsJson }, server) => {
    const records = JSON.parse(recordsJson);
    return (await write(server, records, updateReadChapters, saveReadChapter)) ?? records.map(() => 1);
  },
  // 设置只在断网期间生效，不补交：别的设备可能已经改过。
  db_read_preferences_put: async ({ recordJson }, server) =>
    (await write(server, [JSON.parse(recordJson)], updatePreference)) ?? 1,
  db_user_settings_put: async ({ recordJson }, server) => {
    await write(server, [recordJson], (text) => remember('db_user_settings_get {}', text));
    return null;
  },
  // 阅读时长（见 reading_time_service.dart）：每次写入都是累计值，先存最新的，连上后补交。
  db_plugin_config_save: async (args, server) => {
    if (args.name !== 'breeze.reading_time') return server();
    const pending = `plugin_config ${args.key}`;
    try {
      const saved = await server();
      // 已经交了更新的，之前存着的不能再补交。
      await store.remove('outbox', pending);
      return saved;
    } catch (error) {
      if (!(error instanceof Offline)) throw error;
      await store.put('outbox', args, pending);
      return '{"ok":true}';
    }
  },
  // 应用每次启动都会登记「本地漫画」这个来源，断网时登记不了也不影响使用。
  db_plugins_put_info_with_script: async (_, server) => (await write(server, [], null)) ?? 1,
};

/** 补交断网时的阅读记录；服务端的更新时，说明在别的设备上又看过，不覆盖。 */
async function submitOutbox() {
  const entries = await store.transact(['outbox'], 'readonly', async (outbox) => {
    const records = await store.ask(outbox.getAll());
    const keys = await store.ask(outbox.getAllKeys());
    return keys.map((key, index) => [key, records[index]]);
  });
  for (const [key, record] of entries) {
    const table = key.split(' ', 1)[0];
    if (table === 'plugin_config') {
      await askServer('db_plugin_config_save', record);
      await store.remove('outbox', key);
      continue;
    }
    const remote =
      table === 'histories' ? parse(await askServer('db_histories_get_by_key', { uniqueKey: record.uniqueKey })) : null;
    if (!remote || isBefore(remote.updatedAt, record.updatedAt)) {
      await askServer(`db_${table}_put`, { recordJson: JSON.stringify({ ...record, id: remote?.id ?? 0 }) });
    }
    await store.remove('outbox', key);
  }
}
