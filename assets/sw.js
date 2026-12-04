const CACHE_VERSION = 'v2';
const cacheName = 'ff-planner-pwa-' + CACHE_VERSION;
const filesToCache = [
    './',
    './index.html',
    './ff_planner.js',
    './ff_planner_bg.wasm',
];

/* Start the service worker and cache all of the app's content */
self.addEventListener('install', e => {
    e.waitUntil(
        caches.open(cacheName).then(cache => cache.addAll(filesToCache)).then(() => self.skipWaiting())
    );
});

/* Delete outdated caches and claim clients */
self.addEventListener('activate', e => {
    e.waitUntil(
        caches.keys().then(keys => Promise.all(
            keys.filter(key => key !== cacheName).map(key => caches.delete(key))
        )).then(() => self.clients.claim())
    );
});

/* Serve cached content when offline */
self.addEventListener('fetch', e => {
    e.respondWith(
        caches.match(e.request).then(response => response || fetch(e.request))
    );
});
