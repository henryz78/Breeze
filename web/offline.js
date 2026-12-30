// 备用的书架与阅读器：断网时原版界面打不开才用。只用浏览器里存的内容，不访问服务器。
// 地址 # 后面是正在看的章节的 Cache 名，为空时是书架。

import { listChapters, megabytes, pagePath, say } from '/offline_download.js';

const { COVER, removeComic } = globalThis.breezeStore;

const find = (id) => document.getElementById(id);
const comicKey = ({ source, comicId }) => JSON.stringify([source, comicId]);
const progressKey = (chapter) => `breeze-offline-progress:${comicKey(chapter)}`;

find('heading').textContent = say('离线书架', 'Offline shelf');
find('home').textContent = say('打开 Breeze', 'Open Breeze');
find('back').textContent = say('返回', 'Back');
find('next').textContent = say('下一章', 'Next chapter');
find('chapters').setAttribute('aria-label', say('章节', 'Chapter'));

/** 按漫画分组，每本的章节按顺序排好。 */
async function loadComics() {
  const comics = new Map();
  for (const chapter of await listChapters()) {
    const key = comicKey(chapter);
    comics.set(key, [...(comics.get(key) ?? []), chapter]);
  }
  for (const chapters of comics.values()) chapters.sort((a, b) => a.order - b.order);
  return comics;
}

/** 读到哪了；那一章已经删掉时从头开始。 */
function readProgress(chapters) {
  const saved = JSON.parse(localStorage.getItem(progressKey(chapters[0])) ?? 'null');
  const chapter = chapters.find(({ chapterId }) => chapterId === saved?.chapterId);
  return chapter ? { chapter, page: saved.page } : { chapter: chapters[0], page: 0 };
}

async function imageUrl(cacheName, path) {
  const response = await (await caches.open(cacheName)).match(path);
  return response ? URL.createObjectURL(await response.blob()) : null;
}

let coverUrls = [];

async function showShelf() {
  const comics = await loadComics();
  coverUrls.forEach((url) => URL.revokeObjectURL(url));
  coverUrls = [];
  const all = [...comics.values()];
  const bytes = all.flat().reduce((sum, chapter) => sum + chapter.bytes, 0);
  find('summary').textContent = all.length
    ? say(`${all.length} 本，共 ${megabytes(bytes)}`, `${all.length} comics, ${megabytes(bytes)}`)
    : say('还没有下载漫画。联网后在漫画详情页点下载。', 'Nothing here yet. Download from a comic page.');
  find('comics').replaceChildren(...(await Promise.all(all.map(comicTile))));
}

async function comicTile(chapters) {
  const { title } = chapters[0];
  const { chapter, page } = readProgress(chapters);
  const tile = document.createElement('li');
  const open = document.createElement('button');
  open.className = 'open';
  open.onclick = () => (location.hash = encodeURIComponent(chapter.cache));
  const cover = document.createElement('img');
  cover.className = 'cover';
  cover.alt = '';
  for (const { cache } of chapters) {
    const url = (await imageUrl(cache, COVER)) ?? (await imageUrl(cache, pagePath(0)));
    if (!url) continue;
    cover.src = url;
    coverUrls.push(url);
    break;
  }
  const name = document.createElement('span');
  name.className = 'title';
  name.textContent = title;
  const detail = document.createElement('span');
  detail.className = 'detail';
  detail.textContent = `${chapter.chapterTitle} ${page + 1}/${chapter.pages.length}`;
  open.append(cover, name, detail);

  const remove = document.createElement('button');
  remove.className = 'delete';
  const bytes = chapters.reduce((sum, { bytes }) => sum + bytes, 0);
  const size = say(`${chapters.length} 章 · ${megabytes(bytes)}`, `${chapters.length} ch. · ${megabytes(bytes)}`);
  remove.textContent = say(`删除（${size}）`, `Delete (${size})`);
  remove.onclick = async () => {
    if (!confirm(say(`从这台设备删除《${title}》？`, `Delete "${title}" from this device?`))) return;
    await removeComic(chapters[0].source, chapters[0].comicId);
    localStorage.removeItem(progressKey(chapters[0]));
    await showShelf();
  };
  tile.append(open, remove);
  return tile;
}

