// Keep file: opaque to the page. Intercept at the Chromium protocol layer,
// including subresources which Playwright's HTTP routing cannot protect.
import { TabDriver } from '../../desktop-electron/src/browser/ai/driver.js';

const validBase = /^http:\/\/127\.0\.0\.1:\d{1,5}\/[a-f0-9]{32}\/$/;
const key = (url) => TabDriver.fileKey(url);

export function createFileAccess() {
  const grants = new Map();
  const sessions = new WeakMap();
  function authorize(owner, payload) {
    if (!payload.file_urls?.length || !validBase.test(payload.file_resource_base)) {
      grants.delete(owner);
      return;
    }
    grants.set(owner, {
      base: payload.file_resource_base,
      documents: new Set(payload.file_urls.map(key))
    });
  }
  async function attach(tab, page) {
    const session = await page.context().newCDPSession(page);
    sessions.set(tab, session);
    const { frameTree } = await session.send('Page.getFrameTree');
    const mainFrame = frameTree.frame.id;
    session.on('Fetch.requestPaused', (event) => {
      const { requestId, request, resourceType, frameId } = event;
      const block = () =>
        session
          .send('Fetch.failRequest', { requestId, errorReason: 'AccessDenied' })
          .catch(() => {});
      void (async () => {
        const grant = grants.get(tab.owner);
        if (!grant || !['GET', 'HEAD'].includes(request.method)) return block();
        const url = new URL(request.url);
        if (
          url.protocol !== 'file:' ||
          url.host ||
          !url.pathname.startsWith('/') ||
          url.pathname.startsWith('//')
        )
          return block();
        if (resourceType === 'Document') {
          if (frameId !== mainFrame || !grant.documents.has(key(url.href))) return block();
        } else if (
          frameId !== mainFrame ||
          !page.url().startsWith('file:') ||
          !grant.documents.has(key(page.url()))
        ) {
          return block();
        }
        const response = await fetch(grant.base + url.pathname.slice(1), {
          method: request.method,
          redirect: 'error',
          signal: AbortSignal.timeout(10000)
        });
        if (!response.ok) return block();
        const body = Buffer.from(await response.arrayBuffer()).toString('base64');
        if (sessions.get(tab) !== session || grants.get(tab.owner)?.base !== grant.base)
          return block();
        return session.send('Fetch.fulfillRequest', {
          requestId,
          responseCode: 200,
          body,
          responseHeaders: [
            {
              name: 'Content-Type',
              value: response.headers.get('content-type') || 'application/octet-stream'
            },
            { name: 'Cache-Control', value: 'no-store' },
            { name: 'X-Content-Type-Options', value: 'nosniff' }
          ]
        });
      })().catch(block);
    });
    await session.send('Fetch.enable', { patterns: [{ urlPattern: 'file://*' }] });
  }
  return {
    authorize,
    attach,
    remove(tab) {
      sessions.delete(tab);
    },
    release(owner) {
      grants.delete(owner);
    },
    navigation(tab, url) {
      if (/^file:/i.test(url) && !grants.get(tab.owner)?.documents.has(key(url)))
        throw new Error('unapproved file');
      return url;
    },
    original(_tab, url) {
      return url;
    },
    async route(route) {
      if (!route.request().url().startsWith('file:')) return false;
      // Fail closed if another interception layer sees a file before CDP.
      await route.abort('blockedbyclient');
      return true;
    }
  };
}
