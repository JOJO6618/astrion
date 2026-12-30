// Private stdin/stdout protocol. Chromium is launched only for the first page
// operation. Never send diagnostics, raw exceptions or vault records to stdout.
import { mkdir, lstat, chmod } from 'node:fs/promises';
import { createInterface } from 'node:readline';
import { chromium } from 'playwright-core';
import { aiOwner } from '../../desktop-electron/src/browser/ai/controller.js';
import { BrowserToolError } from '../../desktop-electron/src/browser/ai/driver.js';
import { createCredentials } from './credentials.mjs';
import { createFileAccess } from './files.mjs';
import { createManager } from './manager.mjs';

const [executablePath, profileDir, socket, hostPort] = process.argv.slice(2);
process.umask(0o077);
const credentials = createCredentials(socket);
const files = createFileAccess();
const owners = new Map();
const pending = new Map();
let running,
  launching,
  closing,
  stopping = false;
async function browser() {
  if (closing) await closing;
  if (running && !running.isClosed()) return running;
  if (!launching) {
    launching = (async () => {
      await mkdir(profileDir, { recursive: true, mode: 0o700 });
      const stat = await lstat(profileDir);
      if (!stat.isDirectory() || stat.uid !== process.getuid()) throw new Error('invalid profile');
      await chmod(profileDir, 0o700);
      running = await createManager({
        chromium,
        executablePath,
        profileDir,
        credentials,
        files,
        hostPort
      });
      return running;
    })().finally(() => {
      launching = null;
    });
  }
  return launching;
}
async function release(owner) {
  for (const [id, item] of pending) if (item.owner === owner) cancel(id);
  credentials.release(owner);
  files.release(owner);
  owners.delete(owner);
  if (running && !running.isClosed()) await running.release(owner);
}
function cancel(id) {
  const item = pending.get(id);
  if (item) item.cancelled = true;
  running?.ai.cancel(id);
  return !!item;
}
async function dispatch(operation, payload) {
  if (operation === 'vault') return credentials.manage(payload);
  if (operation === 'cancel') return { success: true, cancelled: cancel(payload.call_id) };
  if (operation === 'retention') {
    const active = new Set(payload.active.map((identity) => aiOwner(identity).owner));
    for (const item of pending.values()) active.add(item.owner);
    const groups = [...owners]
      .filter(([, entry]) => !entry.remote)
      .sort((a, b) => a[1].seen - b[1].seen);
    let count = groups.length;
    for (const [id, entry] of groups) {
      if (
        active.has(id) ||
        owners.get(id) !== entry ||
        credentials.hasPrompt(id) ||
        running?.hasDownload(id)
      )
        continue;
      if (count > 3 || Date.now() - entry.seen > 1800000) {
        await release(id);
        count--;
      }
    }
    return { success: true };
  }
  const { owner } = aiOwner(payload.identity);
  if (operation === 'release') {
    await release(owner);
    return { success: true };
  }
  if (['prompt', 'accept', 'dismiss'].includes(operation))
    return credentials.decision(owner, operation, payload.id);
  if (operation !== 'call' || !payload.call_id || pending.has(payload.call_id))
    throw new Error('invalid operation');
  const item = { owner, cancelled: false };
  pending.set(payload.call_id, item);
  owners.set(owner, { seen: Date.now(), remote: payload.identity.remote === true });
  try {
    const { ai } = await browser();
    if (item.cancelled) throw new BrowserToolError('cancelled', '已取消。');
    // A preflight is only visible to the trusted Rust approval layer. It must
    // not read the document or grant access to a previously opened file.
    if (payload.op === 'site') {
      const tab = ai.current(owner, payload.args?.tab_id);
      const url = tab.view.webContents.getURL();
      return {
        success: true,
        site: ai.approvalSite(url),
        url,
        tab: ai.tabInfo(owner, tab),
        dialog: ai.drivers.get(tab.id)?.dialog || null
      };
    }
    files.authorize(owner, payload);
    if (ai.ownerTabs(owner).length && payload.op !== 'tabs' && payload.op !== 'downloads') {
      credentials.prepare(ai.current(owner, payload.args?.tab_id), payload);
    }
    const result = await ai.call(payload);
    if (
      !payload.identity.remote &&
      result.success &&
      !result.dialog &&
      ['navigate', 'snapshot', 'wait_for'].includes(payload.op)
    ) {
      const tab = ai.ownerTabs(owner).find((t) => ai.shortId(owner, t) === result.tab?.id);
      if (tab && (await credentials.hint(tab))) {
        result.notes = [
          ...(result.notes || []),
          '检测到可填充的登录表单。仅在用户明确授权登录后调用 fill_saved_login。'
        ];
      }
    }
    return result;
  } finally {
    pending.delete(payload.call_id);
    if (owners.has(owner))
      owners.set(owner, { seen: Date.now(), remote: payload.identity.remote === true });
  }
}
function reply(id, result) {
  if (!stopping) process.stdout.write(JSON.stringify({ id, result }) + '\n');
}
const input = createInterface({ input: process.stdin, crlfDelay: Infinity });
input.on('line', (line) => {
  if (line.length > 2 * 1024 * 1024) return void stop();
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    return void stop();
  }
  const { id, operation, payload } = message;
  void dispatch(operation, payload)
    .then((result) => reply(id, result))
    .catch((error) => {
      if (error instanceof BrowserToolError)
        reply(id, { success: false, code: error.code, error: error.message, ...error.extra });
      else if (error?.name === 'AbortError')
        reply(id, { success: false, code: 'cancelled', error: '已取消。' });
      else
        reply(id, {
          success: false,
          code: 'browser_unavailable',
          error: '浏览器操作失败。请检查浏览器安装状态和网页是否可用。'
        });
    });
});
async function closeBrowser() {
  if (!closing && running) {
    const current = running;
    running = null;
    closing = current
      .close()
      .catch(() => {})
      .finally(() => {
        closing = null;
      });
  }
  await closing;
}
setInterval(() => {
  // Rust knows about active tasks between tool calls. Its retention request
  // selects idle owners. Remote sessions use their existing lease protocol.
  if (!owners.size && !pending.size && !launching) void closeBrowser();
}, 60000).unref();
async function stop() {
  if (stopping) return;
  stopping = true;
  const force = setTimeout(() => process.exit(1), 3500);
  force.unref();
  for (const id of pending.keys()) cancel(id);
  await launching?.catch(() => {});
  await closeBrowser();
  process.exit(0);
}
input.once('close', stop);
process.once('SIGTERM', stop);
process.once('SIGINT', stop);
