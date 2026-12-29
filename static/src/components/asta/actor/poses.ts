// @ts-nocheck
'use strict';
import { ASTA_SHADERS } from './shaders';

export const ASTA_POSES = (() => {
  const PI = Math.PI,
    TAU = PI * 2;
  const clamp = (x, a, b) => Math.min(b, Math.max(a, x));
  const lerp = (a, b, t) => a + (b - a) * t;
  const smooth = (a, b, x) => {
    const t = clamp((x - a) / (b - a), 0, 1);
    return t * t * (3 - 2 * t);
  };
  const easeInOut = (x) => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2);
  const easeOut = (x) => 1 - Math.pow(1 - x, 3);
  const easeOutBack = (x) => {
    const c1 = 1.9,
      c3 = c1 + 1;
    return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
  };
  // Build speed during the first third, then coast to a stop.
  function easeWithInertia(start, end, time) {
    const progress = clamp((time - start) / (end - start), 0, 1);
    const remaining = 1 - progress;
    return 1 - Math.pow(remaining, 5) * (1 + 5 * progress + 15 * progress * progress);
  }
  const wrapA = (a) => {
    a = (a + PI) % TAU;
    if (a < 0) a += TAU;
    return a - PI;
  };
  function noise1(x) {
    const h = (n) => {
      const s = Math.sin(n * 127.1 + 311.7) * 43758.5453;
      return (s - Math.floor(s)) * 2 - 1;
    };
    const i = Math.floor(x),
      f = x - i,
      u = f * f * (3 - 2 * f);
    return lerp(h(i), h(i + 1), u);
  }
  function hexToLin(hex) {
    const n = parseInt(hex.slice(1), 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((c) => Math.pow(c / 255, 2.2));
  }

  const PALETTES = [
    { body: '#F28C5E', eye: '#211B19', blush: '#E5484D', acc: '#FFC94F' },
    { body: '#F3ECE1', eye: '#221E1C', blush: '#F09A8A', acc: '#F28C5E' },
    { body: '#B3B6F4', eye: '#1E1C2A', blush: '#F290B2', acc: '#FFC94F' },
    { body: '#93D7B5', eye: '#1A2420', blush: '#F0937E', acc: '#FF8F6B' },
    { body: '#6EA6F0', eye: '#131A25', blush: '#F79BB4', acc: '#FFD36E' },
    { body: '#3A3A40', eye: '#F5F0E6', blush: '#C9707A', acc: '#F28C5E' }
  ];

  const SCHEDULE_PERIOD = 4.55;
  const THINK_PERIOD = 2.8;
  const SIM = [
    ['wait', 1.4],
    ['think', 2.8],
    ['search', 3.2],
    ['web', 2.8],
    ['browser', 3.6],
    ['read', 3.2],
    ['think', 1.8],
    ['write', 3.6],
    ['command', 2.8],
    ['conversations', 3.2],
    ['subagent', 5.2],
    ['todo', 2.6],
    ['settings', 3.6],
    ['schedule', SCHEDULE_PERIOD],
    ['reply', 3.2],
    ['done', 2.8],
    ['idle', 0]
  ];

  // ============================================================================
  // Pose
  // ============================================================================
  // Eye glyph: [x, y, length, radius, foldX, foldY, spread, open].
  const I = {
    pos: 0,
    rot: 3,
    sy: 6,
    look: 7,
    blush: 9,
    eyeL: 10,
    eyeR: 18,
    mini: 26,
    miniK: 30,
    miniFace: 31,
    flash: 34
  };
  const NF = I.flash + 1;
  const { PROP } = ASTA_SHADERS;
  const GL_ = {
    idle: (s, length = 0.15, radius = 0.062, open = 1) => [
      s * 0.2,
      0.03,
      length,
      radius,
      0,
      0,
      0,
      open
    ],
    happy: (s) => [s * 0.2, 0.05, 0.21, 0.046, 0, 0.33, 1, 1],
    closed: (s) => [s * 0.2, 0.0, 0.18, 0.036, 0, -0.38, 1, 0.8],
    nervous: (s) => [s * 0.2, 0.03, 0.2, 0.046, -s * 0.59, 0, 0, 1],
    round: (s) => [s * 0.2, 0.03, 0.02, 0.072, 0, 0, 0, 1]
  };

  function newPose() {
    return { f: new Float32Array(NF), prop: PROP.none, pp: new Float32Array(24) };
  }
  function setG(f, off, g) {
    for (let i = 0; i < 8; i++) f[off + i] = g[i];
  }
  function lerpG(f, off, g, k) {
    if (k <= 0) return;
    for (let i = 0; i < 8; i++) f[off + i] += (g[i] - f[off + i]) * k;
  }

  function blinkClosure(inst, g) {
    if (g >= inst.blinkNext || g < inst.blinkAt - 1) {
      inst.blinkAt = g;
      inst.blinkDouble = Math.random() < 0.3;
      inst.blinkNext = g + 2.6 + Math.random() * 3.6;
    }
    const one = (x) => (x >= 0 && x < 0.17 ? Math.sin((PI * x) / 0.17) : 0);
    const u = g - inst.blinkAt;
    return Math.max(one(u), inst.blinkDouble ? one(u - 0.27) : 0);
  }
  function applyBlink(p, inst, g, amt = 1) {
    const c = blinkClosure(inst, g) * amt;
    p.f[I.eyeL + 7] *= 1 - 0.92 * c;
    p.f[I.eyeR + 7] *= 1 - 0.92 * c;
  }
  function basePose(inst, g) {
    const p = newPose(),
      f = p.f;
    const br = Math.sin(g * 2.0 + inst.seed);
    f[I.sy] = 1 + 0.018 * br;
    f[I.pos + 1] = 0.014 * br;
    f[I.rot + 2] = 0.03 * Math.sin(g * 0.75 + inst.seed * 1.7);
    setG(f, I.eyeL, GL_.idle(-1));
    setG(f, I.eyeR, GL_.idle(1));
    f[I.blush] = 1;
    f[I.miniFace + 2] = 1;
    return p;
  }
  function lookTrack(p, inst, g, amt) {
    const pointer = inst.track;
    let tx, ty;
    if (pointer?.active) {
      const r = inst.rect;
      const dx = (pointer.x - (r.left + r.width / 2)) / (r.width * 0.6);
      const dy = (pointer.y - (r.top + r.height * 0.47)) / (r.height * 0.6);
      tx = Math.tanh(dx);
      ty = Math.tanh(-dy);
    } else {
      tx = 0.75 * noise1(g * 0.32 + inst.seed * 3.1);
      ty = 0.45 * noise1(g * 0.27 + inst.seed * 5.7);
    }
    inst.lx += (tx - inst.lx) * 0.09;
    inst.ly += (ty - inst.ly) * 0.09;
    const f = p.f;
    f[I.rot + 1] += 0.42 * inst.lx * amt;
    f[I.rot] += -0.26 * inst.ly * amt;
    f[I.look] = 0.075 * inst.lx * amt;
    f[I.look + 1] = 0.055 * inst.ly * amt;
  }
  function pokeEyeFold(elapsed: number, from: number) {
    const fold = from + (1 - from) * smooth(0, 0.105, elapsed);
    return fold * (1 - smooth(0.45, 0.83, elapsed));
  }
  function pokeOverlay(p, u, eyes, eyeFrom = 0) {
    if (u < 0 || u > 1.3) return;
    const f = p.f;
    const env = smooth(0, 0.055, u) * Math.exp(-u * 4.6) * (1 - smooth(1.1, 1.3, u));
    f[I.sy] *= 1 - 0.24 * env * Math.cos(u * 17.5);
    f[I.rot + 2] += 0.1 * env * Math.sin(u * 23);
    f[I.pos + 2] -= 0.1 * env;
    if (eyes) {
      const k = pokeEyeFold(u, eyeFrom);
      lerpG(f, I.eyeL, GL_.nervous(-1), k);
      lerpG(f, I.eyeR, GL_.nervous(1), k);
      f[I.look] *= 1 - k;
      f[I.look + 1] *= 1 - k;
      f[I.blush] += 0.7 * k;
    }
  }

  const STATE_FN = {
    idle(inst, t, g) {
      const p = basePose(inst, g);
      lookTrack(p, inst, g, 1);
      applyBlink(p, inst, g);
      return p;
    },
    poke(inst, t, g) {
      const p = basePose(inst, g);
      lookTrack(p, inst, g, 0.6);
      applyBlink(p, inst, g);
      pokeOverlay(p, (t % 2.4) - 0.3, true);
      return p;
    },
    think(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      // One idea: the bulb pops in dark, Asta ponders it, it flickers on, glows, dims, and pops away.
      const c = t % THINK_PERIOD;
      const pop = easeOutBack(clamp((c - 0.05) / 0.42, 0, 1)) * (1 - smooth(2.2, 2.5, c));
      const blip = Math.exp(-Math.pow((c - 0.94) / 0.025, 2)) * 0.55;
      const on = smooth(1.02, 1.12, c) * (1 - smooth(1.9, 2.25, c));
      const glow = Math.max(blip, on * (0.93 + 0.07 * Math.sin(t * 7.3)));
      const rays = easeOutBack(clamp((c - 1.03) / 0.3, 0, 1)) * (1 - smooth(1.82, 2.12, c));
      const aha = smooth(1.0, 1.1, c) * (1 - smooth(1.55, 1.85, c));
      const hopU = clamp((c - 1.02) / 0.34, 0, 1);
      const hop = Math.sin(PI * hopU);
      const jiggle = c > 1.02 ? 0.12 * Math.exp(-(c - 1.02) * 6) * Math.sin((c - 1.02) * 22) : 0;
      const ponder = 1 - aha;

      f[I.pos] = -0.06;
      f[I.pos + 1] += 0.05 * hop;
      f[I.sy] *= 1 + 0.05 * hop - 0.06 * Math.exp(-Math.pow((c - 1.0) / 0.04, 2));
      f[I.rot + 2] += 0.06 * Math.sin(t * 1.05) * ponder;
      f[I.rot + 1] = 0.13 + 0.03 * Math.sin(t * 0.7);
      f[I.rot] = -0.07 - 0.03 * aha;
      setG(f, I.eyeL, GL_.idle(-1, 0.13, 0.058, 0.9));
      setG(f, I.eyeR, GL_.idle(1, 0.13, 0.058, 0.9));
      lerpG(f, I.eyeL, GL_.idle(-1, 0.06, 0.07, 1), aha);
      lerpG(f, I.eyeR, GL_.idle(1, 0.06, 0.07, 1), aha);
      f[I.look] = 0.06 * pop + 0.015 * ponder;
      f[I.look + 1] = 0.065;
      f[I.blush] += 0.35 * aha;
      applyBlink(p, inst, g, 0.7 * ponder);
      p.prop = PROP.think;
      p.pp.set([
        1.36,
        0.5 + 0.03 * Math.sin(t * 2.1),
        0.1,
        0,
        -0.22,
        0.05,
        0.16 + 0.05 * Math.sin(t * 1.3) + jiggle,
        0,
        glow,
        rays,
        0,
        1.2 * pop
      ]);
      p.pp[20] = 1;
      return p;
    },
    wait(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      // eyes rest on the signal (up-right), glance to the other side now and then
      const c = t % 4.2;
      let lx = 1,
        ly = 1;
      if (c > 2.4 && c < 3.4) {
        const u = smooth(2.4, 2.65, c) * (1 - smooth(3.1, 3.4, c));
        lx = 1 - 2 * u;
        ly = 1 - u;
      }
      f[I.look] = 0.07 * lx;
      f[I.look + 1] = 0.05 * ly;
      f[I.rot + 1] = 0.12 * lx;
      f[I.rot] = -0.05 * ly;
      const hop = Math.pow(Math.max(0, Math.sin(t * PI * 1.4)), 8);
      f[I.pos + 1] += 0.04 * hop;
      p.prop = PROP.signal;
      const bars = (t % 1.6) / 1.6; // 0..1 → arcs light up in turn, then reset
      p.pp.set([0.74, 0.76, 0.22, 0.8, 0, Math.min(bars * 1.25, 1), 0, 0]);
      p.pp[20] = 1;
      applyBlink(p, inst, g);
      return p;
    },
    reply(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const ph = t % 2.8;
      const phrase = smooth(0.04, 0.25, ph) * (1 - smooth(1.82, 2.4, ph));
      const nod = phrase * (0.5 - 0.5 * Math.cos((TAU * ph) / 0.87));
      const open = 1 - 0.2 * nod;
      setG(f, I.eyeL, GL_.idle(-1, 0.14, 0.06, open));
      setG(f, I.eyeR, GL_.idle(1, 0.14, 0.06, open));
      f[I.pos + 1] += 0.028 * nod;
      f[I.rot] = 0.09 * nod - 0.018 * phrase;
      f[I.rot + 1] = 0.055 * Math.sin(t * 0.9);
      applyBlink(p, inst, g);
      return p;
    },
    command(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const key = Math.pow(Math.max(0, Math.sin(t * 10)), 10) * (0.6 + 0.4 * Math.sin(t * 2.3));
      const ph = t % 1.05;
      const cursor = smooth(0.52, 0.66, ph) * (1 - smooth(0.88, 1.05, ph));
      setG(f, I.eyeL, [-0.18 + 0.006 * key, 0.03, 0.2, 0.052, 0.59, 0, 0, 1]);
      setG(f, I.eyeR, [0.19, -0.05, 0.14 - 0.035 * cursor, 0.043, 0, 0, 1, 1 - 0.35 * cursor]);
      f[I.rot] = 0.05;
      f[I.pos + 1] += 0.012 * key;
      f[I.sy] *= 1 - 0.015 * key;
      return p;
    },
    read(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const LD = 1.5,
        li = Math.floor(t / LD) % 4,
        lu = (t % LD) / LD;
      const scan = lu < 0.8 ? lerp(-1, 1, lu / 0.8) : lerp(1, -1, easeInOut((lu - 0.8) / 0.2));
      setG(f, I.eyeL, GL_.idle(-1, 0.1, 0.05, 0.95));
      setG(f, I.eyeR, GL_.idle(1, 0.1, 0.05, 0.95));
      f[I.look] = 0.04 * scan;
      f[I.look + 1] = -0.025 - 0.012 * li;
      f[I.rot] = 0.1;
      f[I.rot + 1] = 0.035 * scan;
      p.prop = PROP.read;
      p.pp.set([0, 0, 0, 0, 0, -0.66 + 0.012 * Math.sin(t * 2), 0.78, 0, 0.72, 0.3, 0, 0]);
      p.pp[20] = 1;
      applyBlink(p, inst, g, 0.5);
      return p;
    },
    write(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const LD = 1.8,
        li = Math.floor(t / LD) % 3,
        lu = (t % LD) / LD;
      const prog = lu < 0.82 ? lu / 0.82 : 1;
      const ret = lu < 0.82 ? 0 : easeInOut((lu - 0.82) / 0.18);
      const row = (r) => -0.1 + r * 0.075;
      const nextRow = li === 2 ? 0 : li + 1;
      let lx = -0.18 + 0.36 * prog,
        lz = row(li),
        ly = 0.009;
      if (ret > 0) {
        lx = lerp(0.18, -0.18, ret);
        lz = lerp(row(li), row(nextRow), ret);
        ly += 0.06 * Math.sin(PI * ret);
      } else {
        lz += 0.008 * Math.sin(lx * 70) + 0.004 * Math.sin(lx * 151);
      }
      const alpha = 1.0,
        pc = [0.06, -0.8, 0.72];
      const ca = Math.cos(alpha),
        sa = Math.sin(alpha);
      const tip = [pc[0] + lx, pc[1] + ly * ca - lz * sa, pc[2] + ly * sa + lz * ca];
      const ax = [0.42 + 0.05 * Math.sin(t * 9), 0.85, 0.3];
      setG(f, I.eyeL, GL_.idle(-1, 0.12, 0.056, 0.92));
      setG(f, I.eyeR, GL_.idle(1, 0.12, 0.056, 0.92));
      f[I.look] = 0.25 * lx;
      f[I.look + 1] = -0.055;
      f[I.rot] = 0.12;
      f[I.rot + 1] = 0.25 * lx;
      p.prop = PROP.write;
      p.pp.set([
        tip[0],
        tip[1],
        tip[2],
        0,
        ax[0],
        ax[1],
        ax[2],
        0.3,
        pc[0],
        pc[1],
        pc[2],
        alpha,
        li + prog,
        0,
        0,
        0
      ]);
      p.pp[20] = 1;
      applyBlink(p, inst, g, 0.6);
      return p;
    },
    search(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const w = 1.15;
      const cx = 0.3 * Math.sin(t * w),
        cy = 0.06 + 0.11 * Math.sin(2 * t * w);
      setG(f, I.eyeL, GL_.idle(-1, 0.13, 0.064));
      setG(f, I.eyeR, GL_.idle(1, 0.13, 0.064));
      f[I.look] = 0.12 * cx;
      f[I.look + 1] = 0.1 * (cy - 0.06);
      f[I.rot + 1] = 0.1 * Math.sin(t * w);
      p.prop = PROP.search;
      p.pp.set([cx, cy, 0.7, 0.25, -0.95 + 0.12 * Math.sin(t * w), 1.4, 0, 0]);
      p.pp[20] = 1;
      applyBlink(p, inst, g, 0.5);
      return p;
    },
    web(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      f[I.look] = 0.07;
      f[I.look + 1] = 0.05;
      f[I.rot + 1] = 0.2;
      f[I.rot + 2] += -0.04;
      f[I.rot] = -0.05;
      p.prop = PROP.web;
      p.pp.set([1.0, 0.55 + 0.05 * Math.sin(t * 1.7), 0.3, 0.34, t * 1.1, 0.41, 0, 0]);
      p.pp[20] = 1;
      applyBlink(p, inst, g);
      return p;
    },
    browser(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 3.6;
      const approach = easeWithInertia(0.28, 0.92, c);
      const click = smooth(0.92, 1.0, c) * (1 - smooth(1.06, 1.2, c));
      const moveToPage = easeWithInertia(1.18, 1.64, c);
      const scroll = easeWithInertia(1.64, 2.66, c);
      const returnToTab = easeWithInertia(2.72, 3.49, c);
      const resetPage = easeWithInertia(2.83, 3.54, c);
      const tab = smooth(0.97, 1.16, c) * (1 - resetPage);
      const x = lerp(lerp(-0.16, 0.071, approach) + 0.034 * moveToPage, -0.16, returnToTab);
      const y = lerp(0.065 + 0.04 * approach - 0.21 * moveToPage, 0.065, returnToTab);
      f[I.pos] = -0.09;
      f[I.look] = 0.063 + 0.11 * x;
      f[I.look + 1] = 0.042 + 0.12 * y;
      f[I.rot] = -0.055 + 0.038 * click;
      f[I.rot + 1] = 0.15 + 0.14 * x;
      p.prop = PROP.browser;
      p.pp.set([
        0.86,
        0.84 + 0.032 * Math.sin(t * 1.65),
        0.43,
        0,
        -0.13 + 0.13 * x,
        0.085,
        -0.08,
        0,
        x,
        y,
        0.163 - 0.043 * click,
        0,
        0.24 * scroll * (1 - resetPage),
        tab,
        0,
        0
      ]);
      p.pp[20] = 1;
      applyBlink(p, inst, g, 0.65);
      return p;
    },
    vision(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 2.8;
      const flash = c >= 1.6 ? Math.exp(-(c - 1.6) * 9) : 0;
      const aim = smooth(0.7, 0.95, c) * (1 - smooth(1.55, 1.62, c));
      const dazzle = smooth(1.6, 1.78, c) * (1 - smooth(2.2, 2.45, c));
      const L = GL_.idle(-1);
      L[7] = 1 - 0.92 * aim;
      setG(f, I.eyeL, L);
      setG(f, I.eyeR, GL_.idle(1));
      lerpG(f, I.eyeL, GL_.happy(-1), dazzle);
      lerpG(f, I.eyeR, GL_.happy(1), dazzle);
      f[I.look] = 0.05 * aim;
      f[I.look + 1] = -0.03 * aim;
      f[I.flash] = flash;
      f[I.blush] += 0.4 * dazzle;
      const sq = c >= 1.6 ? 1 - 0.1 * Math.exp(-(c - 1.6) * 12) : 1;
      p.prop = PROP.vision;
      p.pp.set([0.5, -0.46 + 0.015 * Math.sin(t * 2), 0.78, 0, -0.32, 0.08, sq, 0]);
      p.pp[20] = 1;
      if (aim < 0.01 && dazzle < 0.01) applyBlink(p, inst, g);
      return p;
    },
    memory(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 3.4;
      const appear = easeOutBack(clamp(c / 0.45, 0, 1));
      const fall = easeInOut(clamp((c - 0.45) / 1.1, 0, 1));
      const melt = clamp((c - 1.45) / 0.45, 0, 1);
      const y = lerp(1.5, 0.86, fall) - 0.3 * melt;
      const size = appear * (1 - smooth(0.4, 1.0, melt));
      const gulp = c > 1.6 && c < 2.6 ? Math.exp(-(c - 1.6) * 5) * Math.sin((c - 1.6) * 14) : 0;
      f[I.sy] *= 1 + 0.05 * gulp;
      const happy = smooth(1.58, 1.86, c) * (1 - smooth(2.43, 2.79, c));
      const gaze = smooth(0.1, 0.4, c) * (1 - smooth(1.37, 1.74, c));
      lerpG(f, I.eyeL, GL_.happy(-1), happy);
      lerpG(f, I.eyeR, GL_.happy(1), happy);
      f[I.look + 1] = 0.08 * gaze;
      f[I.rot] = -0.08 * gaze;
      p.prop = PROP.memory;
      p.pp.set([0, y, 0.05, 1, t * 2.2, 0, 0, 0.22 * melt]);
      p.pp[20] = size;
      applyBlink(p, inst, g, 0.6 * (1 - happy));
      return p;
    },
    todo(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 2.6;
      const pop = c < 0.25 ? 0 : easeOutBack(clamp((c - 0.25) / 0.38, 0, 1));
      const s = pop * (1 - smooth(2.0, 2.35, c));
      const nod = Math.sin(clamp((c - 0.3) / 0.5, 0, 1) * PI);
      f[I.rot] += 0.16 * nod;
      const happy = smooth(0.32, 0.59, c) * (1 - smooth(1.45, 1.78, c));
      lerpG(f, I.eyeL, GL_.happy(-1), happy);
      lerpG(f, I.eyeR, GL_.happy(1), happy);
      f[I.look] = 0.05 * (1 - happy);
      f[I.look + 1] = 0.05 * (1 - happy);
      p.prop = PROP.todo;
      p.pp.set([
        0.8,
        0.74 + 0.03 * Math.sin(t * 2.2),
        0.32,
        1,
        0.35 * Math.sin(t * 1.7) - 0.25,
        0,
        0,
        0
      ]);
      p.pp[20] = s;
      return p;
    },
    conversations(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 3.2;
      const firstSwap = easeWithInertia(0.49, 1.26, c) * (1 - easeWithInertia(2.11, 2.92, c));
      const secondSwap = easeWithInertia(0.58, 1.36, c) * (1 - easeWithInertia(2.02, 2.82, c));
      const firstArc = Math.sin(PI * firstSwap);
      const secondArc = Math.sin(PI * secondSwap);
      const swap = (firstSwap + secondSwap) / 2;
      const arc = (firstArc + secondArc) / 2;
      f[I.pos] = -0.1;
      f[I.look] = 0.055 + 0.021 * (1 - swap);
      f[I.look + 1] = 0.054 + 0.028 * arc;
      f[I.rot] = -0.073 - 0.025 * arc;
      f[I.rot + 1] = 0.11 + 0.054 * swap;
      p.prop = PROP.conversations;
      p.pp.set([
        0.82,
        0.86 + 0.034 * Math.sin(t * 1.7),
        0.34,
        0,
        -0.12,
        0.03,
        0.045 - 0.14 * swap,
        0,
        lerp(-0.13, 0.12, firstSwap) - 0.1 * firstArc,
        lerp(0.077, -0.077, firstSwap) + 0.21 * firstArc,
        lerp(-0.13, 0.13, firstSwap),
        0,
        lerp(0.13, -0.12, secondSwap) + 0.13 * secondArc,
        lerp(-0.077, 0.077, secondSwap) - 0.18 * secondArc,
        lerp(0.13, -0.13, secondSwap),
        0
      ]);
      p.pp[20] = 1;
      applyBlink(p, inst, g, 0.7);
      return p;
    },
    subagent(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 5.2;
      let mx, my, ms, k, split;
      if (c < 0.9) {
        const u = easeInOut(c / 0.9);
        ms = lerp(0, 0.42, u);
        mx = lerp(0.45, 0.78, u);
        my = lerp(0, 0.05, u);
        k = 0.32;
        split = 0.3 * u;
      } else if (c < 1.4) {
        const u = easeOut((c - 0.9) / 0.5);
        ms = 0.42;
        mx = lerp(0.78, 1.42, u);
        my = lerp(0.05, 0.18, u);
        k = lerp(0.32, 0.01, u);
        split = lerp(0.3, 1, u);
      } else if (c < 3.8) {
        const u = c - 1.4;
        const hover = smooth(0, 0.1, u) * (1 - smooth(2.22, 2.4, u));
        ms = 0.42;
        mx = 1.42 + 0.03 * Math.sin(u * 2.4) * hover;
        my = 0.18 + 0.06 * Math.sin(u * 3.1) * hover;
        k = 0.01;
        split = 1;
      } else if (c < 4.6) {
        const u = easeInOut((c - 3.8) / 0.8);
        ms = 0.42;
        mx = lerp(1.42, 0.62, u);
        my = lerp(0.18, 0.03, u);
        k = lerp(0.01, 0.35, u);
        split = 1 - u;
      } else {
        const u = easeOut((c - 4.6) / 0.6);
        ms = lerp(0.42, 0, u);
        mx = lerp(0.62, 0.4, u);
        my = 0.03;
        k = 0.35;
        split = 0;
      }
      f[I.pos] = -0.32 * split;
      f.set([mx, my, 0.08, ms], I.mini);
      f[I.miniK] = k;
      const pinch = Math.exp(-Math.abs(c - 1.15) * 10);
      f[I.sy] *= 1 - 0.07 * pinch;
      f[I.look] = 0.075 * smooth(0.2, 1.2, c) * (1 - smooth(4.2, 4.8, c));
      f[I.rot + 1] = 0.08 * split;
      const blink = Math.sin(PI * clamp((c - 2.6) / 0.17, 0, 1));
      f.set([-0.06 * split, 0.01, 1 - 0.92 * blink], I.miniFace);
      applyBlink(p, inst, g, 0.6);
      return p;
    },
    settings(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 3.6;
      const top = easeWithInertia(0.43, 1.09, c) * (1 - easeWithInertia(2.71, 3.39, c));
      const bottom = easeWithInertia(1.31, 2.14, c) * (1 - easeWithInertia(2.36, 3.05, c));
      f[I.pos] = -0.075;
      f[I.look] = 0.036 + 0.043 * lerp(top, bottom, 0.4);
      f[I.look + 1] = 0.05 - 0.032 * bottom;
      f[I.rot] = -0.082 + 0.041 * bottom;
      f[I.rot + 1] = 0.1 + 0.09 * top;
      p.prop = PROP.settings;
      p.pp.set([
        0.88,
        0.78 + 0.029 * Math.sin(t * 1.55),
        0.37,
        0,
        -0.17 + 0.11 * top,
        0.14,
        0.055 - 0.11 * bottom,
        0,
        lerp(-0.22, 0.22, top),
        lerp(-0.1, 0.22, bottom),
        0,
        0
      ]);
      p.pp[20] = 1;
      applyBlink(p, inst, g, 0.6);
      return p;
    },
    schedule(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % SCHEDULE_PERIOD;
      const target = 1.04;
      const quarter = PI / 2;
      // The hand comes to a full stop between clockwise sweeps.
      const toThree = (quarter - target) * easeWithInertia(0.27, 0.77, c);
      const toSix = quarter * easeWithInertia(0.95, 1.57, c);
      const toNine = quarter * easeWithInertia(1.76, 2.38, c);
      const toTwelve = quarter * easeWithInertia(2.56, 3.18, c);
      const toTarget = target * easeWithInertia(3.37, 3.94, c);
      const dial = target + toThree + toSix + toNine + toTwelve + toTarget;
      const set = smooth(3.96, 4.1, c) * (1 - smooth(4.25, 4.51, c));
      const press = smooth(3.94, 4.04, c) * (1 - smooth(4.1, 4.29, c));
      f[I.pos] = -0.085;
      f[I.look] = 0.065 + 0.013 * Math.sin(dial);
      f[I.look + 1] = 0.06;
      f[I.rot] = -0.075 + 0.115 * press;
      f[I.rot + 1] = 0.145;
      p.prop = PROP.schedule;
      p.pp.set([
        0.87,
        0.8 + 0.025 * Math.sin(t * 1.65),
        0.37,
        0,
        -0.12,
        0.1,
        -0.11 + 0.07 * press,
        0,
        dial,
        target,
        0.043 * press,
        set
      ]);
      p.pp[20] = 1;
      applyBlink(p, inst, g, 0.7);
      return p;
    },
    ask(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      f[I.rot + 2] = 0.16 + 0.03 * Math.sin(t * 1.6);
      setG(f, I.eyeL, GL_.round(-1));
      setG(f, I.eyeR, GL_.round(1));
      f[I.look + 1] = 0.02;
      p.prop = PROP.ask;
      p.pp.set([
        0.74,
        1.22 + 0.05 * Math.sin(t * 2.3),
        0.12,
        0,
        0.35 * Math.sin(t * 1.3),
        -0.16 + 0.1 * Math.sin(t * 1.9),
        0,
        0
      ]);
      p.pp[20] = 1;
      applyBlink(p, inst, g);
      return p;
    },
    sleep(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const b = Math.sin(t * 1.2);
      f[I.sy] = 1 + 0.035 * b;
      f[I.pos + 1] = -0.03 + 0.02 * b;
      f[I.rot + 2] = 0.09;
      f[I.rot] = 0.07;
      setG(f, I.eyeL, GL_.closed(-1));
      setG(f, I.eyeR, GL_.closed(1));
      p.prop = PROP.sleep;
      p.pp.set([0.45, 0.82, 0.2, 0, t / 3.3, 0, 0, 0]);
      p.pp[20] = 1;
      return p;
    },
    done(inst, t, g) {
      const p = basePose(inst, g),
        f = p.f;
      const c = t % 2.8;
      let y = 0,
        sy = 1,
        yaw = 0;
      if (c < 0.2) sy = 1 - 0.14 * easeOut(c / 0.2);
      else if (c < 0.8) {
        const u = (c - 0.2) / 0.6;
        y = 0.5 * Math.sin(PI * u);
        sy = lerp(1.1, 1.0, u);
        yaw = TAU * easeInOut(u);
      } else {
        const u = c - 0.8;
        sy = 1 - 0.15 * Math.exp(-u * 9) * Math.cos(u * 22);
      }
      f[I.pos + 1] += y;
      f[I.sy] = sy;
      f[I.rot + 1] = yaw;
      setG(f, I.eyeL, GL_.happy(-1));
      setG(f, I.eyeR, GL_.happy(1));
      f[I.blush] = 1.3;
      return p;
    }
  };

  function blendPose(a, b, k) {
    const out = newPose();
    for (let i = 0; i < NF; i++) out.f[i] = a.f[i] + (b.f[i] - a.f[i]) * k;
    for (let i = I.rot; i < I.rot + 3; i++) out.f[i] = a.f[i] + wrapA(b.f[i] - a.f[i]) * k;
    if (a.prop === b.prop) {
      out.prop = a.prop;
      for (let i = 0; i < 24; i++) out.pp[i] = a.pp[i] + (b.pp[i] - a.pp[i]) * k;
    } else if (k < 0.5) {
      out.prop = a.prop;
      out.pp.set(a.pp);
      out.pp[20] = a.pp[20] * (1 - easeInOut(k / 0.5));
    } else {
      out.prop = b.prop;
      out.pp.set(b.pp);
      out.pp[20] = b.pp[20] * easeOut((k - 0.5) / 0.5);
    }
    return out;
  }

  return {
    I,
    PALETTES,
    SIM,
    STATE_FN,
    blendPose,
    clamp,
    easeInOut,
    hexToLin,
    pokeEyeFold,
    pokeOverlay
  };
})();
