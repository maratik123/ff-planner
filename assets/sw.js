const CACHE_VERSION = '__BUILD_VERSION__';
const cacheName = `ff-planner-pwa-${CACHE_VERSION}`;
const filesToCache = [
    './',
    './index.html',
    './ff_planner.js',
    './ff_planner_bg.wasm',
    './style.css',
    './register-sw.js',
    './assets/fonts/Ubuntu-Light.ttf',
    './assets/fonts/Hack-Regular.ttf',
    './assets/fonts/NotoEmoji-Regular.ttf',
    './assets/fonts/emoji-icon-font.ttf',
];

/* Start the service worker and cache all of the app's content */
self.addEventListener('install', (e) => {
    e.waitUntil((async () => {
        const cache = await caches.open(cacheName);
        await cache.addAll(filesToCache);
        await self.skipWaiting();
    })());
});

/* Delete outdated caches and claim clients */
self.addEventListener('activate', (e) => {
    e.waitUntil((async () => {
        const keys = await caches.keys();
        await Promise.all(
            keys.filter((key) => key !== cacheName).map((key) => caches.delete(key))
        );
        await self.clients.claim();
    })());
});

/* Serve cached content when offline */
self.addEventListener('fetch', (e) => {
    // Ignore non-GET requests (e.g., POST/PUT API calls)
    if (e.request.method !== 'GET') {
        return;
    }

    e.respondWith((async () => {
        const cachedResponse = await caches.match(e.request);
        if (cachedResponse) {
            return cachedResponse;
        }

        try {
            return await fetch(e.request);
        } catch (err) {
            // Fallback to index.html for offline navigation requests (SPA support)
            if (e.request.mode === 'navigate') {
                const fallback = await caches.match('./index.html');
                if (fallback) {
                    return fallback;
                }
            }
            throw err;
        }
    })());
});
