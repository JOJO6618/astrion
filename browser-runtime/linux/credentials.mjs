import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createConnection } from 'node:net';
import { BrowserToolError } from '../../desktop-electron/src/browser/ai/driver.js';

const preload = readFileSync(
  new URL('../../desktop-electron/src/browser/passwords/page-preload.cjs', import.meta.url),
  'utf8'
);
const worldName = 'astrion-vault-' + randomUUID();
const binding = 'astrionForm_' + randomUUID().replaceAll('-', '');
const source = `((require, process) => {${preload}\n})(() => ({ipcRenderer:{
  send: (_, value) => globalThis[${JSON.stringify(binding)}](JSON.stringify(value)),
  on: (_, receive) => {globalThis.receiveLogin = value => receive(null, value)}
}}), {isMainFrame: window === window.top});`;

function originOf(url) {
  try {
    const parsed = new URL(url);
    if (['https:', 'http:'].includes(parsed.protocol) && !parsed.username && !parsed.password)
      return parsed.origin;
  } catch {
    /* Not a web document. */
  }
  return null;
}
const locked = () =>
  new BrowserToolError('vault_locked', '密码库服务不可用，请检查 Linux 浏览器安装状态。');

function request(socket, payload) {
  return new Promise((resolve, reject) => {
    const client = createConnection(socket);
    const chunks = [];
    let length = 0;
    const fail = () => {
      client.destroy();
      reject(locked());
    };
    client.setTimeout(5000, fail);
    client.once('error', fail);
    client.once('connect', () => client.write(JSON.stringify(payload) + '\n'));
    client.on('data', (chunk) => {
      length += chunk.length;
      if (length > 12 * 1024 * 1024) return fail();
      chunks.push(chunk);
      if (chunk.at(-1) !== 10) return;
      try {
        const data = JSON.parse(Buffer.concat(chunks));
        if (!data.success)
          reject(
            new BrowserToolError(data.code || 'vault_error', data.error || '密码库操作失败。')
          );
        else resolve(data);
      } catch {
        fail();
      }
      client.destroy();
    });
    client.once('end', fail);
  });
}

