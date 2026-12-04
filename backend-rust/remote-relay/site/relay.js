const el = (id) => document.getElementById(id);
let registration = false;
let busy = false;
async function request(path, body) {
  const response = await fetch(
    path,
    body === undefined
      ? { cache: 'no-store' }
      : {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify(body),
          cache: 'no-store'
        }
  );
  const value = await response.json();
  if (!response.ok)
    throw Object.assign(new Error(value.error || `HTTP ${response.status}`), {
      status: response.status
    });
  return value;
}
function handle(action) {
  return async (event) => {
    event.preventDefault();
    if (busy) return;
    busy = true;
    el('feedback').textContent = '';
    try {
      await action();
    } catch (error) {
      el('feedback').textContent = error.message;
    } finally {
      busy = false;
    }
  };
}
function showUser(user) {
  el('account').hidden = !!user;
  el('dashboard').hidden = el('logout').hidden = !user;
  el('devices').replaceChildren();
  if (!user) {
    registration = false;
    setMode();
    el('password').value = '';
    el('invite').value = '';
    el('issued').value = '';
    el('issued-label').hidden = true;
    return;
  }
  el('new-invite').hidden = !user.admin;
  if (!user.devices.length) el('devices').textContent = '还没有配对设备';
  for (const d of user.devices) {
    const li = document.createElement('li'),
      text = document.createElement('div'),
      detail = document.createElement('small');
    text.textContent = d.name;
    detail.textContent = `${d.approved ? (d.online ? '在线' : '离线') : '在设备上核对指纹后确认'} · ${d.fingerprint}`;
    text.append(detail);
    li.append(text);
    function button(label, action) {
      const b = document.createElement('button');
      b.textContent = label;
      b.onclick = handle(action);
      li.append(b);
      return b;
    }
    if (!d.approved)
      button('确认配对', async () => {
        await request(`/api/devices/${d.id}/approve`, {});
        await refresh();
      });
    if (d.approved && d.online && d.kind === 'host') {
      button('打开 Astrion', async () => {
        const result = await request(`/api/devices/${d.id}/open`, {});
        const target = new URL(result.url);
        if (
          target.origin !== location.origin || target.username || target.password || target.search ||
          target.pathname !== `/d/${d.id}/.astrion/open` || !/^#[A-Za-z0-9_-]{43}$/.test(target.hash)
        ) {
          throw new Error('中转返回的设备地址无效');
        }
        location.assign(target.href);
      });
    }
    const revoke = button('撤销', async () => {
      if (revoke.textContent !== '确认撤销') {
        revoke.textContent = '确认撤销';
        return;
      }
      await request(`/api/devices/${d.id}/revoke`, {});
      await refresh();
    });
    el('devices').append(li);
  }
}
async function refresh() {
  try {
    showUser(await request('/api/me'));
  } catch (error) {
    if (error.status !== 401) throw error;
    showUser(null);
  }
}
function setMode() {
  el('form-title').textContent = registration ? '注册账号' : '登录中转';
  el('invite-label').hidden = !registration;
  el('invite').required = registration;
  el('password').autocomplete = registration ? 'new-password' : 'current-password';
  el('password-action').textContent = registration ? '用密码注册' : '用密码登录';
  el('passkey').textContent = registration ? '用通行密钥注册' : '用通行密钥登录';
  el('mode').textContent = registration ? '返回登录' : '使用邀请码注册';
}
function account() {
  const data = { name: el('name').value };
  if (registration) data.invite = el('invite').value.trim();
  return data;
}
const bytes = (encoded) =>
  Uint8Array.from(atob(encoded.replace(/-/g, '+').replace(/_/g, '/')), (char) =>
    char.charCodeAt(0)
  );
function encode(buffer) {
  if (!buffer) return null;
  return btoa(Array.from(new Uint8Array(buffer), (b) => String.fromCharCode(b)).join(''))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');
}
el('mode').onclick = () => {
  registration = !registration;
  setMode();
};
el('auth-form').onsubmit = handle(async () => {
  await request('/api/account/password', { ...account(), password: el('password').value });
  el('password').value = '';
  el('invite').value = '';
  await refresh();
});
el('passkey').onclick = handle(async () => {
  if (!window.PublicKeyCredential) throw new Error('当前浏览器可使用账号密码登录');
  const { flow, options } = await request('/api/account/passkey/begin', account());
  const key = options.publicKey;
  key.challenge = bytes(key.challenge);
  if (key.user) key.user.id = bytes(key.user.id);
  for (const item of [...(key.allowCredentials || []), ...(key.excludeCredentials || [])])
    item.id = bytes(item.id);
  const value = registration
    ? await navigator.credentials.create({ publicKey: key })
    : await navigator.credentials.get({ publicKey: key });
  const response = { clientDataJSON: encode(value.response.clientDataJSON) };
  for (const field of ['attestationObject', 'authenticatorData', 'signature', 'userHandle']) {
    if (value.response[field] != null) response[field] = encode(value.response[field]);
  }
  if (value.response.getTransports) response.transports = value.response.getTransports();
  await request('/api/account/passkey/finish', {
    flow,
    credential: {
      id: value.id,
      rawId: encode(value.rawId),
      type: value.type,
      response,
      extensions: value.getClientExtensionResults()
    }
  });
  el('invite').value = '';
  await refresh();
});
for (const [id, path, label] of [
  ['new-device', 'enrollments', '设备配对码（5 分钟内有效）'],
  ['new-invite', 'invites', '注册邀请码（24 小时内有效）']
]) {
  el(id).onclick = handle(async () => {
    const data = await request(`/api/${path}`, {});
    el('issued').value = data.code;
    el('issued-label').hidden = false;
    el('issued-name').textContent = label;
    el('issued').select();
  });
}
el('refresh').onclick = handle(refresh);
el('logout').onclick = handle(async () => {
  await request('/api/account/logout', {});
  showUser(null);
});
setMode();
refresh().catch((error) => {
  el('feedback').textContent = error.message;
});
