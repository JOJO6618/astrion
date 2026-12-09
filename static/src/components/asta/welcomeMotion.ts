function offscreenAngle(
  radius: number,
  middle: number,
  centerY: number,
  width: number,
  height: number,
  viewportHeight: number
) {
  for (let angle = 0; angle < Math.PI; angle += 0.004) {
    const sin = Math.sin(angle);
    const cos = Math.cos(angle);
    const halfWidth = (width * Math.abs(cos) + height * sin) / 2;
    const halfHeight = (height * Math.abs(cos) + width * sin) / 2;
    if (radius * sin - halfWidth > middle || centerY - radius * cos - halfHeight > viewportHeight)
      return angle;
  }
  return Math.PI;
}

export function welcomeDeckLayout(
  viewportWidth: number,
  viewportHeight: number,
  heroBottom: number,
  featureCount: number
) {
  const crest = heroBottom + Math.max(36, viewportHeight * 0.06) + 24;
  // Compact panels give the cards enough of the visible area to identify each prop.
  const top = Math.min(crest, Math.max(heroBottom + 12, viewportHeight - 145));
  const height = Math.round(Math.max(170, Math.min(290, (viewportHeight - top) * 0.78)));
  const width = Math.round(height * 0.78);
  const middle = viewportWidth / 2;
  const gap = width * 0.9;
  const angleAt = (radius: number) =>
    offscreenAngle(radius, middle, top + height / 2 + radius, width, height, viewportHeight);
  let radius = height * 3.2;
  let offscreen = angleAt(radius);
  while (radius > height * 1.4 && 2 * radius * offscreen + gap * 0.4 > featureCount * gap) {
    radius -= 8;
    offscreen = angleAt(radius);
  }
  const step = gap / radius;
  const count =
    Math.max(1, Math.ceil(((2 * offscreen) / step + 0.4) / featureCount)) * featureCount;
  const textPadding = Math.round(Math.max(16, width - gap * (1 - (height * 0.38) / radius) + 10));
  return { width, height, middle, top, radius, step, offscreen, count, textPadding };
}

export function welcomeCardTransform(deck: ReturnType<typeof welcomeDeckLayout>, angle: number) {
  const x = deck.middle + deck.radius * Math.sin(angle) - deck.width / 2;
  const y = deck.top + deck.radius * (1 - Math.cos(angle));
  return `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0) rotate(${angle.toFixed(5)}rad)`;
}

export const WELCOME_SPIN_MS = 900;
export const WELCOME_DECK_EXIT_MS = 850;
const HOP_MS = 1500;

export function animateWelcomeHop(actor: HTMLElement, from: DOMRect, to: DOMRect) {
  const startX = from.left + from.width / 2 - to.left - to.width / 2;
  const startY = from.bottom - to.bottom;
  const startScaleX = from.width / to.width;
  const startScaleY = from.height / to.height;
  const dy = -startY;
  // y(t) = dy*t - 4*h*t*(1-t), with the apex 72 px above the higher end.
  const rise = 72 + Math.max(0, -dy);
  const b = 8 * dy + 16 * rise;
  const arcHeight = (b + Math.sqrt(Math.max(0, b * b - 64 * dy * dy))) / 32;
  const maxSpeed = Math.max(Math.abs(dy - 4 * arcHeight), Math.abs(dy + 4 * arcHeight));
  const crouch = 0.16;
  const flight = 0.42;
  const frames = Array.from({ length: 121 }, (_, index) => {
    const offset = index / 120;
    let x = startX;
    let y = startY;
    let scaleX = startScaleX;
    let scaleY = startScaleY;
    if (offset < crouch) {
      const amount = Math.sin(((offset / crouch) * Math.PI) / 2);
      y += 3 * amount;
      scaleX *= 1 + 0.12 * amount;
      scaleY *= 1 - 0.17 * amount;
    } else if (offset < crouch + flight) {
      const t = (offset - crouch) / flight;
      const eased = t * t * (3 - 2 * t);
      const speed = Math.abs(dy - 4 * arcHeight + 8 * arcHeight * t) / maxSpeed;
      const release = Math.exp(-t * 14);
      x *= 1 - (0.8 * t + 0.2 * eased);
      y += dy * t - 4 * arcHeight * t * (1 - t);
      scaleX = (startScaleX + (1 - startScaleX) * eased) * (1 - 0.09 * speed + 0.12 * release);
      scaleY = (startScaleY + (1 - startScaleY) * eased) * (1 + 0.14 * speed - 0.17 * release);
    } else {
      const t = ((offset - crouch - flight) * HOP_MS) / 1000;
      const wobble = 0.2 * Math.exp(-t * 6.5) * Math.cos(t * 26);
      x = 0;
      y = 0;
      scaleX = 1 + wobble * 0.75;
      scaleY = 1 - wobble;
    }
    return {
      offset,
      transformOrigin: '50% 100%',
      transform: `translate(${x}px, ${y}px) scale(${scaleX}, ${scaleY})`
    };
  });
  return actor.animate(frames, { duration: HOP_MS, delay: 120, fill: 'backwards' });
}
