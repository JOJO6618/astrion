// The three production presets keep the motion from the loading animation demo.
const presets = [
  { period: 1100, height: 110, squash: 0.25, stretch: 0.12, contact: 0.22, jelly: 0.45 },
  { period: 800, height: 80, squash: 0.22, stretch: 0.1, contact: 0.17, jelly: 0.4 },
  { period: 1350, height: 120, squash: 0.46, stretch: 0.2, contact: 0.3, jelly: 0.95 }
];

export const avatarOutline =
  'M 175.959,107 Q 180,100 175.959,93 L 144.041,37.718 Q 140,30.718 131.917,30.718 L 68.083,30.718 Q 60,30.718 55.959,37.718 L 24.041,93 Q 20,100 24.041,107 L 55.959,162.282 Q 60,169.282 68.083,169.282 L 131.917,169.282 Q 140,169.282 144.041,162.282 Z';

const ground = 340;
const center = 200;
const strokeHalf = 6;
const squashPeak = 0.38;
const sampleCount = 240;
let outline: Array<{ x: number; y: number }> | undefined;

export function createOpeningMotion(
  frame: SVGPathElement,
  leftEye: SVGPathElement,
  rightEye: SVGPathElement,
  shadow: SVGEllipseElement
) {
  const preset = presets[Math.floor(Math.random() * presets.length)];
  if (!outline) {
    const length = frame.getTotalLength();
    outline = Array.from({ length: sampleCount }, (_, index) => {
      const point = frame.getPointAtLength((index / sampleCount) * length);
      return { x: point.x - 100, y: point.y - 100 };
    });
  }
  const points = outline;
  const anchor = Math.max(...points.map(({ y }) => y));
  const span = 2 * (anchor + strokeHalf);
  const rotated = points.map(() => ({ x: 0, y: 0 }));

  return (elapsed: number) => {
    const cycle = elapsed / preset.period;
    const phase = cycle % 1;
    const contactPhase = Math.min(phase / preset.contact, 1);
    const airPhase = Math.max((phase - preset.contact) / (1 - preset.contact), 0);
    const warp =
      contactPhase < squashPeak
        ? contactPhase / (2 * squashPeak)
        : 0.5 + (contactPhase - squashPeak) / (2 * (1 - squashPeak));
    const compression = phase < preset.contact ? Math.sin(Math.PI * warp) : 0;
    const velocity = 1 - 2 * airPhase;
    const scaleY =
      phase < preset.contact
        ? 1 + preset.stretch - (preset.stretch + preset.squash) * compression
        : 1 + preset.stretch * velocity ** 2;
    const hop = preset.height * 4 * airPhase * (1 - airPhase);
    const angle = ((cycle - preset.contact * squashPeak) * Math.PI) / 3;
    const cos = Math.cos(angle);
    const sin = Math.sin(angle);
    let bottom = -Infinity;
    for (let i = 0; i < points.length; i++) {
      const { x, y } = points[i];
      rotated[i].x = x * cos - y * sin;
      rotated[i].y = x * sin + y * cos;
      bottom = Math.max(bottom, rotated[i].y);
    }
    const lift = Math.max(hop, (bottom - anchor) * scaleY);
    const spread = 1 / scaleY - 1;
    const deform = (x: number, y: number) => {
      const up = anchor - y;
      const weight = Math.max(0, Math.min(up / span, 1));
      const scaleX = 1 + spread * (1 + preset.jelly * (1 - 2 * weight));
      return `${(center + x * scaleX).toFixed(2)},${(ground - strokeHalf - lift - up * scaleY).toFixed(2)}`;
    };

    let path = '';
    for (let i = 0; i < rotated.length; i++) {
      path += `${i ? 'L' : 'M'}${deform(rotated[i].x, rotated[i].y)}`;
    }
    frame.setAttribute('d', `${path}Z`);
    const eyeOpen = 1 - 0.85 * compression;
    for (const [eye, x] of [
      [leftEye, -16],
      [rightEye, 16]
    ] as const) {
      let eyePath = '';
      for (let i = 0; i < 7; i++) {
        const y = -4 + (-11 + (22 * i) / 6) * eyeOpen;
        eyePath += `${i ? 'L' : 'M'}${deform(x, y)}`;
      }
      eye.setAttribute('d', eyePath);
    }
    const altitude = hop / preset.height;
    shadow.setAttribute(
      'rx',
      (66 * (1 - 0.42 * altitude) * (1 + spread * (1 + preset.jelly))).toFixed(2)
    );
    shadow.setAttribute('ry', (7 * (1 - 0.35 * altitude)).toFixed(2));
    shadow.setAttribute('fill-opacity', (0.13 * (1 - 0.6 * altitude)).toFixed(3));
  };
}
