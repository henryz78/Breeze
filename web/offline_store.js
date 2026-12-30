// 「下载到本机」的漫画在浏览器里的资料库，网页与 Service Worker 共用，都用普通脚本的方式载入。
//
// 图片在 Cache Storage 里（见 offline_download.js），这里是与服务端数据库同格式的记录：
//   comics    下载记录（不含下面两个大字段），键是 uniqueKey
//   payloads  { chapters, detailJson }，键是 uniqueKey
//   pages     图片所在的 Cache，键是 [来源, 漫画, 章节目录, 图片路径]
//   links     书架链接        tasks  下载任务
//   seen      最近一次读到的服务端数据，断网时用它回答
//   outbox    断网时的阅读记录，连上后补交给服务端

(() => {
  const PREFIX = 'breeze-offline/';
  const INFO = '/offline/info.json';
  const COVER = '/offline/cover';
  const TABLES = {
    comics: 'UnifiedComicDownload',
    links: 'ComicLink',
    tasks: 'DownloadTask',
  };

  let opened = null;
  function open() {
    opened ??= new Promise((resolve, reject) => {
      const request = indexedDB.open('breeze-offline', 1);
      request.onupgradeneeded = () => {
        const db = request.result;
        for (const name of ['comics', 'links']) db.createObjectStore(name, { keyPath: 'uniqueKey' });
        db.createObjectStore('tasks', { keyPath: 'id' });
        for (const name of ['payloads', 'seen', 'outbox']) db.createObjectStore(name);
        db.createObjectStore('pages').createIndex('cache', 'cache');
      };
      request.onsuccess = () => {
        // 别的标签页要删除或升级时让开，下次用到再打开。
        request.result.onversionchange = () => {
          request.result.close();
          opened = null;
        };
        resolve(request.result);
      };
      request.onerror = () => {
        opened = null;
        reject(request.error);
      };
    });
    return opened;
  }

  const ask = (request) =>
    new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });

  /** 在一个事务里执行 `work`，提交后才返回；`work` 里只能等待 `ask`。 */
  async function transact(names, mode, work) {
    const transaction = (await open()).transaction(names, mode);
    const finished = new Promise((resolve, reject) => {
      transaction.oncomplete = resolve;
      transaction.onabort = () => reject(transaction.error);
    });
    finished.catch(() => {});
    let result;
    try {
      result = await work(...names.map((name) => transaction.objectStore(name)));
    } catch (error) {
      try {
        transaction.abort();
      } catch {} // 已经结束。
      throw error;
    }
    await finished;
    return result;
  }

  const get = (name, key) => transact([name], 'readonly', (store) => ask(store.get(key)));
  const all = (name) => transact([name], 'readonly', (store) => ask(store.getAll()));
  const put = (name, value, key) =>
    transact([name], 'readwrite', (store) => ask(store.put(value, key)));
  const remove = (name, key) => transact([name], 'readwrite', (store) => ask(store.delete(key)));

  /** 服务端的 id 从 1 递增，本机的用时间戳，两边不会相同。 */
  let lastId = 0;
  const newId = () => (lastId = Math.max(lastId + 1, Date.now() * 1000));

  const keyOf = (source, comicId) => `${source}:${comicId}`;
  const parse = (text) => (text ? JSON.parse(text) : null);

  // ---------------- 下载记录 ----------------

  const chapterKey = (chapter) => chapter.logicalKey || chapter.taskChapterId || chapter.id;
  const storageId = (chapter) => chapter.storageChapterId || chapter.id;

  /** 合并两份章节：同一章用 `added` 的，再按序号排好。 */
  function joinChapters(chapters, added) {
    const keys = new Set(added.map(chapterKey));
    return [...chapters.filter((chapter) => !keys.has(chapterKey(chapter))), ...added].sort(
      (a, b) => (a.order ?? 1) - (b.order ?? 1),
    );
  }

  /** 两个大字段都带着章节，要一起改。与服务端 `write_chapters` 一致。 */
  function payloadOf(detail, chapters) {
    const eps = chapters.map((chapter) => ({
      id: chapterKey(chapter),
      name: chapter.name,
      order: chapter.order ?? 1,
      requestId: chapter.taskChapterId ?? '',
      storageChapterId: storageId(chapter),
      logicalKey: chapterKey(chapter),
      groupTitle: chapter.groupTitle ?? '',
      extern: {},
    }));
    return {
      chapters: JSON.stringify(chapters),
      detailJson: JSON.stringify({
        ...detail,
        eps,
        extern: { ...detail.extern, downloadChapters: chapters },
      }),
    };
  }

  /** 由下载包里的 `comic_info.json` 生成下载记录。与服务端 `build_record` 一致。 */
  function buildRecord({ source, comicId, detail, chapters }, old, now = new Date().toISOString()) {
    const info = detail.comicInfo;
    const record = {
      id: old?.id ?? newId(),
      uniqueKey: keyOf(source, comicId),
      source,
      comicId,
      // 用户改过的标题和封面优先。
      title: old?.titleOverride || info.title,
      description: info.description ?? '',
      storageRoot: '',
      createdAt: old?.createdAt ?? now,
      updatedAt: now,
      downloadedAt: now,
      deleted: false,
      schemaVersion: 2,
      totalViews: detail.totalViews ?? 0,
      totalLikes: detail.totalLikes ?? 0,
      totalComments: detail.totalComments ?? 0,
      isFavourite: detail.isFavourite ?? false,
      isLiked: detail.isLiked ?? false,
      allowComment: detail.allowComments ?? false,
      allowLike: detail.allowLike ?? false,
      allowFavorite: detail.allowCollected ?? false,
      allowDownload: detail.allowDownload ?? true,
      cover: old?.coverOverride || JSON.stringify(info.cover ?? {}),
      creator: JSON.stringify(info.creator ?? {}),
      titleMeta: JSON.stringify(info.titleMeta ?? []),
      metadata: JSON.stringify(info.metadata ?? []),
      titleOverride: old?.titleOverride ?? null,
      coverOverride: old?.coverOverride ?? null,
    };
    return { record, payload: payloadOf({ ...detail, recommend: [] }, chapters) };
  }

  /**
   * 记下刚存好的一章。`pages` 是每张图的 { path, file, url, size }，`url` 是它在 `cache` 里的地址。
   */
  async function addChapter({ source, comicId, detail, chapter, cache, pages }) {
    const key = keyOf(source, comicId);
    await transact(['comics', 'payloads', 'pages'], 'readwrite', async (comics, payloads, files) => {
      const old = await ask(comics.get(key));
      const before = parse((await ask(payloads.get(key)))?.chapters) ?? [];
      const chapters = joinChapters(before, [chapter]);
      const { record, payload } = buildRecord({ source, comicId, detail, chapters }, old);
      comics.put(record);
      payloads.put(payload, key);
      for (const { path, ...page } of pages) {
        files.put({ ...page, cache }, [source, comicId, storageId(chapter), path]);
      }
    });
    announce('comics');
  }

  /** 漫画的全部图片缓存，新下载的在后。 */
  async function cachesOf(source, comicId, chapterId) {
    const parts = [source, comicId, ...(chapterId === undefined ? [] : [chapterId])];
    const prefix = `${PREFIX}${parts.map(encodeURIComponent).join('/')}/`;
    return (await caches.keys()).filter((name) => name.startsWith(prefix));
  }

  async function deleteCaches(names) {
    await transact(['pages'], 'readwrite', async (pages) => {
      for (const name of names) {
        for (const key of await ask(pages.index('cache').getAllKeys(name))) pages.delete(key);
      }
    });
    await Promise.all(names.map((name) => caches.delete(name)));
  }

  /** 删除一章；是最后一章时连同漫画一起删除。没有这一章时返回 false。 */
  async function removeChapter(source, comicId, id) {
    const key = keyOf(source, comicId);
    const chapters = parse((await get('payloads', key))?.chapters) ?? [];
    const matches = (chapter) => [chapterKey(chapter), chapter.taskChapterId].includes(id);
    const removed = chapters.find(matches);
    if (!removed) return false;
    if (chapters.length === 1) return removeComic(source, comicId);
    await transact(['comics', 'payloads'], 'readwrite', async (comics, payloads) => {
      const payload = await ask(payloads.get(key));
      const rest = parse(payload.chapters).filter((chapter) => !matches(chapter));
      payloads.put(payloadOf(parse(payload.detailJson), rest), key);
      const record = await ask(comics.get(key));
      comics.put({ ...record, updatedAt: new Date().toISOString() });
    });
    await deleteCaches(await cachesOf(source, comicId, chapterKey(removed)));
    announce('comics');
    return true;
  }

  /** 删除整本：记录、书架链接、没下完的任务和图片。没有这本时返回 false。 */
  async function removeComic(source, comicId) {
    const key = keyOf(source, comicId);
    const found = await transact(
      ['comics', 'payloads', 'links', 'tasks'],
      'readwrite',
      async (comics, payloads, links, tasks) => {
        const record = await ask(comics.get(key));
        comics.delete(key);
        payloads.delete(key);
        for (const link of await ask(links.getAll())) {
          if (link.comicUniqueKey === key) links.delete(link.uniqueKey);
        }
        for (const task of await ask(tasks.getAll())) {
          const info = parse(task.dbTaskInfoStr);
          if (!task.isCompleted && info?.from === source && info.comicId === comicId) tasks.delete(task.id);
        }
        return Boolean(record);
      },
    );
    await deleteCaches(await cachesOf(source, comicId));
    announce('comics', 'links', 'tasks');
    return found;
  }

  /** 图片在哪个 Cache 的哪个地址；没有下载时为 undefined。 */
  async function findPage(source, comicId, chapterIds, path) {
    for (const chapter of new Set(chapterIds)) {
      const page = chapter && (await get('pages', [source, comicId, chapter, path]));
      if (page) return page;
    }
  }

  async function readImage({ cache, url }) {
    // 用 caches.match 而不是 caches.open：后者会把已经删掉的 Cache 重新建出来。
    return caches.match(url, { cacheName: cache });
  }

  async function readCover(source, comicId) {
    for (const cache of await cachesOf(source, comicId)) {
      const cover = await readImage({ cache, url: COVER });
      if (cover) return cover;
    }
  }

  /** 放到书架根目录；已经在书架上时不动。 */
  async function addToShelf(key) {
    await transact(['links'], 'readwrite', async (links) => {
      if ((await ask(links.getAll())).some((link) => link.comicUniqueKey === key)) return;
      const now = Date.now();
      links.put({
        id: newId(),
        uniqueKey: `${key}||download`,
        comicUniqueKey: key,
        folderSyncId: null,
        typeData: 'download',
        versionVectorJson: '{}',
        deletedAt: null,
        createdAt: now,
        updatedAt: now,
      });
    });
    announce('links');
  }

  // ---------------- 通知 ----------------

  const channel = globalThis.BroadcastChannel && new BroadcastChannel('breeze-offline');
  let listener = null;
  if (channel) channel.onmessage = ({ data }) => listener?.(data, false);
  // 测试在 Node 里运行，不能让它等着频道关闭。
  channel?.unref?.();

  /** 与服务端 WebSocket 同格式的事件，发给所有标签页。 */
  function emit(kind, data) {
    const event = { kind, at: Date.now(), data };
    channel?.postMessage(event);
    listener?.(event, true);
  }

  /** 这些表有变化。 */
  const announce = (...names) => emit('db.change', { tables: names.map((name) => TABLES[name]) });

  globalThis.breezeStore = {
    PREFIX,
    INFO,
    COVER,
    addChapter,
    addToShelf,
    all,
    announce,
    ask,
    buildRecord,
    chapterKey,
    emit,
    findPage,
    get,
    joinChapters,
    keyOf,
    listen: (callback) => (listener = callback),
    newId,
    parse,
    payloadOf,
    put,
    readCover,
    readImage,
    remove,
    removeChapter,
    removeComic,
    storageId,
    transact,
  };
})();
