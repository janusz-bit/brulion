// The service worker of Atrament's sites (docs/ATRAMENT.md "M4, the browser"): a repeat visit starts
// from the cache with nothing downloaded; each file is fetched again in the background and replaces
// the cached copy, so a new build shows from the visit after the one that found it (stale while
// revalidate). Its own scope only; nothing but GET. The gallery's by default; another site names
// its cache and files in the worker's URL: `sw.js?cache=<name>&files=a,b,c`.
const params = new URL(self.location.href).searchParams;
const CACHE = params.get('cache') || 'atrament-gallery';

// The page's files, cached at once (the first visit fetched them before this worker ran).
const FILES = params.get('files') ? params.get('files').split(',')
  : ['./', 'atrament-gallery-web.js', 'atrament-gallery-web.wasm', 'atrament-gallery-web.data'];

self.addEventListener('install', (e) => {
  self.skipWaiting();
  e.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES)));
});
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

self.addEventListener('fetch', (e) => {
  const request = e.request;
  if (request.method !== 'GET' || new URL(request.url).origin !== self.location.origin)
    return;
  e.respondWith(caches.open(CACHE).then(async (cache) => {
    const cached = await cache.match(request, { ignoreSearch: true });
    const fresh = fetch(request).then((response) => {
      if (response.ok)
        cache.put(request, response.clone());
      return response;
    });
    if (cached) {
      e.waitUntil(fresh.catch(() => {}));
      return cached;
    }
    return fresh;
  }));
});
