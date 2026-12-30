import { createApp, nextTick } from 'vue';
import { createPinia } from 'pinia';
import Strip from '../../static/src/components/chrome/ConversationTabStrip.vue';
import '../../static/src/styles/chrome.scss';
import { requests, useConversationTabsStore } from './fixture.js';

const mount = document.querySelector('#fixture');
const results = document.querySelector('#results');
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let passed = 0;
const report = (message) => {
  results.textContent += message + '\n';
  document.title = `桌面标签 · ${passed} 项通过 · ${message.split('\n')[0]}`;
};
const check = (value, message) => {
  if (!value) throw new Error(message);
  passed++;
  report(`PASS ${message}`);
};
let app;
function setup(keys, active, width = 767) {
  app?.unmount();
  requests.length = 0;
  mount.style.width = `${width}px`;
  app = createApp(Strip).use(createPinia());
  const store = useConversationTabsStore();
  store.tabs = Array.from(keys, (key) => ({ key, title: key, kind: key === 'N' ? 'new' : 'conv' }));
  store.activeKey = active;
  app.mount(mount);
  return mount.querySelector('.tabs');
}
const tab = (key) => mount.querySelector(`[data-key="${key}"]`);
const button = (key) => tab(key)?.querySelector('.tab-close');
function point(key) {
  const rect = button(key).getBoundingClientRect();
  return [rect.left + rect.width / 2, rect.top + rect.height / 2];
}
const hit = (at) => document.elementFromPoint(...at)?.closest('.tab-close');
async function click(at, key) {
  const target = hit(at);
  if (!target || target !== button(key)) throw new Error(`missed ${key} at ${at}`);
  target.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }));
  await nextTick();
}

async function run() {
  let strip = setup('ABCDE', 'C');
  const anchor = point('C');
  const left = point('B')[0];
  await click(anchor, 'C');
  const ghost = strip.querySelector('.closing');
  const face = tab('D').querySelector('.tab-face');
  const icon = button('D').querySelector('svg');
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
    check(!ghost && !face.getAnimations().length && !icon.getAnimations().length, '减少动态效果时跳过收缩和补位');
  } else {
    const animations = [ghost, face, icon].map((node) => node.getAnimations()[0]);
    const timing = animations.map((animation) => animation.effect.getTiming());
    check(timing.every((t) => t.duration === 150 && t.easing === timing[0].easing), '裁切、标题和关闭图标共用 150ms 缓动');
    // Force an interrupted transition without relying on the host frame rate.
    for (const animation of animations) {
      animation.pause();
      animation.currentTime = 75;
    }
    const crop = getComputedStyle(ghost).clipPath.match(/inset\(0px ([\d.]+)%/);
    const rect = ghost.getBoundingClientRect();
    const edge = rect.right - rect.width * Number(crop?.[1]) / 100;
    const next = face.getBoundingClientRect();
    check(
      Math.abs(edge - next.left) < 1 && rect.top === next.top && getComputedStyle(ghost).opacity === '1',
      '收缩边缘紧贴补位标签，无下沉或淡出'
    );
    const shift = (node) => new DOMMatrix(getComputedStyle(node).transform).m41;
    check(
      shift(face) > 0 && Math.abs(shift(face) - shift(icon)) < 1 && hit(anchor) === button('D'),
      '图标随标题移动，点击区域立即就位'
    );
  }
  for (const key of 'DE') await click(anchor, key);
  check(requests.map((item) => item.key).join('') === 'CDE', '原地连点，无需等待动画或回执');
  check(!hit(anchor) && Math.abs(point('B')[0] - left) < 1, '右侧用尽后留空，左侧不动');
  requests[2].accept();
  requests[0].accept();
  requests[1].accept();
  await wait(200);
  check(!strip.querySelector('.closing') && !hit(anchor), '乱序回执后无残留或重复标签');
  await wait(1000);
  check(point('B')[0] > left + 1 && !strip.classList.contains('holding-space'), '停手后重新均分');

  strip = setup('ABCDE', 'B');
  const second = point('B');
  await click(second, 'B');
  requests[0].accept();
  await wait(500);
  await click(second, 'C');
  requests[1].accept();
  await wait(450);
  check(hit(second) === button('D'), '每次关闭重新计时');
  strip.dispatchEvent(new MouseEvent('mouseleave'));
  await wait(300);
  check(!strip.classList.contains('holding-space') && point('D')[0] > second[0] + 1, '移出提前释放');

  strip = setup('ABCDE', 'A');
  await click(point('B'), 'B');
  requests[0].accept();
  await wait(50);
  strip.dispatchEvent(new MouseEvent('mouseleave'));
  await wait(80);
  const interrupted = point('C');
  await click(interrupted, 'C');
  requests[1].accept();
  await wait(250);
  check(hit(interrupted) === button('D'), '恢复宽度中再次点击，按当前宽度重新锁定');
  window.dispatchEvent(new Event('resize'));
  check(!strip.classList.contains('holding-space'), '调整窗口尺寸后释放宽度');

  strip = setup('ABCDEFGHIJ', 'I', 486);
  strip.scrollLeft = strip.scrollWidth;
  const scroll = strip.scrollLeft;
  const edge = point('I');
  await click(edge, 'I');
  requests[0].accept();
  await wait(40);
  check(scroll > 0 && strip.scrollLeft === scroll && hit(edge) === button('J'), '横向滚动到最右仍能原地连关');
  await click(edge, 'J');
  requests[1].accept();
  await wait(40);
  check(strip.scrollLeft === scroll && !hit(edge), '末尾空白不被自动滚动吞掉');

  strip = setup('ABCD', 'B');
  await click(point('B'), 'B');
  requests[0].reject(new Error('expected rejection'));
  await wait(320);
  check(button('B') && !strip.classList.contains('holding-space'), '请求失败恢复原标签并解锁');
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'w', ctrlKey: true }));
  await nextTick();
  check(requests[1]?.key === 'B' && !strip.classList.contains('holding-space'), '键盘关闭不锁宽');
  requests[1].accept();
  await wait(0);

  strip = setup('NA', 'A', 476);
  button('A').dispatchEvent(new MouseEvent('auxclick', { button: 1, bubbles: true }));
  await nextTick();
  check(requests[0]?.key === 'A' && tab('N') && !button('N'), '中键关闭并保护最后一个空白页');
  requests[0].accept();
  await wait(0);
  setup('ABCDE', 'B');
  report('DONE');
}
run().catch((error) => report(`FAIL ${error.stack}`));
