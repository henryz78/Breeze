// 断网或服务器连不上时，用离线书架代替打不开的网页；其余请求不经手。
// 离线书架的文件由 offline_download.js 在每次联网打开网页时存好。

addEventListener('install', () => skipWaiting());
addEventListener('activate', (event) => event.waitUntil(clients.claim()));

addEventListener('fetch', (event) => {
  const { request } = event;
  const { origin, pathname } = new URL(request.url);
  if (origin !== location.origin || pathname.startsWith('/api/')) return;
  const isShell = pathname.startsWith('/offline');
  if (!isShell && request.mode !== 'navigate') return;
  event.respondWith(load(request, isShell ? pathname : '/offline.html'));
});

async function load(request, fallback) {
  const response = await fetch(request).catch(() => null);
  // 5xx 来自反向代理：它还在，但后面的服务器没有响应。
  if (response && response.status < 500) return response;
  const stored = await caches.match(fallback, { cacheName: 'breeze-shell', ignoreVary: true });
  return stored ?? response ?? Response.error();
}
