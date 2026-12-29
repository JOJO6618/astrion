(() => {
  'use strict';
  let current = [/*REPLY_DATA*/][0];
  const frame = document.querySelector('iframe');
  const pipe = new MessageChannel();
  let ready = false;

  function resize() {
    if (!current.ratio) {
      // A recycled platform view may have a zero-sized host until first paint.
      // Lay out the sandbox at the actual Flutter column width even offscreen.
      if (current.width > 0) frame.style.width = `${current.width}px`;
      return;
    }
    const scale = Math.min(innerWidth / 620, innerHeight * current.ratio / 620);
    frame.style.width = '620px';
    frame.style.height = `${620 / current.ratio}px`;
    frame.style.transform = `translate(${Math.max(0, (innerWidth - 620 * scale) / 2)}px,${Math.max(0, (innerHeight - 620 * scale / current.ratio) / 2)}px) scale(${scale})`;
  }
  function send() {
    resize();
    frame.style.pointerEvents = current.closed === false ? 'none' : 'auto';
    if (ready) pipe.port1.postMessage(current);
  }
  // Only the packaged shell receives the native update. The message is UTF-8
  // JSON, never interpolated as markup or JavaScript in this document.
  window.astrionUpdate = encoded => {
    const bytes = Uint8Array.from(atob(encoded), char => char.charCodeAt(0));
    const next = JSON.parse(new TextDecoder().decode(bytes));
    if (next.nonce !== current.nonce || !Number.isSafeInteger(next.id) || next.id <= current.id) return;
    current = next;
    send();
  };
  addEventListener('resize', resize);
  pipe.port1.onmessage = ({data}) => {
    if (data.id !== current.id || !Number.isFinite(data.height)) return;
    if (!current.ratio && (!Number.isFinite(data.width) || data.width <= 0 ||
        (current.width > 0 && Math.abs(data.width - current.width) > 1))) return;
    const height = Math.max(24, Math.min(4096, Math.ceil(data.height)));
    document.title = `astrion-${data.id}-${height}`;
  };
  addEventListener('message', event => {
    if (ready || event.source !== frame.contentWindow || event.data !== current.nonce) return;
    ready = true;
    frame.contentWindow.postMessage(current.nonce, '*', [pipe.port2]);
    send();
  });

  // Everything from here through the end of the child function runs in the
  // opaque sandbox. It owns its DOM, and can report only numeric dimensions.
  function child() {
    const nonce = document.currentScript.nonce;
    let revision = -1, previous, ran = false;
    let port;
    function report() {
      if (revision < 0) return;
      const body = document.body;
      const rect = body.getBoundingClientRect();
      port.postMessage({id: revision, width: rect.width > 0 ? innerWidth : 0,
        height: Math.max(body.scrollHeight, rect.height)});
    }
    function patch(parentNode, incoming) {
      let cursor = parentNode.firstChild;
      for (const next of Array.from(incoming.childNodes)) {
        if (next.nodeType === 1 && next.id && next.id !== cursor?.id) {
          const match = Array.from(parentNode.children).find(n => n.id === next.id);
          if (match) cursor = parentNode.insertBefore(match, cursor);
        }
        if (!cursor) {
          parentNode.appendChild(next);
          continue;
        }
        const after = cursor.nextSibling;
        if (cursor.nodeType !== next.nodeType || cursor.nodeName !== next.nodeName ||
            cursor.namespaceURI !== next.namespaceURI || cursor.id !== next.id) {
          cursor.replaceWith(next);
        } else if (cursor.nodeType === 1) {
          for (const attr of Array.from(cursor.attributes)) {
            if (!next.hasAttribute(attr.name)) cursor.removeAttribute(attr.name);
          }
          for (const attr of Array.from(next.attributes)) {
            if (cursor.getAttribute(attr.name) !== attr.value) {
              if (attr.namespaceURI) cursor.setAttributeNS(attr.namespaceURI, attr.name, attr.value);
              else cursor.setAttribute(attr.name, attr.value);
            }
          }
          patch(cursor, next);
        } else if (cursor.nodeValue !== next.nodeValue) {
          cursor.nodeValue = next.nodeValue;
        }
        cursor = after;
      }
      while (cursor) {
        const after = cursor.nextSibling;
        cursor.remove();
        cursor = after;
      }
    }
    function run(code, type, element) {
      const script = document.createElement('script');
      script.nonce = nonce;
      if (type) script.type = type;
      if (element) script.targetNode = element;
      script.textContent = code;
      document.body.appendChild(script);
    }
    function update(data) {
      if (data.id <= revision) return;
      revision = data.id;
      const root = document.documentElement;
      root.style.colorScheme = data.dark ? 'dark' : 'light';
      for (const [name, value] of Object.entries(data.colors)) {
        root.style.setProperty(`--ui-${name}`, value);
      }
      const closed = data.closed !== false;
      const execute = closed && data.scripts && !ran;
      document.body.inert = !closed;
      if (!ran && (previous !== data.body || execute)) {
        // Template descendants are inert. CSP additionally denies all scripts
        // apart from the boot script and explicit closed-card activation.
        const template = document.createElement('template');
        template.innerHTML = data.body;
        const fragment = template.content;
        const scripts = [], handlers = [];
        fragment.querySelectorAll('base,meta,link,iframe,frame,object,embed,noscript,template').forEach(n => n.remove());
        fragment.querySelectorAll('script').forEach(node => {
          const type = (node.getAttribute('type') || '').trim().toLowerCase();
          if (execute && !node.hasAttribute('src') && ['', 'module', 'text/javascript', 'application/javascript'].includes(type)) {
            scripts.push([node.textContent, type]);
          }
          if (type !== 'application/json') node.remove();
        });
        fragment.querySelectorAll('*').forEach((node, index) => {
          node.removeAttribute('data-astrion-handler');
          for (const attr of Array.from(node.attributes)) {
            const name = attr.name.toLowerCase();
            if (/^on/.test(name)) {
              if (execute && /^on[a-z]+$/.test(name)) {
                node.setAttribute('data-astrion-handler', String(index));
                handlers.push([index, name, attr.value]);
              }
              node.removeAttribute(attr.name);
            } else if (['nonce', 'srcdoc', 'autofocus'].includes(name) ||
                       /^javascript:/i.test(attr.value.replace(/[\u0000-\u0020]/g, ''))) {
              node.removeAttribute(attr.name);
            }
          }
        });
        patch(document.body, fragment);
        previous = data.body;
        if (execute) {
          ran = true;
          for (const [index, name, code] of handlers) {
            const node = document.querySelector(`[data-astrion-handler="${index}"]`);
            if (node) run(`document.currentScript.targetNode.${name} = function(event){\n${code}\n}`, '', node);
          }
          for (const [code, type] of scripts) run(code, type);
        }
      }
      dispatchEvent(new Event('astrion-ui-environment-change'));
      report();
    }
    addEventListener('message', event => {
      if (port || event.source !== parent || event.data !== nonce || !event.ports.length) return;
      port = event.ports[0];
      port.onmessage = message => update(message.data);
      if (window.ResizeObserver) new ResizeObserver(report).observe(document.body);
      addEventListener('resize', report);
      document.addEventListener('load', report, true);
    });
    parent.postMessage(nonce, '*');
  }

  const csp = `default-src 'none'; script-src 'nonce-${current.nonce}'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; frame-src 'none'; connect-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; worker-src 'none'`;
  const styles = `*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}html,body{margin:0;padding:0;background:transparent;color:var(--ui-text);font:16px/1.5 -apple-system,system-ui,sans-serif;overflow-wrap:anywhere}body{display:flow-root}${current.ratio ? 'html,body{height:100%;overflow:hidden}' : ''}img,svg,canvas{max-width:100%}input,button{font:inherit}`;
  const head = `<meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}"><meta name="viewport" content="width=device-width, initial-scale=1"><style>${styles}</style>`;
  frame.srcdoc = `<!doctype html>${head}<body><script nonce="${current.nonce}">(${child.toString()})()<\/script></body>`;
  send();
})();
