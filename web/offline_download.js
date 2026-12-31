// 「下载到本机」的下载部分，以及存好应用文件，供断网时打开。
//
// 图片存在 Cache Storage 里，每章一个 Cache，名字是
// breeze-offline/<来源>/<漫画>/<章节>/<下载时间>；每页一条，全部存好后才写 INFO，
// 没有 INFO 的就是没下完的。记录和下载任务见 offline_store.js。

import './offline_store.js';

const store = globalThis.breezeStore;
const { PREFIX, INFO, COVER, parse } = store;
const APP = 'breeze-app/';
export const pagePath = (index) => `/offline/${index}`;

const isChinese = /^zh/i.test(globalThis.navigator?.language ?? '');
export const say = (chinese, english) => (isChinese ? chinese : english);

export const megabytes = (bytes) => `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/** 已经下完的章节。 */
export async function listChapters() {
  const names = (await caches.keys()).filter((name) => name.startsWith(PREFIX));
  const chapters = await Promise.all(
    names.map(async (cache) => {
      const info = await caches.match(INFO, { cacheName: cache });
      return info && { ...(await info.json()), cache };
    }),
  );
  return chapters.filter(Boolean);
}

/** 在下载中途断开，不是服务端拒绝。 */
class Disconnected extends Error {}

/**
 * 逐个读出 `?format=frames` 里的文件：名字长度、名字、内容长度、内容，长度是大端 u32。
 */
export async function* readFrames(stream) {
  const reader = stream.getReader();
  let chunk = new Uint8Array();
  const read = async (length) => {
    const result = new Uint8Array(length);
    let filled = 0;
    while (filled < length) {
      if (chunk.length === 0) {
        const { done, value } = await reader.read();
        if (done) {
          if (filled === 0) return null;
          throw new Disconnected('connection closed');
        }
        chunk = value;
      }
      const part = chunk.subarray(0, length - filled);
      result.set(part, filled);
      filled += part.length;
      chunk = chunk.subarray(part.length);
    }
    return result;
  };
  const readPart = async () => {
    const header = await read(4);
    if (!header) return null;
    const length = new DataView(header.buffer).getUint32(0);
    const part = await read(length);
    if (!part) throw new Disconnected('connection closed');
    return part;
  };
  try {
    for (let name; (name = await readPart()); ) {
      const data = await readPart();
      if (!data) throw new Disconnected('connection closed');
      yield { name: new TextDecoder().decode(name), data };
    }
  } finally {
    reader.cancel().catch(() => {});
  }
}

async function call(path, options) {
  const response = await fetch(path, options);
  if (response.ok) return response;
  const body = await response.json().catch(() => null);
  throw new Error(body?.error?.message ?? `HTTP ${response.status}`);
}

function toImage(name, data) {
  const extension = name.split('.').pop();
  const type = `image/${extension === 'jpg' ? 'jpeg' : extension}`;
  return new Blob([data], { type });
}

/** 宽高用来在图片载入前留好位置；认不出的格式不影响下载。 */
async function sizeOf(image) {
  try {
    const bitmap = await createImageBitmap(image);
    const size = [bitmap.width, bitmap.height];
    bitmap.close();
    return size;
  } catch {
    return null;
  }
}

/** 下载一章，存好后记进资料库。返回漫画的 uniqueKey。 */
async function saveChapter(task, signal, onProgress) {
  const chapterId = task.chapterRef.logicalKey || task.chapterRef.chapterId || task.chapterRef.requestId;
  const response = await call('/api/v1/downloads/device', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ source: task.from, comicId: task.comicId, chapters: [chapterId] }),
    signal,
  });
  const { id, source, comicId, title, chapters } = await response.json();
  const { body } = await call(`/api/v1/downloads/device/${id}?format=frames`, { signal });

  const [{ title: chapterTitle, order }] = chapters;
  const key = PREFIX + [source, comicId, chapters[0].id].map(encodeURIComponent).join('/');
  const name = `${key}/${Date.now()}`;
  const info = { source, comicId, title, chapterId: chapters[0].id, chapterTitle, order, bytes: 0, pages: [] };
  const files = [];
  let detail = null;
  let total = 0;
  try {
    const cache = await caches.open(name);
    for await (const { name: file, data } of readFrames(body)) {
      if (file === 'pages.json') total = parse(new TextDecoder().decode(data)).count;
      // 排在所有图片后面；没有收到就是中途断了。
      if (file === 'comic_info.json') detail = parse(new TextDecoder().decode(data));
      if (file.startsWith('cover.')) await cache.put(COVER, new Response(toImage(file, data)));
      if (!file.includes('/')) continue;
      const image = toImage(file, data);
      const page = { file: file.split('/').pop(), url: pagePath(info.pages.length), size: await sizeOf(image) };
      await cache.put(page.url, new Response(image));
      files.push(page);
      info.pages.push(page.size);
      info.bytes += data.length;
      onProgress(info.pages.length, total);
    }
    if (!detail) throw new Disconnected('connection closed');
    const [chapter] = detail.extern.downloadChapters;
    // 图源缺图的页会跳过，所以按文件名里的页码对应。
    const pages = files.map((page) => ({ ...page, path: chapter.images[parseInt(page.file, 10) - 1].path }));
    await cache.put(INFO, new Response(JSON.stringify(info)));
    await store.addChapter({ source, comicId, detail, chapter, cache: name, pages });
  } catch (error) {
    await caches.delete(name);
    throw error;
  }
  // 重新下载的章节：新的存好了再删旧的。
  const old = (await caches.keys()).filter((other) => other.startsWith(`${key}/`) && other !== name);
  await Promise.all(old.map((other) => caches.delete(other)));
  await store.addToShelf(store.keyOf(source, comicId));
}

/** 第一版下载的章节没有记录，补上；上次下到一半网页就关了的，删掉。 */
async function tidy() {
  const chapters = await listChapters();
  const finished = new Set(chapters.map(({ cache }) => cache));
  const names = (await caches.keys()).filter((name) => name.startsWith(PREFIX) && !finished.has(name));
  await Promise.all(names.map((name) => caches.delete(name)));
  for (const info of chapters) {
    const { source, comicId, cache } = info;
    const known = await store.transact(['pages'], 'readonly', (pages) => store.ask(pages.index('cache').count(cache)));
    if (known) continue;
    const { detail, chapter, pages } = describeOld(info);
    const existing = parse((await store.get('payloads', store.keyOf(source, comicId)))?.detailJson);
    await store.addChapter({ source, comicId, detail: existing ?? detail, chapter, cache, pages });
    await store.addToShelf(store.keyOf(source, comicId));
  }
}

function describeOld({ comicId, title, chapterId, chapterTitle, order, pages }) {
  const image = (path) => ({ id: path, name: path, path, url: path, extern: {} });
  const paths = pages.map((_, index) => `offline/${index + 1}`);
  const nobody = { id: '', name: '', avatar: image(''), onTap: {}, extern: {} };
  return {
    detail: {
      comicInfo: {
        id: comicId, title, titleMeta: [], creator: nobody, description: '',
        cover: image('offline/cover'), metadata: [], extern: {},
      },
      extern: {},
    },
    chapter: {
      id: chapterId, name: chapterTitle, order, logicalKey: chapterId, taskChapterId: chapterId,
      storageChapterId: chapterId, groupTitle: '', images: paths.map(image),
    },
    pages: paths.map((path, index) => ({ path, url: pagePath(index), size: pages[index] })),
  };
}

// ---------------- 下载队列 ----------------

const texts = {
  waiting: say('等待中', 'Waiting'),
  started: say('开始下载...', 'Start downloading...'),
  progress: (percent) => say(`当前章节下载进度: ${percent}%`, `Current chapter download progress: ${percent}%`),
  completed: say('下载完成', 'Download complete'),
  failed: say('下载失败', 'Download failed'),
  cancelling: say('取消中...', 'Cancelling...'),
};

const isWaiting = (task) => !task.isCompleted && parse(task.dbTaskInfoStr)?.stateCode !== 'failed';

const nextTask = async () => (await store.all('tasks')).filter(isWaiting).sort((a, b) => a.id - b.id)[0];

/** 更新任务；已经被取消（删除）时返回 false，不会重新写回去。 */
async function updateTask(id, row, info) {
  const isUpdated = await store.transact(['tasks'], 'readwrite', async (tasks) => {
    const task = await store.ask(tasks.get(id));
    if (!task) return false;
    tasks.put({ ...task, ...row, dbTaskInfoStr: JSON.stringify({ ...parse(task.dbTaskInfoStr), ...info }) });
    return true;
  });
  if (isUpdated) store.announce('tasks');
  return isUpdated;
}

let current = null;

async function run({ id, dbTaskInfoStr }) {
  const task = parse(dbTaskInfoStr);
  const controller = new AbortController();
  current = { id, controller };
  // 与服务端的 `download.chapter` 事件相同，由原来的下载管理器显示提示。
  const report = (state, message, percent = null, error = '') =>
    store.emit('download.chapter', {
      taskId: id,
      source: task.from,
      comicId: task.comicId,
      name: [task.comicName, task.chapterRef.title.trim()].filter(Boolean).join(' '),
      state,
      message,
      percent,
      error,
    });
  const running = { isDownloading: true, status: texts.started };
  if (!(await updateTask(id, running, { stateCode: 'running', attempt: task.attempt + 1 }))) return true;
  report('running', texts.started);
  let savedAt = 0;
  try {
    await saveChapter(task, controller.signal, (done, total) => {
      const percent = total ? Math.floor((done * 100) / total) : null;
      const message = percent === null ? texts.started : texts.progress(percent);
      if (Date.now() - savedAt < 700) return;
      savedAt = Date.now();
      report('running', message, percent);
      updateTask(id, { status: message }, { completedImages: done, totalImages: total }).catch(() => {});
    });
    if (await keepsHistory()) {
      const done = { isCompleted: true, isDownloading: false, status: texts.completed };
      await updateTask(id, done, { stateCode: 'completed', lastErrorMessage: '' });
    } else {
      await store.remove('tasks', id);
      store.announce('tasks');
    }
    report('completed', texts.completed, 100);
    return true;
  } catch (error) {
    if (controller.signal.aborted) {
      report('cancelled', texts.cancelling);
      return true;
    }
    console.error('download failed', error);
    // fetch 断线时抛 TypeError。网络断了不算失败：留在队列里，连上后继续；手机锁屏也会断，再试一次。
    const isCut = error instanceof Disconnected || error instanceof TypeError;
    if (isCut && (task.attempt < 1 || !(await isOnline()))) {
      await updateTask(id, { isDownloading: false, status: texts.waiting }, { stateCode: 'queued' });
      return false;
    }
    let reason = error.message;
    if (isCut) reason = say('下载中断了，请重试', 'the download was interrupted');
    if (error.name === 'QuotaExceededError') reason = say('浏览器的存储空间不够', 'not enough browser storage');
    const failed = { isDownloading: false, status: texts.failed };
    if (await updateTask(id, failed, { stateCode: 'failed', phaseCode: 'retryWaiting', lastErrorMessage: reason })) {
      report('failed', texts.failed, null, reason);
    }
    return true;
  } finally {
    current = null;
  }
}

const isOnline = () => fetch('/api/v1/health', { cache: 'no-store' }).then((response) => response.ok, () => false);

async function keepsHistory() {
  const settings = parse(await store.get('seen', 'db_user_settings_get {}'));
  return parse(settings?.globalSettingData)?.keepDownloadHistory !== false;
}

let isWorking = false;
let isAskedAgain = false;

/** 依次下载排队的章节；多个标签页时只有一个在下载。 */
async function work() {
  isAskedAgain = true;
  if (isWorking) return;
  isWorking = true;
  try {
    while (isAskedAgain) {
      isAskedAgain = false;
      if (!(await nextTask())) continue;
      if (await navigator.locks.request('breeze-offline', drain)) continue;
      while (!(await isOnline())) await sleep(15000);
      isAskedAgain = true;
    }
  } finally {
    isWorking = false;
  }
}

/** 返回 false 表示连不上服务器，要等连上再继续。 */
async function drain() {
  let task = await nextTask();
  if (!task) return true;
  navigator.storage?.persist?.();
  const warn = (event) => event.preventDefault();
  addEventListener('beforeunload', warn);
  // 手机自动锁屏会中断下载。
  const screen = await navigator.wakeLock?.request('screen').catch(() => null);
  try {
    for (; task; task = await nextTask()) if (!(await run(task))) return false;
    return true;
  } finally {
    removeEventListener('beforeunload', warn);
    screen?.release().catch(() => {});
  }
}

async function cancelRemoved() {
  const { id, controller } = current ?? {};
  if (id && !(await store.get('tasks', id))) controller.abort();
}

// ---------------- 导出 ZIP ----------------

const CRC_TABLE = Uint32Array.from({ length: 256 }, (_, value) => {
  for (let bit = 0; bit < 8; bit++) value = value & 1 ? (value >>> 1) ^ 0xedb88320 : value >>> 1;
  return value;
});

function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) crc = (crc >>> 8) ^ CRC_TABLE[(crc ^ byte) & 0xff];
  return ~crc >>> 0;
}

/** 打包成不压缩的 ZIP（图片本来就压缩过）。内容仍在浏览器的存储里，不会全部读进内存。 */
export async function makeZip(files) {
  const parts = [];
  const directory = [];
  let offset = 0;
  for (const { name, blob } of files) {
    const path = new TextEncoder().encode(name);
    const header = new DataView(new ArrayBuffer(26));
    header.setUint16(0, 20, true); // 需要的版本 2.0
    header.setUint16(2, 0x0800, true); // 文件名是 UTF-8
    header.setUint32(6, 0x00210000, true); // 时间：1980-01-01
    header.setUint32(10, crc32(new Uint8Array(await blob.arrayBuffer())), true);
    header.setUint32(14, blob.size, true);
    header.setUint32(18, blob.size, true);
    header.setUint16(22, path.length, true);
    const position = new DataView(new ArrayBuffer(14));
    position.setUint32(10, offset, true);
    parts.push('PK\x03\x04', header, path, blob);
    directory.push('PK\x01\x02', Uint8Array.of(20, 0), header, position, path);
    offset += 30 + path.length + blob.size;
  }
  const size = new Blob(directory).size;
  // shortcut: 普通 ZIP 最多 4 GB、65535 个文件，单本漫画超过时再支持 ZIP64。
  if (offset + size > 0xffffffff || files.length > 0xffff) throw new Error('too large for a ZIP file');
  const end = new DataView(new ArrayBuffer(18));
  end.setUint16(4, files.length, true);
  end.setUint16(6, files.length, true);
  end.setUint32(8, size, true);
  end.setUint32(12, offset, true);
  return new Blob([...parts, ...directory, 'PK\x05\x06', end], { type: 'application/zip' });
}

export const safeName = (name, fallback) =>
  name.replace(/[<>:"|?*\\/\u0000-\u001f]/g, '_').replace(/^[. ]+|[. ]+$/g, '').slice(0, 80) || fallback;

/** 与服务端「导出漫画」同格式，可以再导入 App。没有下载在本机时返回 false。 */
async function exportComic(source, comicId) {
  const key = store.keyOf(source, comicId);
  const [comic, payload] = [await store.get('comics', key), await store.get('payloads', key)];
  if (!comic) return false;
  const files = [];
  const cover = await store.readCover(source, comicId);
  if (cover) files.push({ name: `cover.${cover.headers.get('content-type')?.split('/')[1] ?? 'png'}`, blob: await cover.blob() });

  const detail = parse(payload.detailJson);
  const chapters = parse(payload.chapters);
  const processed = [];
  for (const [index, chapter] of chapters.entries()) {
    const title = safeName(chapter.name, 'chapter');
    const folder = chapters.length > 1 ? `${index + 1}.${title}` : title;
    const images = [];
    for (const [number, image] of chapter.images.entries()) {
      const page = await store.findPage(source, comicId, [store.storageId(chapter)], image.path);
      const response = page && (await store.readImage(page));
      const blob = await response?.blob();
      const digits = String(chapter.images.length).length;
      const name = `${String(number + 1).padStart(digits, '0')}.${blob?.type.split('/')[1].replace('jpeg', 'jpg') ?? 'webp'}`;
      if (blob) files.push({ name: `${folder}/${name}`, blob });
      // 缺图的页也保留条目：导入时按位置对应。
      images.push({ ...image, name, path: name });
    }
    processed.push({ ...chapter, name: folder, order: index + 1, images });
  }
  const extern = { ...detail.extern, version: 'v2', source };
  const eps = detail.eps.map((ep, index) => ({ ...ep, name: processed[index].name, order: index + 1 }));
  const infos = {
    'comic_info.json': { ...detail, extern: { ...extern, downloadChapters: chapters } },
    'processed_comic_info.json': { ...detail, eps, extern: { ...extern, downloadChapters: processed } },
  };
  for (const [name, info] of Object.entries(infos)) files.push({ name, blob: new Blob([JSON.stringify(info)]) });

  const link = document.createElement('a');
  link.href = URL.createObjectURL(await makeZip(files));
  link.download = `${safeName(comic.title, comicId)}.zip`;
  link.click();
  // 立即释放会让部分浏览器拿不到内容。
  setTimeout(() => URL.revokeObjectURL(link.href), 60000);
  return true;
}

// ---------------- 应用文件 ----------------

const isAppUp = () => Boolean(document.querySelector('flutter-view'));

/** 存下这次启动用到的全部文件。整套存好后才换掉旧的，断网时不会混用两个版本。 */
async function saveApp() {
  // no-cache：不要 Service Worker 用存好的那份回答。
  const latest = (path) => fetch(path, { cache: 'no-cache' });
  const home = await latest('/');
  if (!home.ok) return;
  const name = APP + home.headers.get('last-modified');
  const names = (await caches.keys()).filter((other) => other.startsWith(APP));
  if (names.at(-1) === name && (await caches.match('/', { cacheName: name }))) return;
  const paths = performance
    .getEntriesByType('resource')
    .map((entry) => new URL(entry.name))
    .filter((url) => url.origin === location.origin && !url.pathname.startsWith('/api/'))
    .map((url) => url.pathname);
  // 服务器退回旧版本时也要重新存，让它排到最后：最后的才是最新的。
  await caches.delete(name);
  const cache = await caches.open(name);
  for (const path of new Set([...paths, '/assets/AssetManifest.bin.json', '/manifest.json'])) {
    const response = await latest(path);
    if (response.ok) await cache.put(path, response);
  }
  // 首页最后存，有它就说明整套都在。
  await cache.put('/', home);
  // 上一份还有页面在用。
  const old = names.filter((other) => other !== name).slice(0, -1);
  await Promise.all(old.map((other) => caches.delete(other)));
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Service Worker 接管这个页面；强制刷新后不会自动接管，要请求一次。 */
async function takeControl() {
  await navigator.serviceWorker.register('/offline_sw.js');
  const { active } = await navigator.serviceWorker.ready;
  if (navigator.serviceWorker.controller) return;
  const controlled = new Promise((resolve) =>
    navigator.serviceWorker.addEventListener('controllerchange', resolve, { once: true }),
  );
  active.postMessage('claim');
  await controlled;
  // 接管之前读到的数据里没有本机的，让界面重新读一次。
  store.announce('comics', 'links', 'tasks');
}

/** 第一次打开时，启动用到的数据是在接管之前读的，补读一次让 Service Worker 记下。 */
async function warmUp() {
  await fetch('/api/v1/auth/status');
  for (const name of ['db_user_settings_get', 'db_plugins_list_infos']) {
    if ((await store.get('seen', `${name} {}`)) !== undefined) continue;
    await fetch(`/api/v1/db/${name}`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: '{"handle":0,"args":{}}',
    });
  }
}

async function start() {
  // 默认只记 250 条，图片多时会把应用文件挤掉。
  performance.setResourceTimingBufferSize(2000);
  await takeControl();
  await navigator.locks.request('breeze-offline', tidy);
  work();

  for (let waited = 0; !isAppUp(); waited++) {
    await sleep(1000);
    // 存好的应用文件坏了时，至少还能看下载的漫画。
    if (waited === 25 && !(await isOnline())) location.replace('/offline.html');
  }
  if (!(await isOnline())) return;
  await warmUp();
  const shell = await caches.open('breeze-shell');
  await shell.addAll(['/offline.html', '/offline.js', '/offline_download.js', '/offline_store.js']);
  // 等首屏的字体等也载入。
  await sleep(5000);
  await saveApp();
}

// 用 http 访问时浏览器不提供这些接口，下载仍存成 ZIP。offline.html 也会载入本文件，它不需要这些。
const isSupported = globalThis.caches && globalThis.indexedDB && globalThis.navigator?.serviceWorker && navigator.locks;
if (isSupported && !location.pathname.startsWith('/offline')) {
  let send = null;
  store.listen((event, isOwn) => {
    send?.(JSON.stringify(event));
    if (!isOwn && event.kind === 'db.change' && event.data.tables.includes('DownloadTask')) {
      cancelRemoved();
      work();
    }
  });
  window.breezeOffline = {
    /** 下载能不能交给本机：Service Worker 还没接管时，任务会写进服务端。 */
    get isReady() {
      return Boolean(navigator.serviceWorker.controller);
    },
    /** 本机资料库的变化与下载进度，格式与服务端的 WebSocket 事件相同。 */
    listen: (callback) => (send = callback),
    exportComic,
  };
  start().catch((error) => console.warn('offline mode is unavailable', error));
}
