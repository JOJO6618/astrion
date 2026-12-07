(() => {
  if (window.parent === window) return;
  const relay = location.origin;
  let logicalUrl = new URL(location.href);
  const route = () => logicalUrl.pathname + logicalUrl.search + logicalUrl.hash;
  const nonce = /^#astrion-frame=([a-f0-9-]{36})$/.exec(location.hash)?.[1];
  if (!nonce) {
    parent.postMessage({ type: 'astrion.navigate', path: route() }, relay);
    return;
  }
  const channel = new MessageChannel();
  const port = channel.port1;
  const waiting = new Map();
  let nextId = 0;
  let installed = false;
  const nativeFetch = window.fetch.bind(window);

  function deviceStorage(area, entries) {
    const items = new Map(entries);
    function change(key, value) {
      key = String(key);
      if (value === null) items.delete(key);
      else items.set(key, value);
      port.postMessage({ type: 'storage', area, key, value });
    }
    return {
      get length() {
        return items.size;
      },
      key(index) {
        return [...items.keys()][index] ?? null;
      },
      getItem(key) {
        return items.get(String(key)) ?? null;
      },
      setItem(key, value) {
        change(key, String(value));
      },
      removeItem(key) {
        change(key, null);
      },
      clear() {
        for (const key of items.keys()) change(key, null);
      }
    };
  }
  function request(path, method, headers, body, signal) {
    signal.throwIfAborted();
    const id = ++nextId;
    return new Promise((resolve, reject) => {
      function abort() {
        waiting.delete(id);
        port.postMessage({ type: 'cancel', id });
        reject(signal.reason || new DOMException('Aborted', 'AbortError'));
      }
      signal.addEventListener('abort', abort, { once: true });
      waiting.set(id, (reply) => {
        signal.removeEventListener('abort', abort);
        if (reply.type === 'error') reject(new TypeError(reply.message));
        else resolve(reply);
      });
      // Preserve the body for 307/308 redirects, which repeat the original method and data.
      port.postMessage({ type: 'fetch', id, path, method, headers, body });
    });
  }
  function installFetch(assets) {
    window.fetch = async (input, init) => {
      const resolved = typeof input === 'string' ? new URL(input, logicalUrl.href).href : input;
      const original = new Request(resolved, init);
      let url = new URL(original.url);
      if (
        url.origin !== relay ||
        url.pathname.startsWith(assets) ||
        url.pathname.startsWith('/static/')
      ) {
        if (url.origin === relay && url.pathname.startsWith('/static/'))
          url.pathname = assets + url.pathname.slice(8);
        return nativeFetch(new Request(url, original), { credentials: 'omit' });
      }
      let method = original.method;
      const headers = [...original.headers];
      let body = original.body ? await original.arrayBuffer() : null;
      for (let redirects = 0; redirects < 20; redirects++) {
        const reply = await request(
          url.pathname + url.search,
          method,
          headers,
          body,
          original.signal
        );
        const responseHeaders = new Headers(reply.headers);
        const target = responseHeaders.get('location');
        if (
          target &&
          [301, 302, 303, 307, 308].includes(reply.status) &&
          original.redirect !== 'manual'
        ) {
          if (original.redirect === 'error') throw new TypeError('Unexpected redirect');
          url = new URL(target, url);
          if (url.origin !== relay) throw new TypeError('Invalid device redirect');
          if (
            (reply.status === 303 && method !== 'HEAD') ||
            ([301, 302].includes(reply.status) && method === 'POST')
          ) {
            method = 'GET';
            body = null;
          }
          continue;
        }
        const empty = method === 'HEAD' || [204, 205, 304].includes(reply.status);
        const response = new Response(empty ? null : reply.data, {
          status: reply.status,
          headers: responseHeaders
        });
        Object.defineProperties(response, {
          url: { value: url.href },
          redirected: { value: redirects > 0 }
        });
        return response;
      }
      throw new TypeError('Too many device redirects');
    };
  }
  let logicalState = null;
  function targetUrl(target) {
    const url = new URL(target ?? logicalUrl.href, logicalUrl.href);
    if (url.origin !== relay || /^\/(?:d|\.astrion)(?:\/|$)/.test(url.pathname))
      throw new DOMException('Invalid device URL', 'SecurityError');
    return url;
  }
  function navigate(target, replace = false) {
    const url = targetUrl(target);
    port.postMessage({
      type: 'navigate',
      path: url.pathname + url.search + url.hash,
      push: !replace
    });
  }
  function syncHistory() {
    // Path changes are forbidden by native history in an opaque-origin sandbox.
    // The viewer owns the real history; the Host keeps the same live Vue document.
    Object.defineProperty(history, 'state', { configurable: true, get: () => logicalState });
    for (const key of ['pushState', 'replaceState']) {
      history[key] = function (state, _title, target) {
        const url = targetUrl(target);
        const copied = structuredClone(state);
        port.postMessage({
          type: 'path',
          path: url.pathname + url.search + url.hash,
          push: key === 'pushState',
          state: copied
        });
        logicalUrl = url;
        logicalState = copied;
        window.__ASTRION_REMOTE_NAVIGATION__.href = url.href;
      };
    }
    history.go = (delta = 0) => {
      delta = Math.trunc(Number(delta)) || 0;
      if (!delta) navigate(logicalUrl.href, true);
      else port.postMessage({ type: 'traverse', delta });
    };
    history.back = () => history.go(-1);
    history.forward = () => history.go(1);
    document.addEventListener('click', (event) => {
      if (
        event.defaultPrevented ||
        event.button !== 0 ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey
      )
        return;
      const link = event.target.closest?.('a[href]');
      if (!link || link.hasAttribute('download') || (link.target && link.target !== '_self'))
        return;
      const url = new URL(link.getAttribute('href'), logicalUrl.href);
      if (url.origin !== relay) return;
      event.preventDefault();
      if (
        url.pathname === logicalUrl.pathname &&
        url.search === logicalUrl.search &&
        url.hash !== logicalUrl.hash
      ) {
        const oldURL = logicalUrl.href;
        history.pushState(logicalState, '', url.href);
        window.dispatchEvent(new HashChangeEvent('hashchange', { oldURL, newURL: url.href }));
      } else navigate(url.href);
    });
  }
  function loadMedia(element, objects) {
    if (!element.matches?.('img[src], audio[src], video[src], source[src]')) return;
    const original = element.getAttribute('src');
    const url = new URL(original, logicalUrl.href);
    const previous = objects.get(element);
    if (previous?.source === original || previous?.blob === original) return;
    if (previous?.blob) URL.revokeObjectURL(previous.blob);
    if (url.origin !== relay || !url.pathname.startsWith('/api/')) return;
    const entry = { source: original };
    objects.set(element, entry);
    window
      .fetch(url)
      .then(async (reply) => {
        if (!reply.ok) return;
        const blob = await reply.blob();
        if (element.isConnected && element.getAttribute('src') === original) {
          entry.blob = URL.createObjectURL(blob);
          element.setAttribute('src', entry.blob);
        }
      })
      .catch(() => {});
  }
  function installMedia() {
    const objects = new WeakMap();
    const media = 'img[src], audio[src], video[src], source[src]';
    const visit = (node, fn) => {
      if (node.nodeType !== Node.ELEMENT_NODE) return;
      if (node.matches(media)) fn(node);
      node.querySelectorAll(media).forEach(fn);
    };
    new MutationObserver((changes) => {
      for (const item of changes) {
        if (item.type === 'attributes') loadMedia(item.target, objects);
        else {
          for (const node of item.addedNodes) visit(node, (el) => loadMedia(el, objects));
          for (const node of item.removedNodes)
            visit(node, (el) => {
              const old = objects.get(el);
              if (!el.isConnected && old?.blob) {
                URL.revokeObjectURL(old.blob);
                objects.delete(el);
              }
            });
        }
      }
    }).observe(document, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['src']
    });
  }
  function watchStartup(assets) {
    let written = false;
    let finished = false;
    const listeners = new AbortController();
    const observer = new MutationObserver(check);
    function finish(message) {
      if (finished) return;
      finished = true;
      observer.disconnect();
      listeners.abort();
      port.postMessage(message);
    }
    function check() {
      if (!written || finished) return;
      const root = document.querySelector(
        '#app, #auth-app, #admin-policy-app, #chrome-app, #browser-window-app'
      );
      // Vue sets data-v-app even while an asynchronous root is still a comment node.
      if (
        root
          ? !root.firstElementChild
          : document.readyState === 'loading' || !document.body?.firstElementChild
      )
        return;
      finish({ type: 'mounted' });
    }
    function resourceName(address) {
      try {
        const url = new URL(address, logicalUrl.href);
        const name = url.pathname.split('/').pop();
        if (
          url.origin === relay &&
          url.pathname.startsWith(assets) &&
          /^[\w.-]{1,100}\.(?:m?js|css)$/.test(name)
        )
          return name;
      } catch {
        /* A script error need not include a resource URL. */
      }
      return '';
    }
    function fail(reason, address) {
      const name = address && resourceName(address);
      finish({ type: 'failed', message: name ? `${reason}（${name}）。` : `${reason}。` });
    }
    const options = { signal: listeners.signal };
    observer.observe(document, { childList: true, subtree: true });
    document.addEventListener('readystatechange', check, options);
    window.addEventListener(
      'error',
      (event) => {
        const target = event.target;
        if (target?.tagName === 'SCRIPT') fail('电脑页面脚本加载失败', target.src);
        else if (target?.tagName === 'LINK' && target.rel === 'stylesheet')
          fail('电脑页面样式加载失败', target.href);
        else if (target === window && event.message) fail('电脑页面脚本启动失败', event.filename);
      },
      { capture: true, signal: listeners.signal }
    );
    window.addEventListener('vite:preloadError', () => fail('电脑页面模块或样式加载失败'), options);
    window.addEventListener(
      'unhandledrejection',
      (event) => {
        if (
          /dynamically imported module|importing a module script|preload CSS|loading chunk/i.test(
            String(event.reason?.message)
          )
        ) {
          fail('电脑页面模块加载失败');
        }
      },
      options
    );
    return () => {
      written = true;
      check();
    };
  }
  function install(message) {
    logicalUrl = new URL(message.path, relay);
    logicalState = message.state ?? null;
    // Replacing the bootstrap document leaves the iframe's enforced opaque origin intact.
    document.open();
    Object.defineProperty(window, '__ASTRION_REMOTE_NAVIGATION__', {
      value: { href: logicalUrl.href, navigate },
      configurable: false
    });
    Object.defineProperty(window, 'localStorage', { value: deviceStorage('local', message.local) });
    Object.defineProperty(window, 'sessionStorage', {
      value: deviceStorage('session', message.session)
    });
    Object.defineProperty(window, 'BroadcastChannel', { value: undefined });
    installFetch(message.assets);
    syncHistory();
    installMedia();
    if (message.saveFiles) {
      document.addEventListener(
        'click',
        async (event) => {
          const link = event.target.closest?.('a[download]');
          if (!link || !link.href.startsWith('blob:')) return;
          event.preventDefault();
          const file = await (await nativeFetch(link.href)).blob();
          if (file.size > 16 * 1024 * 1024) return;
          const bytes = await file.arrayBuffer();
          port.postMessage({ type: 'download', name: link.download, bytes }, [bytes]);
        },
        true
      );
    }
    document.addEventListener('submit', (event) => {
      if (event.defaultPrevented || !(event.target instanceof HTMLFormElement)) return;
      const form = event.target,
        url = new URL(form.getAttribute('action') || logicalUrl.href, logicalUrl.href);
      event.preventDefault();
      if (url.origin !== relay) return;
      const data = new FormData(form, event.submitter);
      if (form.method.toLowerCase() === 'get') {
        url.search = new URLSearchParams(data);
        navigate(url.href);
      } else {
        window
          .fetch(url, {
            method: 'POST',
            body: form.enctype === 'multipart/form-data' ? data : new URLSearchParams(data)
          })
          .then((response) => {
            if (response.ok) navigate(response.url);
          });
      }
    });
    const checkContent = watchStartup(message.assets);
    const html = message.html.replace(/(["'`(=])\/static\//g, (_, start) => start + message.assets);
    document.write(html);
    document.close();
    checkContent();
  }
  port.onmessage = ({ data }) => {
    if (data.type === 'init' && !installed) {
      installed = true;
      try {
        install(data);
      } catch (error) {
        port.postMessage({ type: 'failed', message: error.message });
      }
    } else if (data.type === 'history' && installed) {
      try {
        const url = targetUrl(data.path);
        const oldURL = logicalUrl.href;
        logicalUrl = url;
        logicalState = data.state ?? null;
        window.__ASTRION_REMOTE_NAVIGATION__.href = url.href;
        window.dispatchEvent(new PopStateEvent('popstate', { state: logicalState }));
        if (new URL(oldURL).hash !== url.hash)
          window.dispatchEvent(new HashChangeEvent('hashchange', { oldURL, newURL: url.href }));
      } catch {
        /* Reject paths outside this Host. */
      }
    } else if (data.type === 'reply' || data.type === 'error') {
      const finish = waiting.get(data.id);
      waiting.delete(data.id);
      finish?.(data);
    }
  };
  parent.postMessage({ type: 'astrion.ready', nonce }, relay, [channel.port2]);
})();