export function createCredentials(socket) {
  const send = (payload) => request(socket, payload);
  const sessions = new WeakMap();
  const prompts = new Map();
  const recent = new WeakMap();
  function dismiss(owner) {
    clearTimeout(prompts.get(owner)?.timer);
    prompts.delete(owner);
  }
  async function onSignal(tab, state, event) {
    if (
      event.name !== binding ||
      event.executionContextId !== state.context ||
      event.payload.length > 65536
    )
      return;
    const data = JSON.parse(event.payload);
    const origin = originOf(data.url);
    if (
      !origin ||
      data.url !== tab.page.url() ||
      originOf(data.action) !== origin ||
      !data.documentToken ||
      !data.formToken
    )
      return;
    if (data.kind === 'form') {
      state.form = data.allowFill && !data.hasPassword ? data : null;
      if (state.form) recent.delete(tab);
      return;
    }
    if (
      data.kind !== 'submitted' ||
      !data.password ||
      typeof data.username !== 'string' ||
      !state.allowSave
    )
      return;
    if (!(await send({ action: 'settings' })).settings.save) return;
    const found = (await send({ action: 'matches', origin })).records.find(
      (row) => row.username === data.username
    );
    if (
      found &&
      (await send({ action: 'fill', id: found.id, origin })).account.password === data.password
    )
      return;
    if (sessions.get(tab) !== state || !state.allowSave) return;
    dismiss(tab.owner);
    const id = randomUUID();
    const timer = setTimeout(() => dismiss(tab.owner), 120000);
    timer.unref();
    prompts.set(tab.owner, {
      id,
      tab,
      origin,
      username: data.username,
      password: data.password,
      found,
      timer
    });
  }
  async function attach(tab, page) {
    const session = await page.context().newCDPSession(page);
    const state = { session, context: 0, form: null, allowSave: false };
    sessions.set(tab, state);
    await session.send('Page.enable');
    const { frameTree } = await session.send('Page.getFrameTree');
    session.on('Runtime.executionContextCreated', ({ context }) => {
      if (
        context.name === worldName &&
        context.auxData?.frameId === frameTree.frame.id &&
        context.auxData?.isDefault === false
      ) {
        state.context = context.id;
        state.form = null;
      }
    });
    session.on('Runtime.executionContextDestroyed', (e) => {
      if (state.context === e.executionContextId) {
        state.context = 0;
        state.form = null;
      }
    });
    session.on('Runtime.executionContextsCleared', () => {
      state.context = 0;
      state.form = null;
    });
    session.on('Runtime.bindingCalled', (event) => {
      void onSignal(tab, state, event).catch(() => {});
    });
    await session.send('Runtime.enable');
    await session.send('Runtime.addBinding', { name: binding, executionContextName: worldName });
    await session.send('Page.addScriptToEvaluateOnNewDocument', { worldName, source });
  }
  async function fillSavedLogin({ tab, args, origin, payload, fill }) {
    if (payload.approved_url && originOf(payload.approved_url) !== origin)
      throw new BrowserToolError('site_not_approved', '登录页面来源已变化。');
    const { records } = await send({ action: 'matches', origin });
    if (!records.length)
      throw new BrowserToolError(
        'no_saved_login',
        '该网站尚未保存账号，请在设置的浏览器分区添加。'
      );
    const match = args.username
      ? records.find((row) => row.username === args.username)
      : records.length === 1 && records[0];
    if (!match)
      throw new BrowserToolError(
        'choose_account',
        '请指定已保存的账号。可选账号为 ' +
          records
            .map((row) => row.username)
            .join('、')
            .slice(0, 1000)
      );
    const { account } = await send({ action: 'fill', id: match.id, origin });
    if (account.origin !== origin || account.username !== match.username || !sessions.has(tab))
      throw locked();
    const autoUsername =
      !args.username_target && (await send({ action: 'settings' })).settings.autofill;
    await fill({ ...account, autoUsername });
    recent.set(tab, origin);
    return { username: account.username };
  }
  async function manage(input) {
    if (input.action === 'list') {
      try {
        const { records } = await send({ action: 'list' });
        const { settings } = await send({ action: 'settings' });
        return { success: true, vaultAvailable: true, records, settings };
      } catch {
        return {
          success: true,
          vaultAvailable: false,
          records: [],
          settings: { save: false, autofill: false }
        };
      }
    }
    if (!['save', 'settings', 'remove'].includes(input.action)) throw locked();
    if (input.action === 'save') {
      const origin = originOf(input.origin);
      if (!origin || !input.password)
        throw new BrowserToolError('invalid_argument', '请填写有效网站地址和密码。');
      input = { ...input, origin };
    }
    await send(input);
    return { success: true };
  }
  async function decision(owner, action, id) {
    const row = prompts.get(owner);
    if (action === 'prompt')
      return {
        success: true,
        prompt: row
          ? { id: row.id, username: row.username, origin: row.origin, update: !!row.found }
          : null
      };
    if (!row || row.id !== id || row.busy)
      throw new BrowserToolError('prompt_expired', '保存密码提示已过期。');
    if (action === 'accept') {
      row.busy = true;
      try {
        await manage({
          action: 'save',
          origin: row.origin,
          username: row.username,
          password: row.password,
          id: row.found?.id,
          expectedUpdatedAt: row.found?.updatedAt
        });
      } finally {
        row.busy = false;
      }
    }
    if (prompts.get(owner) === row) dismiss(owner);
    return { success: true };
  }
  return {
    attach,
    fillSavedLogin,
    manage,
    decision,
    release: dismiss,
    hasPrompt: (owner) => prompts.has(owner),
    prepare(tab, payload) {
      const state = sessions.get(tab);
      if (state)
        state.allowSave =
          !payload.identity.remote &&
          payload.allow_save === true &&
          ['click', 'type', 'fill_form', 'press_key'].includes(payload.op);
    },
    async hint(tab) {
      const state = sessions.get(tab);
      const origin = originOf(tab.page.url());
      if (
        !origin ||
        !state?.form ||
        state.form.url !== tab.page.url() ||
        recent.get(tab) === origin
      )
        return false;
      try {
        if (!(await send({ action: 'settings' })).settings.autofill) return false;
        return (await send({ action: 'matches', origin })).records.length > 0;
      } catch {
        return false;
      }
    },
    remove(tab) {
      sessions.delete(tab);
      if (prompts.get(tab.owner)?.tab === tab) dismiss(tab.owner);
    }
  };
}
