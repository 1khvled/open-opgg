/**
 * Open OP.GG — renderer bridge.
 *
 * The original renderer was written for the OP.GG Electron preload. This file
 * re-implements the same surface (window.app / window.api / window.game /
 * window.recorderApi / window.RevEngine) on top of the Rust core, keeps the
 * synchronous reads fed from an init-script bootstrap, and blocks the
 * telemetry/ad endpoints the shipped bundle used to load.
 */
(() => {
  'use strict';

  const TAURI = window.__TAURI__ || null;
  const boot = window.__OPGG_BOOTSTRAP__ || { status: {}, store: {}, fileCache: {}, geo: {}, locale: 'en', version: '3.4.4', platform: 'win32', summoner: null, member: null };
  const IS_OVERLAY = window.location.pathname.toLowerCase().includes('overlay');
  if (IS_OVERLAY && (!window.location.hash || window.location.hash === '#/' || window.location.hash.startsWith('#/OP.GG'))) {
    try {
      window.location.replace(window.location.pathname + '#/lol');
    } catch (e) {
      try { window.location.hash = '#/lol'; } catch (e2) {}
    }
  }

  /* Status keys use dots as path separators ("lol:game.phase"), exactly like
     the official main process: app.status() returns the nested object and
     statusWatch(type, { key, value }) delivers every mutation. */
  const statusData = Object.assign({}, boot.status || {});

  function statusPathSet(target, key, value) {
    const parts = String(key).split('.');
    let cursor = target;
    for (let i = 0; i < parts.length - 1; i += 1) {
      const part = parts[i];
      if (!cursor[part] || typeof cursor[part] !== 'object') cursor[part] = {};
      cursor = cursor[part];
    }
    cursor[parts[parts.length - 1]] = value;
  }

  function statusPathGet(target, key) {
    return String(key).split('.').reduce((value, part) => (value === null || value === undefined ? undefined : value[part]), target);
  }

  function statusPathDelete(target, key) {
    const parts = String(key).split('.');
    const last = parts.pop();
    const parent = parts.reduce((value, part) => (value === null || value === undefined ? undefined : value[part]), target);
    if (parent && typeof parent === 'object') delete parent[last];
  }
  const storeData = Object.assign({}, boot.store || {});
  const fileCacheData = Object.assign({}, boot.fileCache || {});
  const listeners = new Map();
  const statusWatchers = new Set();
  const storeWatchers = new Set();

  const log = (...args) => { try { console.log('[opgg]', ...args); } catch (e) {} };

  function invokeRust(channel, args) {
    if (!TAURI || !TAURI.core) return Promise.resolve(null);
    return TAURI.core.invoke('opgg_invoke', { channel, args: args || [] });
  }
  function sendRust(channel, payload) {
    if (!TAURI || !TAURI.core) return Promise.resolve(null);
    return TAURI.core.invoke('opgg_send', { channel, payload: payload === undefined ? null : payload }).catch(() => null);
  }

  /* ------------------------------------------------------------------ */
  /* Telemetry / ad blocking                                             */
  /* ------------------------------------------------------------------ */

  const BLOCKED = [
    /googletagmanager\.com/i, /google-analytics\.com/i, /googletagservices\.com/i,
    /opgg\.rybbit\.com/i, /rybbit\./i, /sentry\.io/i, /zendesk\.com/i,
    /thinkingdata\./i, /js\.opgg\.beer/i, /doubleclick\.net/i,
    /googlesyndication\.com/i, /amazon-adsystem\.com/i, /adservice\.google/i,
    /te-receiver-naver/i, /desktop\.op\.gg\/api\/tracking/i,
    /desktop-api\.op\.gg\/event/i, /desktop-api\.op\.gg\/tracking/i,
  ];
  const isBlocked = (url) => { try { const u = String(url); return BLOCKED.some((re) => re.test(u)); } catch (e) { return false; } };

  const isProxy = (url) => /^https:\/\/desktop-api\.op\.gg\//i.test(url) || /^https:\/\/desktop\.op\.gg\//i.test(url);
  const isTrackingUrl = (url) => /\/event\//i.test(url) || /tracking/i.test(url);
  async function proxyRequest(url, method, body) {
    let payload = body;
    if (payload && typeof payload !== 'string') {
      try { payload = JSON.stringify(payload); } catch (e) { payload = String(payload); }
    }
    const result = await invokeRust('http-proxy', [{ url, method: method || 'GET', body: payload || null }]);
    if (!result) throw new TypeError('proxy unavailable');
    return result;
  }

  const nativeFetch = window.fetch ? window.fetch.bind(window) : null;
  if (nativeFetch) {
    window.fetch = function (input, init) {
      const url = typeof input === 'string' ? input : (input && input.url) || '';
      if (isBlocked(url)) return Promise.reject(new TypeError('blocked telemetry request'));
      if (isProxy(url) && !isTrackingUrl(url)) {
        return proxyRequest(url, init && init.method, init && init.body).then((r) => new Response(r.body, {
          status: r.status || 200,
          headers: { 'content-type': r.contentType || 'application/json' },
        }));
      }
      return nativeFetch(input, init);
    };
  }
  const xhrOpen = XMLHttpRequest.prototype.open;
  const xhrSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (method, url) {
    this.__opggBlocked = isBlocked(url);
    this.__opggProxy = isProxy(url) && !isTrackingUrl(url);
    this.__opggMethod = method;
    this.__opggUrl = url;
    return xhrOpen.apply(this, arguments);
  };
  XMLHttpRequest.prototype.send = function (body) {
    if (this.__opggBlocked) {
      const self = this;
      setTimeout(() => {
        try {
          const ev = new ProgressEvent('error');
          if (typeof self.onerror === 'function') self.onerror(ev);
          self.dispatchEvent(ev);
        } catch (e) {}
      }, 0);
      return;
    }
    if (this.__opggProxy) {
      const self = this;
      proxyRequest(this.__opggUrl, this.__opggMethod, body).then((r) => {
        try {
          Object.defineProperty(self, 'status', { value: r.status || 200, configurable: true });
          Object.defineProperty(self, 'statusText', { value: '', configurable: true });
          Object.defineProperty(self, 'responseText', { value: r.body, configurable: true });
          Object.defineProperty(self, 'response', {
            value: self.responseType === 'json' ? JSON.parse(r.body) : r.body,
            configurable: true,
          });
          Object.defineProperty(self, 'readyState', { value: 4, configurable: true });
          self.getAllResponseHeaders = function () { return 'content-type: ' + (r.contentType || 'application/json'); };
          if (typeof self.onreadystatechange === 'function') self.onreadystatechange();
          self.dispatchEvent(new Event('readystatechange'));
          if (typeof self.onload === 'function') self.onload();
          self.dispatchEvent(new Event('load'));
          if (typeof self.onloadend === 'function') self.onloadend();
          self.dispatchEvent(new Event('loadend'));
        } catch (e) {
          try { window.__OPGG_XHR_ERR = String(e); } catch (e2) {}
          if (typeof self.onerror === 'function') self.onerror(new ProgressEvent('error'));
        }
      }).catch((e) => {
        try { window.__OPGG_XHR_ERR = 'proxy:' + e; } catch (e2) {}
        try {
          Object.defineProperty(self, 'status', { value: 0, configurable: true });
          Object.defineProperty(self, 'readyState', { value: 4, configurable: true });
        } catch (e2) {}
        if (typeof self.onerror === 'function') self.onerror(new ProgressEvent('error'));
        self.dispatchEvent(new ProgressEvent('error'));
        if (typeof self.onloadend === 'function') self.onloadend();
        self.dispatchEvent(new Event('loadend'));
      });
      return;
    }
    return xhrSend.apply(this, arguments);
  };
  if (navigator.sendBeacon) {
    const nativeBeacon = navigator.sendBeacon.bind(navigator);
    navigator.sendBeacon = function (url, data) {
      if (isBlocked(url)) return true;
      return nativeBeacon(url, data);
    };
  }

  /* ------------------------------------------------------------------ */
  /* Push channel dispatch                                              */
  /* ------------------------------------------------------------------ */

  function emit(channel, payload) {
    const set = listeners.get(channel);
    if (!set) return;
    /* The official preload forwards Electron's (event, payload) pair. Several
       renderer handlers read the payload from their second argument, so the
       synthetic event object matters. */
    const event = { channel, type: channel, payload };
    for (const fn of set) { try { fn(event, payload); } catch (e) { console.error(e); } }
  }

  function applyStatus(update) {
    if (!update || typeof update !== 'object') return;
    for (const key of Object.keys(update)) {
      const value = update[key];
      if (value === null || value === undefined) {
        statusPathDelete(statusObject, key);
      } else {
        statusPathSet(statusObject, key, value);
      }
      statusData[key] = value;
      for (const fn of statusWatchers) {
        try { fn(value === null || value === undefined ? 'delete' : 'set', { key, value }); } catch (e) { console.error(e); }
      }
    }
  }

  function listenPush() {
    if (!TAURI || !TAURI.event) return;
    TAURI.event.listen('opgg-push', (event) => {
      const msg = event && event.payload;
      if (!msg || !msg.channel) return;
      if (msg.channel === '__status') {
        applyStatus(msg.data || {});
        return;
      }
      if (msg.channel === '__store') {
        const key = msg.key;
        if (msg.remove) delete storeData[key]; else storeData[key] = msg.value;
        for (const fn of storeWatchers) { try { fn(key, storeData[key]); } catch (e) {} }
        return;
      }
      emit(msg.channel, msg.data);
    });
  }
  listenPush();

  /* ------------------------------------------------------------------ */
  /* Status + persistence                                               */
  /* ------------------------------------------------------------------ */

  const statusObject = Object.assign({
    app: {
      env: { isDev: false, name: 'general', platform: 'win32', nmp: false, ow: false, owOnly: false, rev: true, mpEndpoint: '', mpEndpointList: [], debugConfig: {} },
      version: boot.version || '3.4.4',
      update: { name: 'general', channel: 'latest' },
      locale: boot.locale || 'en',
      region: (boot.geo && boot.geo.region) || 'na',
      remoteDraftStage: false,
    },
    lol: { config: { region: { region: (boot.geo && boot.geo.region) || 'na', platformId: 'NA1', webRegion: (boot.geo && boot.geo.region) || 'na', locale: 'en_US' } } },
  }, boot.statusObject || {});
  for (const key of Object.keys(statusData)) statusPathSet(statusObject, key, statusData[key]);
  statusObject.app = statusObject.app || {};
  statusObject.app.env = Object.assign({ isDev: false, name: 'general', platform: 'win32', nmp: false, ow: false, owOnly: false, rev: true }, statusObject.app.env || {});
  statusObject.app.version = boot.version || statusObject.app.version || '3.4.4';
  statusObject.app.update = statusObject.app.update || { name: 'general', channel: 'latest' };

  function statusGet(key) {
    const value = statusPathGet(statusObject, key);
    if (value !== undefined) return value;
    return Object.prototype.hasOwnProperty.call(statusData, key) ? statusData[key] : undefined;
  }

  /* Test/verification hook: drives the exact push path the Rust poller uses
     when no League client is available (CI, mock data, screenshots). */
  window.__opggDebug = {
    status: applyStatus,
    emit,
    statusSnapshot: () => statusObject,
  };

  function storeGet(key) { return Object.prototype.hasOwnProperty.call(storeData, key) ? storeData[key] : undefined; }
  function storeSet(key, value) {
    storeData[key] = value;
    sendRust('store:set', { key, value });
    for (const fn of storeWatchers) { try { fn(key, value); } catch (e) {} }
  }
  function storeRemove(key) {
    delete storeData[key];
    sendRust('store:remove', { key });
    for (const fn of storeWatchers) { try { fn(key, undefined); } catch (e) {} }
  }

  /* ------------------------------------------------------------------ */
  /* i18n                                                               */
  /* ------------------------------------------------------------------ */

  const localeAliases = { ko: 'kr', kr: 'kr', zh: 'sc', 'zh-cn': 'sc', 'zh-tw': 'tc' };
  const i18nCache = new Map();
  async function i18nGet(locale) {
    const raw = String(locale || boot.locale || 'en').toLowerCase();
    const loc = localeAliases[raw] || raw;
    if (i18nCache.has(loc)) return i18nCache.get(loc);
    const candidates = ['/i18n/v3/' + loc + '/app.json'];
    if (loc !== 'en') candidates.push('/i18n/v3/en/app.json');
    for (const url of candidates) {
      try {
        const res = await fetch(url);
        if (res.ok) { const json = await res.json(); i18nCache.set(loc, json); return json; }
      } catch (e) {}
    }
    return null;
  }

  /* ------------------------------------------------------------------ */
  /* window.app                                                         */
  /* ------------------------------------------------------------------ */

  const app = {
    dev: false,
    isAdmin: () => false,
    status: () => statusObject,
    statusGet,
    statusWatch(fn) { if (typeof fn === 'function') statusWatchers.add(fn); return () => statusWatchers.delete(fn); },
    statusRemoveAllWatchers() { statusWatchers.clear(); },
    statusExportToFile() { sendRust('status:export', {}); },
    storeGet,
    storeSet,
    storeRemove,
    storeWatch(fn) { if (typeof fn === 'function') storeWatchers.add(fn); return () => storeWatchers.delete(fn); },
    storeRemoveAllWatchers() { storeWatchers.clear(); },
    fileCacheGet(key) { return Object.prototype.hasOwnProperty.call(fileCacheData, key) ? fileCacheData[key] : undefined; },
    fileCacheSet(key, value) { fileCacheData[key] = value; sendRust('file-cache:set', { key, value }); },
    fileCacheRemove(key) { delete fileCacheData[key]; sendRust('file-cache:remove', { key }); },
    fileCacheRemoveAll() { for (const k of Object.keys(fileCacheData)) delete fileCacheData[k]; sendRust('file-cache:clear', {}); },
    capture() {},
    captureApplication() {},
    listApplicationScreenshots() { return []; },
    userScaleSet(scale) { sendRust('window:scale', { scale }); },
    userScaleForcedSet(scale) { sendRust('window:scale', { scale, forced: true }); },
    overlayEnabledSet(enabled) { sendRust('overlay:set-enabled', { enabled }); },
    appUpdateCheck(options) { return invokeRust('app:update:check', [options]).then(() => undefined); },
    appUpdateManual() { return invokeRust('app:update:manual', []).then(() => undefined); },
    enableGuest() { sendRust('member:guest', {}); },
    logout() { sendRust('member:logout', {}); },
    openUrlWithMember(url) { sendRust('app:open-external', { url }); },
    member: {
      me: () => invokeRust('member:me', []),
      useUnifiedId(id) { sendRust('member:use-unified-id', { id }); },
      membershipTrialStatus: () => invokeRust('member:trial', []),
      syncCookies: () => invokeRust('member:sync-cookies', []),
      openPurchaseWindow(plan, cycle) { sendRust('member:purchase', { plan, cycle }); },
      logout() { sendRust('member:logout', {}); },
      openUrl(url) { sendRust('app:open-external', { url }); },
    },
    ga: {
      props: () => ({}),
      member: async () => ({ user_member_id: null }),
    },
    i18n: {
      get: (locale) => i18nGet(locale),
      sync: (locale) => i18nGet(locale),
      status: async () => ({ locale: boot.locale || 'en', loaded: [boot.locale || 'en'] }),
      remove() {},
      clear() { i18nCache.clear(); },
      openDirectory() { sendRust('i18n:open-directory', {}); },
    },
    heroCustom: { pickImage: async () => null, pruneImages() {} },
    slayTheSpire2: { listHistorySaves: async () => [], getAutoUploadEnabled: async () => false, setAutoUploadEnabled() {} },
  };

  /* ------------------------------------------------------------------ */
  /* window.api                                                         */
  /* ------------------------------------------------------------------ */

  const localInvoke = {
    'i18n:get': (locale) => i18nGet(locale),
    'i18n:sync': (locale) => i18nGet(locale),
    'i18n:status': async () => ({ locale: boot.locale || 'en', loaded: [boot.locale || 'en'] }),
    'geo-info': async () => (boot.geo && boot.geo.countryCode) || 'US',
    'launcher-list': async () => ({}),
    'launcher-playing': async () => ({}),
    'launcher-retry-log': async () => null,
    'launcher-run': async () => null,
    'member:me': async () => boot.member || null,
    'ga:member': async () => ({ user_member_id: null }),
    'is-admin': async () => false,
    'chatbot-status': async () => ({ enabled: false, status: 'idle' }),
    'overlay:get-status': async () => ({ enabled: false }),
    'ow-consent-required': async () => false,
    'ow-consent': async () => true,
    'setHeight': async () => true,
    'initial-game-detection': async () => null,
    'lol:remote-draft:route-active': async () => false,
    'request-screen-scale': async () => 1,
    'monitor': async () => [],
    'system-info:summary': async () => ({ os: 'Windows', platform: 'win32', arch: 'x86_64', locale: boot.locale || 'en' }),
    'app:update:check': async () => ({ status: 'idle' }),
    'app:update:manual': async () => ({ status: 'idle' }),
    'capture-tracker:get-state': async () => ({ active: false }),
    'capture-tracker:get-templates': async () => [],
    'stratum:get-hotkey': async () => null,
    'stratum:get-display-scale': async () => 1,
    'stratum:get-lol-hud-settings': async () => ({}),
    'stratum:get-always-mouse-tracking': async () => false,
    'stratum:get-current-target': async () => null,
    'rso-accounts': async () => [],
    'rso-profile': async () => null,
    'lol-spectate-check': async () => false,
    'lol-spectate-run': async () => null,
    'tft-augments': async () => [],
    'valorant-api': async () => null,
    'overwolf:get-info': async () => null,
    'mod-status': async () => ({ installed: false }),
    'has-mod': async () => false,
    'chatbot': async () => null,
    'chatbot-main-sync': async () => null,
    'chatbot-sync': async () => null,
    'pal': async () => null,
    'get-combos': async () => null,
  };

  const api = {
    invoke(channel) {
      const args = Array.prototype.slice.call(arguments, 1);
      if (Object.prototype.hasOwnProperty.call(localInvoke, channel)) {
        try { return Promise.resolve(localInvoke[channel].apply(null, args)); } catch (e) { return Promise.reject(e); }
      }
      return invokeRust(channel, args);
    },
    send(channel, payload) {
      if (channel === 'i18n-changed') { boot.locale = payload; return; }
      if (channel === 'window-minimize' || channel === 'window-close' || channel === 'app-restart' || channel === 'default-window' || channel === 'setHeight') {
        sendRust(channel, payload); return;
      }
      sendRust(channel, payload);
    },
    sendSync(channel) {
      if (channel === 'geo') return JSON.stringify(boot.geo || {});
      if (channel === 'locale') return boot.locale || 'en';
      if (channel === 'opgg-summoner') return boot.summoner ? JSON.stringify(boot.summoner) : null;
      if (channel === 'ga:props') return JSON.stringify({});
      return null;
    },
    on(channel, handler) {
      if (typeof handler !== 'function') return () => {};
      if (!listeners.has(channel)) listeners.set(channel, new Set());
      listeners.get(channel).add(handler);
      return () => { const set = listeners.get(channel); if (set) set.delete(handler); };
    },
    eventNames() { return Array.from(listeners.keys()); },
    removeListener(channel, handler) { const set = listeners.get(channel); if (set) set.delete(handler); },
    removeAllListeners(channel) { listeners.delete(channel); },
    openExternal(url) { sendRust('app:open-external', { url: String(url) }); },
    platform() { return 'win32'; },
  };

  window.__OPGG_LAST_CHAMPIONS = null;
  api.on('champions', (event, data) => { window.__OPGG_LAST_CHAMPIONS = data === undefined ? event : data; });

  /* ------------------------------------------------------------------ */
  /* window.game                                                        */
  /* ------------------------------------------------------------------ */

  const gameLol = {
    summonerByIds(ids) { return invokeRust('game:summoner-by-ids', [ids]); },
    currentGameflow() { return invokeRust('game:current-gameflow', []); },
    endOfGameStats() { return invokeRust('game:end-of-game-stats', []); },
    quickPlayMetadata() { return invokeRust('game:quick-play-metadata', []); },
    setQuickPlayMetadata(metadata) { sendRust('game:set-quick-play-metadata', metadata); },
    perkPages() { return invokeRust('game:perk-pages', []); },
    applyPerkPages(pages) { return invokeRust('game:apply-perk-pages', [pages]); },
    updatePerkPages(pages) { sendRust('game:update-perk-pages', pages); },
  };
  const game = {
    connect(route) { return invokeRust('game:connect', [route].concat(Array.prototype.slice.call(arguments, 1))); },
    execute(route) { return invokeRust('game:execute', [route].concat(Array.prototype.slice.call(arguments, 1))); },
    checkInstalled(route) { return invokeRust('game:check-installed', [route]); },
    lol: gameLol,
  };

  /* ------------------------------------------------------------------ */
  /* recorder / RevEngine                                               */
  /* ------------------------------------------------------------------ */

  const recorderApi = new Proxy({}, {
    get(_target, prop) {
      if (prop === 'onTrackedClick' || prop === 'onTrackedClickUpdated') return () => () => {};
      return (...args) => invokeRust('recorder:' + String(prop), args);
    },
  });
  const RevEngine = { loadFile: async () => null, pslist: async () => [] };

  /* ------------------------------------------------------------------ */
  /* Expose                                                             */
  /* ------------------------------------------------------------------ */

  Object.defineProperty(window, 'app', { value: app, configurable: true });
  Object.defineProperty(window, 'api', { value: api, configurable: true });
  Object.defineProperty(window, 'game', { value: game, configurable: true });
  Object.defineProperty(window, 'recorderApi', { value: recorderApi, configurable: true });
  Object.defineProperty(window, 'RevEngine', { value: RevEngine, configurable: true });

  // The official shell hides ad iframes with an inline style; keep it even if
  // the bundle is re-served without that tag.
  document.addEventListener('DOMContentLoaded', () => {
    if (IS_OVERLAY) {
      /* Tell the Rust core the bundle is mounted so it can replay the
         champion/route state immediately instead of guessing a delay. */
      sendRust('overlay:ready');
    }
    try {
      const style = document.createElement('style');
      style.textContent = '#side-ads,[id^="ads-container"],[data-ad],iframe[src*="ads"],iframe[src*="doubleclick"]{display:none!important}';
      document.head.appendChild(style);
    } catch (e) {}
  });

  // WebView2 does not honour Electron's -webkit-app-region for window
  // dragging. Mark the real titlebar elements for Tauri's native drag region
  // and keep a JS fallback for elements that only expose the computed style.
  function installDragRegions() {
    if (location.pathname.includes('/overlay/')) return;
    const isDrag = (el) => {
      try {
        const s = getComputedStyle(el);
        return (s.getPropertyValue('app-region') || s.getPropertyValue('-webkit-app-region')) === 'drag';
      } catch (e) { return false; }
    };
    const isNoDrag = (el) => {
      try {
        const s = getComputedStyle(el);
        return (s.getPropertyValue('app-region') || s.getPropertyValue('-webkit-app-region')) === 'no-drag';
      } catch (e) { return false; }
    };
    const mark = () => {
      try {
        for (const el of document.querySelectorAll('div,header')) {
          if (isDrag(el) && !el.hasAttribute('data-tauri-drag-region')) {
            el.setAttribute('data-tauri-drag-region', '');
          }
        }
      } catch (e) {}
    };
    mark();
    setTimeout(mark, 1200);
    setTimeout(mark, 3500);
    window.addEventListener('hashchange', () => setTimeout(mark, 600));

    const win = TAURI && TAURI.window && TAURI.window.getCurrentWindow ? TAURI.window.getCurrentWindow() : null;
    if (!win) return;
    document.addEventListener('mousedown', (event) => {
      if (event.button !== 0 || event.defaultPrevented) return;
      const path = event.composedPath ? event.composedPath() : [event.target];
      for (const el of path) {
        if (!(el instanceof HTMLElement)) continue;
        if (isNoDrag(el)) return;
        if (isDrag(el)) {
          event.preventDefault();
          try { win.startDragging(); } catch (e) {}
          return;
        }
      }
    }, true);
    document.addEventListener('dblclick', (event) => {
      if (event.button !== 0) return;
      const path = event.composedPath ? event.composedPath() : [event.target];
      for (const el of path) {
        if (!(el instanceof HTMLElement)) continue;
        if (isNoDrag(el)) return;
        if (isDrag(el)) {
          event.preventDefault();
          try { win.toggleMaximize(); } catch (e) {}
          return;
        }
      }
    }, true);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => setTimeout(installDragRegions, 300));
  } else {
    setTimeout(installDragRegions, 300);
  }

  // This build is LoL-only; skip the multi-game launcher and land on the
  // League home unless the user is already on a deeper route.
  function ensureLeagueHome() {
    try {
      if (IS_OVERLAY || window.location.pathname.toLowerCase().includes('overlay')) return;
      const hash = window.location.hash || '';
      if (!hash || hash === '#/' || hash.includes('/main/home')) {
        window.location.hash = '#/OP.GG/lol/home';
      }
    } catch (e) {}
  }
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => setTimeout(ensureLeagueHome, 1400));
  } else {
    setTimeout(ensureLeagueHome, 1400);
  }

  log('bridge ready', { locale: boot.locale, region: boot.geo && boot.geo.region, tauri: !!TAURI });
})();
