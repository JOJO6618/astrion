import { avatarOutline, createOpeningMotion } from '../components/chat/conversationOpeningMotion';
import enUS from '../locales/en-US/appCore';
import zhCN from '../locales/zh-CN/appCore';
import './style.scss';

const theme = new URLSearchParams(window.location.search).get('theme');
if (theme === 'classic' || theme === 'light' || theme === 'dark') {
  document.documentElement.dataset.theme = theme;
}
// The local page runs before the Vue app and its locale store are available.
const chinese = navigator.language.toLowerCase().startsWith('zh');
document.documentElement.lang = chinese ? 'zh-CN' : 'en';
document
  .querySelector('main')
  ?.setAttribute('aria-label', chinese ? zhCN.startingDesktop : enUS.startingDesktop);

const frame = document.querySelector<SVGPathElement>('.startup-avatar-frame')!;
const [leftEye, rightEye] = document.querySelectorAll<SVGPathElement>('.startup-avatar-eye');
const shadow = document.querySelector('ellipse')!;
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
let draw: ReturnType<typeof createOpeningMotion> | undefined;
let lastFrame: number | undefined;
let elapsed = 0;
let request = 0;

function resetAvatar() {
  frame.setAttribute('d', avatarOutline);
  frame.setAttribute('transform', 'translate(100 165)');
  leftEye.setAttribute('d', 'M184 250v22');
  rightEye.setAttribute('d', 'M216 250v22');
  shadow.setAttribute('rx', '66');
  shadow.setAttribute('ry', '7');
  shadow.setAttribute('fill-opacity', '0.13');
}

function tick(now: number) {
  draw ??= createOpeningMotion(frame, leftEye, rightEye, shadow);
  if (lastFrame !== undefined) {
    elapsed += Math.min(now - lastFrame, 50);
    frame.removeAttribute('transform');
    draw(elapsed);
  }
  lastFrame = now;
  request = window.requestAnimationFrame(tick);
}

function updatePlayback() {
  if (reducedMotion.matches || document.hidden) {
    window.cancelAnimationFrame(request);
    request = 0;
    lastFrame = undefined;
    if (reducedMotion.matches) {
      elapsed = 0;
      resetAvatar();
    }
  } else if (!request) {
    request = window.requestAnimationFrame(tick);
  }
}

resetAvatar();
reducedMotion.addEventListener('change', updatePlayback);
document.addEventListener('visibilitychange', updatePlayback);
updatePlayback();
