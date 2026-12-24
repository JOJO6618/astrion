import assert from 'node:assert/strict';
import { BaseWindow, WebContentsView } from 'electron';
import { join } from 'node:path';
import { BrowserHost, POPOUT_ROUTE } from '../../desktop-electron/src/browser/host.js';

// Use both production preloads without bringing a window in front of the user.
export async function openManagement({ browser, host, run, wait }) {
  await run(`document.querySelector('.nb-more').click()`);
  await wait(() => run(`!!document.querySelector('.nb-menu > button:last-child')`), 'browser menu');
  await run(`document.querySelector('.nb-menu > button:last-child').click()`);
  await wait(() => run(`!!document.querySelector('.nb-permissions-link')`), 'browser settings');
  await run(`document.querySelector('.nb-permissions-link').click()`);
  await wait(() => run(`document.querySelectorAll('.nb-site-settings .ui-switch').length === 2 && document.querySelectorAll('.nb-site-settings .ui-select-trigger').length === 8`), 'global settings');
  assert.equal(host.active().url, 'astrion://browser/permissions');
  assert.equal(await run(`document.querySelector('.site-reset button').disabled`), true);
  assert.equal(await run(`document.querySelector('.site-reset').children.length`), 2);
  const sites = browser.profileFeatures(host.profile).sites;
  const switchSound = async (value, evaluate = run) => {
    await evaluate(`document.querySelector('.nb-site-settings .ui-switch').click()`);
    await wait(() => sites.policy.defaults.sound === value, 'global sound switch');
  };
  await switchSound('allow');
  assert.equal(await run(`document.querySelector('.site-reset button').disabled`), false);
  return switchSound;
}

export async function checkPopout({ browser, host, repo, wait, switchSound }) {
  const window = new BaseWindow({ show: false, width: 750, height: 610 });
  window.setOpacity(0.01);
  window.setIgnoreMouseEvents(true);
  window.showInactive();
  window.isFocused = () => true;
  const view = new WebContentsView({ webPreferences: {
    preload: join(repo, 'desktop-electron/src/preload-browser-window.cjs'), contextIsolation: true, sandbox: true
  } });
  window.contentView.addChildView(view);
  view.setBounds({ x: 0, y: 0, width: 750, height: 610 });
  const popout = new BrowserHost(browser, { kind: 'popout', window, view, owner: host.owner, profile: host.profile });
  browser.popouts.set(host.owner, popout);
  browser.watchHost(popout);
  browser.publish();
  const run = js => view.webContents.executeJavaScript(js);
  try {
    await view.webContents.loadURL(browser.origin + POPOUT_ROUTE + '?mode=agent&workspace=fixture&conversation=fixture');
    await wait(() => run(`!!document.querySelector('.nb-site-settings .ui-switch')`), 'popout website settings');
    assert.equal(browser.snapshot(host).siteSettings, undefined);
    assert.equal(await run(`document.querySelector('.nb-site-settings .ui-switch').getAttribute('aria-checked')`), 'true');
    await switchSound('block', run);
  } finally {
    browser.undock(popout);
    view.webContents.close();
    window.destroy();
  }
}

export async function checkResets({ run, wait, sites, site, wc, peer }) {
  const dialog = () => run(`!!document.querySelector('.ui-dialog-button.is-primary')`);
  const reset = async (index, confirm) => {
    await run(`document.querySelectorAll('.site-reset button')[${index}].click()`);
    await wait(dialog, 'reset confirmation');
    await run(`document.querySelector('.ui-dialog-button.is-${confirm ? 'primary' : 'quiet'}').click()`);
    await wait(async () => !(await dialog()), 'reset closed');
  };
  await wait(() => run(`!!document.querySelector('.site-entry')`), 'exception list');
  await reset(0, false);
  assert.equal(sites.policy.defaults.sound, 'allow');
  await reset(0, true);
  assert.equal(sites.policy.defaults.sound, 'block');
  assert.equal(sites.policy.sites[site].geolocation, 'block');
  assert.ok(wc.isAudioMuted() && peer.view.webContents.isAudioMuted());
  assert.equal(await run(`document.querySelector('.site-reset button').disabled`), true);
  await run(`document.querySelector('.site-entry').click()`);
  await wait(() => run(`document.querySelectorAll('.site-reset button').length === 2`), 'expanded site');
  await reset(1, true);
  await wait(() => !sites.policy.sites[site], 'site reset');
  assert.equal(await run(`!!document.querySelector('.site-entry')`), false);
}
