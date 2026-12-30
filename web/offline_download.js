// 离线书架的下载部分：把漫画存进浏览器，断网时由 offline.html 阅读。
//
// 每章一个 Cache，名字是 breeze-offline/<来源>/<漫画>/<章节>/<下载时间>；
// 每页一条，全部存好后才写 INFO，没有 INFO 的就是没下完的。

const PREFIX = 'breeze-offline/';
const INFO = '/offline/info.json';
export const COVER = '/offline/cover';
export const pagePath = (index) => `/offline/${index}`;

const isChinese = /^zh/i.test(globalThis.navigator?.language ?? '');
export const say = (chinese, english) => (isChinese ? chinese : english);

export const megabytes = (bytes) => `${(bytes / 1024 / 1024).toFixed(1)} MB`;

/** 已经下完的章节。 */
export async function listChapters() {
  const names = (await caches.keys()).filter((name) => name.startsWith(PREFIX));
  const chapters = await Promise.all(
    names.map(async (cache) => {
      const info = await (await caches.open(cache)).match(INFO);
      return info && { ...(await info.json()), cache };
    }),
  );
  return chapters.filter(Boolean);
}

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
          throw new Error('connection closed');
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
    if (!part) throw new Error('connection closed');
    return part;
  };
  try {
    for (let name; (name = await readPart()); ) {
      const data = await readPart();
      if (!data) throw new Error('connection closed');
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

/** 下载一本漫画里选中的章节；中途失败时，已经下完的章节会留下。 */
async function save(request, signal, onProgress) {
  const comic = await (
    await call('/api/v1/downloads/device', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(request),
      signal,
    })
  ).json();
  const { body } = await call(`/api/v1/downloads/device/${comic.id}?format=frames`, { signal });

  let cover = null;
  let current = null;
  let bytes = 0;
  const begin = async (index) => {
    const { id, title, order } = comic.chapters[index];
    const key = PREFIX + [comic.source, comic.comicId, id].map(encodeURIComponent).join('/');
    const name = `${key}/${Date.now()}`;
    const info = {
      source: comic.source,
      comicId: comic.comicId,
      title: comic.title,
      chapterId: id,
      chapterTitle: title,
      order,
      bytes: 0,
      pages: [],
    };
    current = { index, key, name, info, cache: await caches.open(name) };
    if (cover) await current.cache.put(COVER, new Response(cover));
  };
  const finish = async () => {
    if (!current) return;
    const { key, name, info, cache } = current;
    await cache.put(INFO, new Response(JSON.stringify(info)));
    current = null;
    // 重新下载的章节：新的存好了再删旧的。
    const old = (await caches.keys()).filter((n) => n.startsWith(`${key}/`) && n !== name);
    await Promise.all(old.map((n) => caches.delete(n)));
  };

  let isComplete = false;
  try {
    for await (const { name, data } of readFrames(body)) {
      const [folder, file] = name.split('/');
      if (!file) {
        if (name.startsWith('cover.')) cover = toImage(name, data);
        // 排在所有图片后面；没有收到就是中途断了。
        if (name === 'comic_info.json') isComplete = true;
        continue;
      }
      // 多于一章时，目录名以从 1 开始的序号开头。
      const index = comic.chapters.length > 1 ? parseInt(folder, 10) - 1 : 0;
      if (current?.index !== index) {
        await finish();
        await begin(index);
      }
      const { info, cache } = current;
      const image = toImage(file, data);
      await cache.put(pagePath(info.pages.length), new Response(image));
      info.pages.push(await sizeOf(image));
      info.bytes += data.length;
      bytes += data.length;
      onProgress({ title: comic.title, chapter: info.chapterTitle, pages: info.pages.length, bytes });
    }
    if (!isComplete) throw new Error('connection closed');
    await finish();
  } finally {
    if (current) await caches.delete(current.name);
  }
  return comic.title;
}

/** 上次下到一半网页就关了的；同时只有一个下载，所以这时没有 INFO 的都可以删。 */
async function deleteUnfinished() {
  const finished = new Set((await listChapters()).map((chapter) => chapter.cache));
  const names = (await caches.keys()).filter((n) => n.startsWith(PREFIX) && !finished.has(n));
  await Promise.all(names.map((name) => caches.delete(name)));
}

let banner = null;

/** 页面顶部的提示条；`button` 是右侧的按钮或链接。 */
function show(text, button) {
  if (!banner) {
    banner = document.createElement('div');
    banner.setAttribute('role', 'status');
    banner.style.cssText =
      'position:fixed;z-index:2147483647;top:calc(env(safe-area-inset-top) + 12px);left:50%;' +
      'transform:translateX(-50%);box-sizing:border-box;width:max-content;max-width:calc(100vw - 24px);' +
      'display:flex;align-items:center;gap:12px;padding:6px 6px 6px 16px;border-radius:22px;' +
      'background:#1f2633;color:#fff;font:14px/1.4 system-ui,sans-serif;box-shadow:0 4px 16px #0005';
    const label = document.createElement('span');
    label.style.cssText = 'overflow:hidden;text-overflow:ellipsis;white-space:nowrap';
    banner.append(label);
    document.body.append(banner);
  }
  banner.firstChild.textContent = text;
  // 进度一直在变，按钮不换，免得正好点在换的瞬间。
  if (banner.lastChild !== button) {
    while (banner.childNodes.length > 1) banner.lastChild.remove();
    banner.append(button);
  }
}

function makeButton(tag, text) {
  const button = document.createElement(tag);
  button.textContent = text;
  button.style.cssText =
    'flex:none;border:0;border-radius:18px;padding:8px 14px;background:#fff2;color:#fff;' +
    'font:inherit;text-decoration:none;cursor:pointer';
  return button;
}

function showResult(text, button) {
  const close = makeButton('button', say('知道了', 'OK'));
  close.onclick = () => {
    banner?.remove();
    banner = null;
  };
  show(text, button ?? close);
}

let waiting = 0;
let queue = Promise.resolve();

async function run(request) {
  const controller = new AbortController();
  const cancel = makeButton('button', say('取消', 'Cancel'));
  cancel.onclick = () => controller.abort();
  const warn = (event) => event.preventDefault();
  addEventListener('beforeunload', warn);
  // 手机自动锁屏会中断下载。
  const screen = await navigator.wakeLock?.request('screen').catch(() => null);
  try {
    show(say('正在准备下载…', 'Preparing download…'), cancel);
    const title = await navigator.locks.request('breeze-offline', async () => {
      await deleteUnfinished();
      return save(request, controller.signal, ({ title, chapter, pages, bytes }) => {
        const more = waiting > 1 ? say(`，还有 ${waiting - 1} 本`, `, ${waiting - 1} more`) : '';
        const count = say(`第 ${pages} 页`, `page ${pages}`);
        show(`${count} · ${megabytes(bytes)}${more} · ${chapter || title}`, cancel);
      });
    });
    const open = makeButton('a', say('去看', 'Read'));
    open.href = '/offline.html';
    showResult(say(`已存到离线书架：${title}`, `Saved offline: ${title}`), open);
  } catch (error) {
    console.error('offline download failed', error);
    let reason = error.message;
    if (controller.signal.aborted) reason = say('已取消', 'cancelled');
    if (error.name === 'QuotaExceededError') {
      reason = say('浏览器的存储空间不够', 'not enough browser storage');
    }
    showResult(say(`下载没有完成：${reason}`, `Download not finished: ${reason}`));
  } finally {
    removeEventListener('beforeunload', warn);
    screen?.release().catch(() => {});
  }
}

// 用 http 访问时浏览器不提供这些接口，下载仍存成 ZIP。
if (globalThis.caches && globalThis.navigator?.serviceWorker && navigator.locks) {
  window.breezeOffline = {
    /** `request` 是 `POST /api/v1/downloads/device` 的请求体。 */
    download(request) {
      navigator.storage?.persist?.();
      waiting++;
      queue = queue.then(() => run(JSON.parse(request))).finally(() => waiting--);
    },
  };
  navigator.serviceWorker
    .register('/offline_sw.js')
    .catch((error) => console.warn('offline mode is unavailable', error));
  caches
    .open('breeze-shell')
    .then((cache) => cache.addAll(['/offline.html', '/offline.js', '/offline_download.js']))
    .catch(() => {}); // 离线时存不了，用之前存的。
}
