// The three production presets keep the motion from the loading animation demo.
const presets = [
  { period: 1100, height: 110, squash: 0.25, stretch: 0.12, contact: 0.22, jelly: 0.45 },
  { period: 800, height: 80, squash: 0.22, stretch: 0.1, contact: 0.17, jelly: 0.4 },
  { period: 1350, height: 120, squash: 0.46, stretch: 0.2, contact: 0.3, jelly: 0.95 }
];
type Preset = (typeof presets)[number];

export const avatarOutline =
  'M 175.959,107 Q 180,100 175.959,93 L 144.041,37.718 Q 140,30.718 131.917,30.718 L 68.083,30.718 Q 60,30.718 55.959,37.718 L 24.041,93 Q 20,100 24.041,107 L 55.959,162.282 Q 60,169.282 68.083,169.282 L 131.917,169.282 Q 140,169.282 144.041,162.282 Z';

const ground = 340;
const center = 200;
const strokeHalf = 6;
const squashPeak = 0.38;
const sampleCount = 240;
let outline: { points: Array<{ x: number; y: number }>; anchor: number } | undefined;

function selectPreset() {
  return presets[Math.floor(Math.random() * presets.length)];
}

function getOutline(frame: SVGPathElement) {
  if (!outline) {
    const length = frame.getTotalLength();
    const points = Array.from({ length: sampleCount }, (_, index) => {
      const point = frame.getPointAtLength((index / sampleCount) * length);
      return { x: point.x - 100, y: point.y - 100 };
    });
    outline = { points, anchor: Math.max(...points.map(({ y }) => y)) };
  }
  return outline;
}

function samplePose(preset: Preset, cycle: number) {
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
  return { scaleY, hop, angle, spread: 1 / scaleY - 1, eyeOpen: 1 - 0.85 * compression };
}

function sampleShadow(preset: Preset, hop: number, spread: number) {
  const altitude = hop / preset.height;
  const x = (1 - 0.42 * altitude) * (1 + spread * (1 + preset.jelly));
  const y = 1 - 0.35 * altitude;
  const opacity = 0.13 * (1 - 0.6 * altitude);
  return { x, y, opacity };
}

export function createOpeningMotion(
  frame: SVGPathElement,
  leftEye: SVGPathElement,
  rightEye: SVGPathElement,
  shadow: SVGEllipseElement
) {
  const preset = selectPreset();
  const { points, anchor } = getOutline(frame);
  const span = 2 * (anchor + strokeHalf);
  const rotated = points.map(() => ({ x: 0, y: 0 }));

  return (elapsed: number) => {
    const { scaleY, hop, angle, spread, eyeOpen } = samplePose(preset, elapsed / preset.period);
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
    const shadowPose = sampleShadow(preset, hop, spread);
    shadow.setAttribute('rx', (66 * shadowPose.x).toFixed(2));
    shadow.setAttribute('ry', (7 * shadowPose.y).toFixed(2));
    shadow.setAttribute('fill-opacity', shadowPose.opacity.toFixed(3));
  };
}

export function createCompositedOpeningMotion(
  avatar: HTMLElement,
  outlineLayer: SVGSVGElement,
  eyes: SVGSVGElement,
  shadow: HTMLElement,
  frame: SVGPathElement
) {
  const preset = selectPreset();
  const { points, anchor } = getOutline(frame);
  const bodyFrames: Keyframe[] = [];
  const outlineFrames: Keyframe[] = [];
  const eyeFrames: Keyframe[] = [];
  const shadowFrames: Keyframe[] = [];
  const segments = Math.ceil((preset.period * 60) / 1000);
  const phases = new Set([
    ...Array.from({ length: segments + 1 }, (_, index) => index / segments),
    preset.contact * squashPeak,
    preset.contact,
    (1 + preset.contact) / 2
  ]);

  // Sample one cycle up front. Chromium can interpolate every layer without redrawing the SVG.
  for (const offset of [...phases].sort((a, b) => a - b)) {
    const { scaleY, hop, angle, spread, eyeOpen } = samplePose(preset, offset);
    const cos = Math.cos(angle);
    const sin = Math.sin(angle);
    let bottom = -Infinity;
    for (const { x, y } of points) bottom = Math.max(bottom, x * sin + y * cos);
    const lift = Math.max(hop, (bottom - anchor) * scaleY);
    // The avatar box covers 200 SVG units and its resting center is y=265 in the shared artwork.
    const translate = (ground - strokeHalf - lift - anchor * scaleY - 265) / 2;
    const shadowPose = sampleShadow(preset, hop, spread);
    bodyFrames.push({
      offset,
      transform: `translateY(${translate}%) scale(${1 + spread}, ${scaleY})`
    });
    outlineFrames.push({ offset, transform: `rotate(${angle}rad)` });
    eyeFrames.push({ offset, transform: `scaleY(${eyeOpen})` });
    shadowFrames.push({
      offset,
      transform: `scale(${shadowPose.x}, ${shadowPose.y})`,
      opacity: shadowPose.opacity
    });
  }

  const timing = { duration: preset.period, iterations: Infinity };
  return [
    new Animation(new KeyframeEffect(avatar, bodyFrames, timing), document.timeline),
    new Animation(new KeyframeEffect(outlineLayer, outlineFrames, timing), document.timeline),
    new Animation(new KeyframeEffect(eyes, eyeFrames, timing), document.timeline),
    new Animation(new KeyframeEffect(shadow, shadowFrames, timing), document.timeline)
  ];
}
