    // We disable caching during development so that we always view the latest version.
    if ('serviceWorker' in navigator && window.location.hash !== "#dev") {
        window.addEventListener('load', function () {
            // Reload once when a new Service Worker takes control
            navigator.serviceWorker.addEventListener('controllerchange', () => {
                if (!sessionStorage.getItem('sw-refreshed')) {
                    sessionStorage.setItem('sw-refreshed', 'true');
                    window.location.reload();
                }
            });

            navigator.serviceWorker.register('./sw.js')
                .then((registration) => {
                    // Clear the reload guard once the page has successfully loaded with the new SW
                    if (registration.active && !registration.waiting && !registration.installing) {
                        sessionStorage.removeItem('sw-refreshed');
                    }
                })
                .catch((err) => {
                    console.error('Service Worker registration failed:', err);
                });
        });
    }
