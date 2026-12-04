// Chromium exercises the real Relay UI and WebAuthn ceremonies. The isolated
// browser's test origin is routed to a loopback Relay; TLS is covered in mobile_web_e2e.py.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtemp, rm } from 'node:fs/promises';
import http from 'node:http';
import net from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright';

const binary = process.env.ASTRION_RELAY_BIN || fileURLToPath(new URL('../../backend-rust/target/debug/astrion-relay', import.meta.url));
const origin = 'https://relay.example.test';
const data = await mkdtemp(join(tmpdir(), 'astrion-webauthn-'));
let relay;
let browser;
try {
  const reserved = net.createServer().listen(0, '127.0.0.1');
  await once(reserved, 'listening');
  const { port } = reserved.address();
  await new Promise(resolve => reserved.close(resolve));
  const invite = execFileSync(binary, ['bootstrap', data], { encoding: 'utf8' }).trim();
  relay = spawn(binary, ['serve', data, origin, String(port)], { stdio: 'ignore' });
  const fetchRelay = (path, method, headers, body) => new Promise((resolve, reject) => {
    const req = http.request({ hostname: '127.0.0.1', port, path, method, headers: { ...headers, host: 'relay.example.test' } }, res => {
      const chunks = [];
      res.on('data', part => chunks.push(part));
      res.on('error', reject);
      res.on('end', () => resolve({ status: res.statusCode, headers: Object.fromEntries(Object.entries(res.headers).map(([k,v]) => [k, Array.isArray(v) ? v.join('\n') : v])), body: Buffer.concat(chunks) }));
    });
    req.on('error', reject);
    req.end(body);
  });
  for (let attempt = 0; ; attempt++) {
    try { assert.equal((await fetchRelay('/', 'GET', {})).status, 200); break; }
    catch (err) { if (attempt >= 50 || relay.exitCode !== null) throw err; await delay(100); }
  }
  browser = await chromium.launch({ channel: 'chrome', headless: true, chromiumSandbox: true });
  const context = await browser.newContext({ viewport: { width: 412, height: 840 }, serviceWorkers: 'block' });
  await context.route('**/*', async route => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.origin !== origin) { await route.abort(); return; }
    const response = await fetchRelay(url.pathname + url.search, request.method(), await request.allHeaders(), request.postDataBuffer());
    await route.fulfill(response);
  });
  const page = await context.newPage();
  const cdp = await context.newCDPSession(page);
  await cdp.send('WebAuthn.enable');
  await cdp.send('WebAuthn.addVirtualAuthenticator', {options: {
    protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true,
    isUserVerified: true, automaticPresenceSimulation: true
  }});
  await page.goto(origin);
  await page.getByRole('button', { name: '使用邀请码注册' }).click();
  await page.getByLabel('账号', { exact: true }).fill('passkey-test');
  await page.getByLabel('邀请码', { exact: true }).fill(invite);
  await page.getByRole('button', { name: '用通行密钥注册' }).click();
  await page.getByRole('heading', { name: '我的设备' }).waitFor();
  await page.getByRole('button', { name: '退出账号' }).click();
  await page.getByRole('heading', { name: '登录中转' }).waitFor();
  await page.getByLabel('账号', { exact: true }).fill('passkey-test');
  await page.getByRole('button', { name: '用通行密钥登录' }).click();
  await page.getByRole('heading', { name: '我的设备' }).waitFor();
  await page.getByRole('button', { name: '生成设备配对码' }).click();
  await page.getByLabel(/设备配对码/).waitFor();
  console.log('PASS Chromium registered a passkey-only account, signed out, signed back in and opened device pairing.');
} finally {
  try { await browser?.close(); } finally {
    if (relay && relay.exitCode === null) { const exit = once(relay, 'exit'); relay.kill('SIGINT'); await exit; }
    await rm(data, { recursive: true, force: true });
  }
}