let observers = [];

function closeReader() {
  observers.forEach((observer) => observer.disconnect());
  observers = [];
  document.querySelectorAll('.page').forEach(unload);
  find('pages').replaceChildren();
}

async function showReader(chapters, chapter) {
  const progress = readProgress(chapters);
  const firstPage = progress.chapter === chapter ? Math.min(progress.page, chapter.pages.length - 1) : 0;

  find('chapters').replaceChildren(
    ...chapters.map(({ cache, chapterTitle }) => new Option(chapterTitle, cache, false, cache === chapter.cache)),
  );
  const next = chapters[chapters.indexOf(chapter) + 1];
  find('next').hidden = !next;
  find('next').onclick = () => openChapter(next.cache);

  const slots = chapter.pages.map((size, index) => {
    const slot = document.createElement('div');
    slot.className = 'page';
    slot.dataset.index = index;
    if (size) slot.style.aspectRatio = `${size[0]} / ${size[1]}`;
    return slot;
  });
  find('pages').replaceChildren(...slots);

  // 只留附近几屏的图片，长章节也不会占满内存。
  const loader = new IntersectionObserver(
    (entries) => entries.forEach(({ target, isIntersecting }) => (isIntersecting ? load(target, chapter) : unload(target))),
    { rootMargin: '200% 0px' },
  );
  // 屏幕中线所在的那一页就是正在看的。
  const tracker = new IntersectionObserver(
    (entries) => {
      const current = entries.find((entry) => entry.isIntersecting);
      if (!current) return;
      const index = Number(current.target.dataset.index);
      find('position').textContent = `${index + 1}/${slots.length}`;
      localStorage.setItem(progressKey(chapter), JSON.stringify({ chapterId: chapter.chapterId, page: index }));
    },
    { rootMargin: '-50% 0px' },
  );
  observers = [loader, tracker];
  scrollTo(0, 0);
  // 矮的页放在中线上方，否则一打开就算成下一页，每次重开都往后跳。
  const slot = slots[firstPage];
  if (firstPage > 0) scrollTo(0, slot.offsetTop - Math.max(0, innerHeight / 2 - slot.offsetHeight + 1));
  slots.forEach((slot) => observers.forEach((observer) => observer.observe(slot)));
}

async function load(slot, chapter) {
  if (slot.dataset.wanted) return;
  slot.dataset.wanted = '1';
  const index = Number(slot.dataset.index);
  const url = await imageUrl(chapter.cache, pagePath(index));
  if (!slot.dataset.wanted) {
    if (url) URL.revokeObjectURL(url);
    return;
  }
  if (!url) {
    slot.textContent = say('这一页不见了，请重新下载这一章', 'This page is missing; download the chapter again');
    return;
  }
  const image = new Image();
  image.alt = say(`第 ${index + 1} 页`, `Page ${index + 1}`);
  image.src = url;
  slot.replaceChildren(image);
}

function unload(slot) {
  delete slot.dataset.wanted;
  const image = slot.querySelector('img');
  if (!image) return;
  URL.revokeObjectURL(image.src);
  image.remove();
}

/** 换章不留历史，返回键直接回书架。 */
const openChapter = (cache) => location.replace(`#${encodeURIComponent(cache)}`);

find('back').onclick = () => (location.hash = '');
find('chapters').onchange = (event) => openChapter(event.target.value);
find('pages').onclick = () => (find('bar').hidden = !find('bar').hidden);

const openedName = () => decodeURIComponent(location.hash.slice(1));

async function route() {
  closeReader();
  const name = openedName();
  const all = name ? [...(await loadComics()).values()] : [];
  // 读取期间又点了别处：由后一次显示。
  if (name !== openedName()) return;
  const chapters = all.find((list) => list.some(({ cache }) => cache === name));
  find('shelf').hidden = Boolean(chapters);
  find('reader').hidden = !chapters;
  if (chapters) {
    find('bar').hidden = false;
    await showReader(chapters, chapters.find(({ cache }) => cache === name));
  } else {
    await showShelf();
  }
}

history.scrollRestoration = 'manual';
addEventListener('hashchange', route);
if (globalThis.caches) await route();
