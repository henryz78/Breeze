// 打开网页时先用存好的应用文件，启动数据一起先问。运行：node --test script/web/offline_sw.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import vm from 'node:vm';

const code = readFileSync(new URL('../../web/offline_sw.js', import.meta.url), 'utf8');

/** 已经存过一份应用、登录过的浏览器。 */
function loadWorker() {
  const asked = [];
  const records = new Map([['auth/status', '{"authenticated":true}']]);
  const listeners = {};
  class LocalRequest extends Request {
    constructor(url, options) {
      super(typeof url === 'string' ? new URL(url, 'http://x') : url, options);
    }
  }
  const context = {
    URL, Response, Request: LocalRequest, AbortSignal, console, Date, JSON, Map, Set,
    importScripts() {},
    addEventListener: (type, listener) => (listeners[type] = listener),
    location: { origin: 'http://x' },
    navigator: { language: 'zh' },
    caches: {
      keys: async () => ['breeze-app/1'],
      match: async (path) => (path === '/' || path === '/main.js' ? new Response(`saved ${path}`) : undefined),
    },
    breezeStore: {
      get: async (_, key) => records.get(key),
      put: async (_, value, key) => void records.set(key, value),
      transact: async () => [],
      parse: (text) => (typeof text === 'string' ? JSON.parse(text) : text),
    },
    fetch: async (request) => {
      const path = new URL(request.url).pathname;
      asked.push(path);
      return new Response(path.endsWith('auth/status') ? '{"authenticated":true}' : `"answer ${asked.length}"`);
    },
  };
  context.globalThis = context;
  vm.runInNewContext(code, context);
  const send = async (request) => {
    let answer;
    listeners.fetch({ request, clientId: 'page', resultingClientId: 'page', waitUntil() {}, respondWith: (value) => (answer = value) });
    return (await answer).text();
  };
  const open = (cache = 'default') =>
    send({ url: 'http://x/', method: 'GET', mode: 'navigate', cache, clone: () => null });
  const db = (name, args = {}) =>
    send(new LocalRequest(`/api/v1/db/${name}`, { method: 'POST', body: JSON.stringify({ handle: 0, args }) }));
  return { asked, send, open, db, file: (path) => send(new LocalRequest(path)) };
}

test('用存好的应用文件打开，不问服务器要文件', async () => {
  const worker = loadWorker();
  assert.equal(await worker.open(), 'saved /');
  assert.equal(await worker.file('/main.js'), 'saved /main.js');
  assert.deepEqual(worker.asked.filter((path) => !path.startsWith('/api/')), []);
});

test('主动刷新时要最新的', async () => {
  const worker = loadWorker();
  await worker.open('no-cache');
  assert.ok(worker.asked.includes('/'));
});

test('启动数据只问一次，改过设置后重新问', async () => {
  const worker = loadWorker();
  await worker.open();
  const first = await worker.db('db_user_settings_get');
  assert.equal(await worker.db('db_user_settings_get'), first);
  const count = () => worker.asked.filter((path) => path.endsWith('settings_get')).length;
  assert.equal(count(), 1);
  await worker.db('db_user_settings_put', { recordJson: '{}' });
  assert.notEqual(await worker.db('db_user_settings_get'), first);
  assert.equal(count(), 2);
});
