/* SPDX-License-Identifier: AGPL-3.0-or-later */
/* Brulion offline-first PWA Service Worker (versioned WASM & hashed assets cache-first, network-first navigation). */

const CACHE_VERSION = 'brulion-pwa-v0.48.0';
const WASM_BUILD_ID = '';
const APP_ASSETS_PRECACHE = [];
const CORE_PRECACHE = [
  './',
  './index.html',
  './manifest.webmanifest',
  './icons/icon-192.png',
  './icons/icon-512.png',
];
const WASM_QUERY = WASM_BUILD_ID ? `?v=${encodeURIComponent(WASM_BUILD_ID)}` : '';
const OPTIONAL_WASM_PRECACHE = [
  `./wasm/brulion_wasm.js${WASM_QUERY}`,
  `./wasm/brulion_wasm_bg.wasm${WASM_QUERY}`,
];

function isCacheableResponse(res) {
  return Boolean(res && res.ok && (res.type === 'basic' || res.type === 'cors'));
}

async function matchCached(requestOrUrl) {
  const ownCache = await caches.open(CACHE_VERSION);
  const ownHit = await ownCache.match(requestOrUrl);
  if (ownHit) {
    return ownHit;
  }
  return caches.match(requestOrUrl);
}

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(CACHE_VERSION).then(async (cache) => {
      await Promise.allSettled(
        [...CORE_PRECACHE, ...APP_ASSETS_PRECACHE, ...OPTIONAL_WASM_PRECACHE].map((url) =>
          cache.add(new Request(url, { cache: 'reload' })),
        ),
      );
    }),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const keys = await caches.keys();
      await Promise.all(
        keys
          .filter((key) => key.startsWith('brulion-pwa-') && key !== CACHE_VERSION)
          .map((key) => caches.delete(key)),
      );
      await self.clients.claim();
    })(),
  );
});

self.addEventListener('message', (event) => {
  const data = event.data;
  if (!data || typeof data !== 'object') return;
  if (data.type === 'SKIP_WAITING') {
    void self.skipWaiting();
  } else if (data.type === 'CLEAR_CACHES') {
    event.waitUntil(
      caches.keys().then((keys) => Promise.all(keys.map((k) => caches.delete(k)))),
    );
  }
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;

  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;

  // Navigation requests: network-first so new deployments land cleanly, fallback to cached index.html offline.
  if (req.mode === 'navigate') {
    let cacheWrite;
    const networkPromise = fetch(req).then((res) => {
      if (isCacheableResponse(res)) {
        const copy = res.clone();
        cacheWrite = caches.open(CACHE_VERSION).then((c) => c.put('./index.html', copy));
      }
      return res;
    });
    event.respondWith(
      networkPromise.catch(async () => {
        const cached = await matchCached('./index.html');
        return cached || Response.error();
      }),
    );
    event.waitUntil(
      networkPromise
        .then(() => cacheWrite)
        .catch(() => undefined),
    );
    return;
  }

  // Explicit cache-bypass fetches (e.g. build-id mismatch recovery `?fresh=<nonce>`): always hit network.
  if (url.searchParams.has('fresh') || req.cache === 'reload' || req.cache === 'no-store') {
    let cacheWrite;
    const freshPromise = fetch(new Request(req.url, { cache: 'reload' }))
      .then((res) => {
        if (isCacheableResponse(res) && url.searchParams.has('fresh')) {
          const canonical = new URL(url.href);
          canonical.searchParams.delete('fresh');
          const copy = res.clone();
          cacheWrite = caches.open(CACHE_VERSION).then((c) => c.put(canonical.href, copy));
        }
        return res;
      })
      .catch(() => Response.error());
    event.respondWith(freshPromise);
    event.waitUntil(
      freshPromise
        .then(() => cacheWrite)
        .catch(() => undefined),
    );
    return;
  }

  // Unversioned WASM files (legacy/dev requests without `?v=<buildId>`): network-first so online
  // clients never receive a stale WASM binary, while still falling back to cache offline.
  const isUnversionedWasm =
    /\/wasm\/brulion_wasm(_bg\.wasm|\.js)$/.test(url.pathname) && !url.searchParams.has('v');
  if (isUnversionedWasm) {
    let cacheWrite;
    const networkPromise = fetch(req).then((res) => {
      if (isCacheableResponse(res)) {
        const copy = res.clone();
        cacheWrite = caches.open(CACHE_VERSION).then((c) => c.put(req, copy));
      }
      return res;
    });
    event.respondWith(
      networkPromise.catch(async () => {
        const cached = await matchCached(req);
        return cached || Response.error();
      }),
    );
    event.waitUntil(
      networkPromise
        .then(() => cacheWrite)
        .catch(() => undefined),
    );
    return;
  }

  // Immutable assets (Vite content-hashed `assets/*` and `?v=<buildId>` versioned WASM pair):
  // exact URL+query cache-first with zero redundant background refetch on cache hit.
  if (url.searchParams.has('v') || url.pathname.includes('/assets/')) {
    let cacheWrite;
    const responsePromise = matchCached(req).then((cached) => {
      if (cached) {
        return cached;
      }
      return fetch(req)
        .then((res) => {
          if (isCacheableResponse(res)) {
            const copy = res.clone();
            cacheWrite = caches.open(CACHE_VERSION).then((c) => c.put(req, copy));
          }
          return res;
        })
        .catch(() => Response.error());
    });
    event.respondWith(responsePromise);
    event.waitUntil(
      responsePromise
        .then(() => cacheWrite)
        .catch(() => undefined),
    );
    return;
  }

  // Other static files (manifest, icons): cache-first with online background refresh.
  let bgCacheWrite;
  const staticPromise = matchCached(req).then((cached) => {
    const fetchAndCache = () =>
      fetch(req)
        .then((res) => {
          if (isCacheableResponse(res)) {
            const copy = res.clone();
            bgCacheWrite = caches.open(CACHE_VERSION).then((c) => c.put(req, copy));
          }
          return res;
        })
        .catch(() => cached || Response.error());

    if (cached) {
      if (self.navigator && self.navigator.onLine !== false) {
        bgCacheWrite = fetchAndCache().then(() => bgCacheWrite);
      }
      return cached;
    }
    return fetchAndCache();
  });
  event.respondWith(staticPromise);
  event.waitUntil(
    staticPromise
      .then(() => bgCacheWrite)
      .catch(() => undefined),
  );
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const targetUrl =
    (event.notification.data && typeof event.notification.data.url === 'string'
      ? event.notification.data.url
      : './') || './';
  event.waitUntil(
    self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((clients) => {
      for (const client of clients) {
        if ('focus' in client) {
          return client.focus();
        }
      }
      if (self.clients.openWindow) {
        return self.clients.openWindow(targetUrl);
      }
      return undefined;
    }),
  );
});
