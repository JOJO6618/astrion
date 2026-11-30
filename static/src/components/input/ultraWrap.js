const KNOB_Y = 13; // 滑钮圆心（= 轨道中线）
const TRACK_BOTTOM = 22; // 轨道底边：所有“拉出”都从这里长出来，而不是轨道中线
const BASE_H = 46;

const clamp = (n, a, b) => Math.min(b, Math.max(a, n));
const lerp = (a, b, t) => a + (b - a) * t;
const ease = (t) => 1 - (1 - clamp(t, 0, 1)) ** 3;
const rubber = (a, L) => L * (1 - Math.exp(-Math.max(0, a) / L));
const n2 = (v) => Math.round(v * 100) / 100;
const P = (s, ...v) => s.reduce((out, str, i) => out + str + (i < v.length ? n2(v[i]) : ''), '');
const attr = (el, o) => {
  for (const k in o) el.setAttribute(k, o[k]);
};

class Spring {
  constructor(v = 0, k = 320, c = 28) {
    this.v = v;
    this.t = v;
    this.vel = 0;
    this.k = k;
    this.c = c;
  }
  to(t, k, c) {
    this.t = t;
    if (k) this.k = k;
    if (c) this.c = c;
    return this;
  }
  snap(v) {
    this.v = this.t = v;
    this.vel = 0;
  }
  step(dt) {
    this.vel += (-this.k * (this.v - this.t) - this.c * this.vel) * dt;
    this.v += this.vel * dt;
  }
  get rest() {
    return Math.abs(this.v - this.t) < 0.003 && Math.abs(this.vel) < 0.02;
  }
}

const DEG = Math.PI / 180;

// 两圆之间的液桥（不含两圆本身）：两端沿圆切线离开，中段收成半宽 w 的腰
function liquidBridge(ax, ay, r1, bx, by, r2, w, a1, a2, waistT = 0.5) {
  const L = Math.hypot(bx - ax, by - ay);
  if (L < 0.5 || w < 0.08) return 'M0 0';
  const ux = (bx - ax) / L;
  const uy = (by - ay) / L;
  const nx = -uy;
  const ny = ux;
  const at = (along, side) => [ax + ux * along + nx * side, ay + uy * along + ny * side];
  const s1 = Math.sin(a1);
  const k1 = Math.cos(a1);
  const s2 = Math.sin(a2);
  const k2 = Math.cos(a2);
  const start = r1 * k1;
  const end = L - r2 * k2;
  const span = end - start;
  if (span < 0.5) return 'M0 0';
  w = Math.min(w, 0.85 * Math.min(r1 * s1, r2 * s2));
  const m = start + span * waistT;
  // 手柄不能长到越过中轴，否则细颈会自交
  const h1 = Math.min(span * waistT * 0.9, ((r1 * s1 - w) / Math.max(k1, 0.15)) * 0.9);
  const h2 = Math.min(span * (1 - waistT) * 0.9, ((r2 * s2 - w) / Math.max(k2, 0.15)) * 0.9);
  const hm = span * 0.22;
  const side = (sg) => {
    const p1 = at(start, sg * r1 * s1);
    const p2 = at(end, sg * r2 * s2);
    const wp = at(m, sg * w);
    return [
      p1,
      [p1[0] + h1 * (s1 * ux - sg * k1 * nx), p1[1] + h1 * (s1 * uy - sg * k1 * ny)],
      [wp[0] - hm * ux, wp[1] - hm * uy],
      wp,
      [wp[0] + hm * ux, wp[1] + hm * uy],
      [p2[0] + h2 * (-s2 * ux - sg * k2 * nx), p2[1] + h2 * (-s2 * uy - sg * k2 * ny)],
      p2
    ];
  };
  const [p1, c1, c2, wp, c3, c4, p2] = side(1);
  const [q1, d1, d2, wq, d3, d4, q2] = side(-1);
  return P`M${p1[0]} ${p1[1]}C${c1[0]} ${c1[1]} ${c2[0]} ${c2[1]} ${wp[0]} ${wp[1]}C${c3[0]} ${c3[1]} ${c4[0]} ${c4[1]} ${p2[0]} ${p2[1]}L${q2[0]} ${q2[1]}C${d4[0]} ${d4[1]} ${d3[0]} ${d3[1]} ${wq[0]} ${wq[1]}C${d2[0]} ${d2[1]} ${d1[0]} ${d1[1]} ${q1[0]} ${q1[1]}Z`;
}

export class UltraWrap {
  constructor(zone, svg, knob, selected) {
    this.G = 4; // Offset from the track to the center of the rim.
    this.R0 = 8.5; // The resting drop fits inside the 11px knob.
    this.tick = this.tick.bind(this);
    this.zone = zone;
    this.svg = svg;
    this.knob = knob;
    this.springs = [];
    this.selected = selected;
    this.width = 0;
    this.x = 10;
    this.frame = 0;
    this.reduced = matchMedia('(prefers-reduced-motion: reduce)');
    this.d = this.spring(0, 700, 50); // 色球下移
    this.bdx = this.spring(0, 600, 44); // 色球横向跟手
    this.q = this.spring(0, 170, 19); // 包裹进度：0 = 只在起点，1 = 合拢
    this.wob = this.spring(0, 360, 9); // 色球晃动
    this.tail = this.spring(0, 420, 15); // 断口尾巴：1 = 刚断，0 = 缩回
    this.jig = this.spring(0, 300, 8); // 合拢时的果冻回弹
    this.glow = this.spring(0, 120, 22); // 常驻态（外圈压淡 + 扫光）
    this.space = this.spring(0, 380, 34);
    this.p = 0;
    this.attached = true;
    this.phase = '';
    const q = (selector) => svg.querySelector(selector);
    this.body = q('.s-body');
    this.rim = q('.s-rim');
    this.glint = q('.s-glint');
    this.measure = q('.s-measure');
    this.spots = svg.querySelectorAll('.s-spot');
    this.t0 = performance.now();
    this.bridge = q('.s-bridge');
    this.tails = svg.querySelectorAll('.s-tail');
    this.tips = svg.querySelectorAll('.s-tip');
    this.anchor = q('.s-anchor');
    this.blob = q('.s-blob');
    this.goo = [this.bridge, ...this.tails, ...this.tips, this.anchor, this.blob];
    this.q.snap(Number(selected));
    this.glow.snap(Number(selected));
  }
  spring(value, stiffness, damping) {
    const spring = new Spring(value, stiffness, damping);
    this.springs.push(spring);
    return spring;
  }
  position(width, x) {
    this.width = width;
    this.x = x;
    this.kick();
  }
  kick() {
    if (this.frame) return;
    this.last = performance.now();
    this.frame = requestAnimationFrame(this.tick);
  }
  tick(now) {
    const dt = Math.min(1 / 30, (now - this.last) / 1000);
    this.last = now;
    for (let i = 0; i < 4; i++) for (const spring of this.springs) spring.step(dt / 4);
    if (this.reduced.matches) for (const spring of this.springs) spring.snap(spring.t);
    this.update();
    this.render(this.reduced.matches ? this.t0 : now);
    const busy =
      this.phase ||
      this.springs.some((spring) => !spring.rest) ||
      (!this.reduced.matches && this.glow.v > 0.01);
    this.frame = busy ? requestAnimationFrame(this.tick) : 0;
  }
  destroy() {
    cancelAnimationFrame(this.frame);
  }
  // 从 (x, 底边) 出发、绕轨道一圈回到起点的圆角矩形；配合 pathLength=100 做双向展开
  ringPath(x, G) {
    const W = this.width;
    const l = -G;
    const r = W + G;
    const t = 4 - G;
    const b = TRACK_BOTTOM + G;
    const rr = 9 + G;
    x = clamp(x, l + rr, r - rr);
    const straight = r - l - 2 * rr;
    const total = 2 * straight + 2 * Math.PI * rr;
    // 起点沿路径走到顶边正中的长度占比（pathLength=100）
    const top = ((x - l - rr + Math.PI * rr + straight / 2) / total) * 100;
    const d = P`M${x} ${b}L${l + rr} ${b}A${rr} ${rr} 0 0 1 ${l + rr} ${t}L${r - rr} ${t}A${rr} ${rr} 0 0 1 ${r - rr} ${b}Z`;
    return { d, top, total };
  }
  onPull(a, p, armed, dx) {
    this.kick();
    const d = rubber(a, 64);
    this.p = p;
    this.d.to(d, 700, 50);
    // 横向跟手随下拉深度衰减：往上拖回横条时，色球沿液桥被平滑收回白钮下方
    const lat = clamp(d / 22, 0, 1);
    this.bdx.to(clamp(dx * 0.55, -38, 38) * lat * lat * (3 - 2 * lat), 600, 44);
    this.space.to(clamp(KNOB_Y + d + this.R0 + 6 - BASE_H, 0, 40), 600, 48);
    if (this.selected) {
      this.q.to(1 - 0.3 * p - (armed ? 0.06 : 0), 500, 40);
      this.glow.to(1 - p, 400, 40);
    }
  }
  onArm(armed) {
    if (armed && this.attached) {
      this.attached = false; // 腰宽恰好在此归零 → 断开
      this.tail.snap(1);
      this.tail.to(0, 240, 13);
      this.wob.vel += 10;
    }
  }
  onCommit(on) {
    this.selected = on;
    this.kick();
    this.space.to(0, 380, 32);
    this.bdx.to(0, 380, 24);
    if (on) {
      this.glow.to(0, 400, 40);
      if (this.d.v < 4) {
        this.phase = 'spread';
        this.q.to(1, 170, 19);
      } else {
        this.phase = 'recoil'; // 断开的色球被弹回轨道底边
        this.d.to(13, 520, 22);
      }
    } else {
      this.phase = 'drain';
      this.glow.to(0, 300, 34);
      this.q.to(0, 240, 26);
      this.d.to(0, 300, 24);
    }
  }
  onCancel() {
    this.kick();
    this.space.to(0, 380, 32);
    this.d.to(0, 460, 19);
    this.bdx.to(0, 420, 20);
    this.p = 0;
    if (this.selected) {
      this.q.to(1, 260, 18);
      this.glow.to(1, 160, 22);
    }
  }
  update() {
    // 断开后又推回去：两圆一碰就重新融合
    if (!this.attached && this.phase === '' && this.d.v < this.R0 * 2 + 1 && this.p < 1) {
      this.attached = true;
      this.wob.vel -= 6;
    }
    if (this.phase === 'recoil' && this.d.v < 18) {
      this.phase = 'spread';
      this.q.to(1, 170, 19);
      this.jig.vel += 4;
    }
    if (this.phase === 'spread' && this.q.v > 0.97) {
      this.phase = '';
      this.attached = true;
      this.jig.vel += 11; // 两股在顶部合拢
      this.glow.to(1, 110, 21);
      this.d.to(0, 400, 30);
    }
    if (this.phase === 'drain' && this.q.v < 0.05 && this.d.v < 3) {
      this.phase = '';
      this.attached = true;
      this.jig.vel += 8; // 被白钮吸回去
    }
  }
  renderGoo(color) {
    const q = clamp(this.q.v, 0, 1);
    const d = Math.max(0, this.d.v);
    const R = this.R0 * Math.sqrt(1 - q); // 体积守恒：包裹层铺得越开，色球越小
    const ax = this.x + this.bdx.v * 0.1;
    const ay = KNOB_Y;
    const bx = this.x + this.bdx.v;
    const by = KNOB_Y + d;
    const hide = (el) =>
      el.tagName === 'path' ? el.setAttribute('d', 'M0 0') : attr(el, { r: 0, rx: 0, ry: 0 });
    for (const el of this.goo) el.style.fill = color;
    if (Math.hypot(bx - ax, by - ay) < 0.4 || R < 0.4) {
      this.goo.forEach(hide);
      return;
    }
    // 色球：晃动 + 飞行时沿速度方向拉长
    const fly = this.attached ? 0 : clamp(Math.abs(this.d.vel) * 0.0012, 0, 0.3);
    const w = this.wob.v;
    const rx = (R * (1 - 0.07 * w)) / (1 + fly * 0.5);
    const ry = R * (1 + 0.12 * w) * (1 + fly);
    attr(this.blob, { cx: n2(bx), cy: n2(by), rx: n2(rx), ry: n2(ry) });
    attr(this.anchor, { cx: n2(ax), cy: ay, r: this.R0 });
    const p = this.p;
    const L = Math.hypot(bx - ax, by - ay);
    if (this.attached) {
      const waist = 7.5 * (1 - clamp(p, 0, 1)) ** 0.9;
      this.bridge.setAttribute(
        'd',
        liquidBridge(
          ax,
          ay,
          this.R0,
          bx,
          by,
          R,
          waist,
          lerp(75, 40, p) * DEG,
          lerp(70, 42, p) * DEG
        )
      );
    } else this.bridge.setAttribute('d', 'M0 0');
    // 断口尾巴：从断点各自缩回锚点 / 色球
    const k = clamp(this.tail.v, 0, 1);
    if (!this.attached && k > 0.02 && L > this.R0 + R) {
      const ux = (bx - ax) / L;
      const uy = (by - ay) / L;
      const mid = (this.R0 + (L - R)) / 2;
      const rt = 0.4 + 1.4 * k;
      const lenA = this.R0 * 0.5 + (mid - this.R0 * 0.5) * k;
      const lenB = R * 0.5 + (L - mid - R * 0.5) * k;
      const ta = [ax + ux * lenA, ay + uy * lenA];
      const tb = [bx - ux * lenB, by - uy * lenB];
      this.tails[0].setAttribute(
        'd',
        liquidBridge(ax, ay, this.R0, ta[0], ta[1], rt, rt * 0.9, 50 * DEG, 85 * DEG, 0.65)
      );
      this.tails[1].setAttribute(
        'd',
        liquidBridge(bx, by, R, tb[0], tb[1], rt, rt * 0.9, 50 * DEG, 85 * DEG, 0.65)
      );
      attr(this.tips[0], { cx: n2(ta[0]), cy: n2(ta[1]), r: n2(rt) });
      attr(this.tips[1], { cx: n2(tb[0]), cy: n2(tb[1]), r: n2(rt) });
    } else {
      [...this.tails, ...this.tips].forEach(hide);
    }
  }
  render(now) {
    const x = this.x;
    const q = clamp(this.q.v, 0, 1);
    const color =
      this.svg.dataset.rainbow === 'true'
        ? `url(#${this.svg.querySelector('linearGradient').id})`
        : 'currentColor';
    const glow = clamp(this.glow.v, 0, 1);
    // 包裹层占了轨道下方 ~3px，刻度跟着让位
    this.zone.style.paddingBottom = `${n2(Math.max(3 * q, this.space.v))}px`;
    this.zone.style.setProperty('--ultra-label-shift', `${n2(3 * q)}px`);
    const tension = this.attached ? clamp(this.d.v / 12, 0, 1) * (1 - this.p * 0.3) : 0;
    this.knob.style.translate = `0 ${n2(tension)}px`;
    this.knob.style.scale = `${n2(1 + this.jig.v * 0.04)} ${n2(1 - this.jig.v * 0.04)}`;
    this.renderGoo(color);

    // 包裹层：从色球落点沿轮廓双向爬行
    const jig = this.jig.v;
    const G = this.G + jig * 1.3;
    // 展开从色球落点起；常驻 / 退出时起点固定在底边正中 → 缺口在顶部正中打开、左右对称收回
    // 两股始终等长（镜像对称），只移动“收拢点”：
    //  q 大 → 收拢点在底边正中，缺口在顶部正中，左右完全对称地收 / 合
    //  q 小 → 剩下的一小段已全部在底边上，保持自身对称、整体滑向当前档位
    const s = 50 * q;
    const total = this.ringPath(this.width / 2, G).total;
    const armPx = (s / 100) * total;
    const t = clamp((q - 0.08) / 0.37, 0, 1);
    let origin = lerp(x, this.width / 2, t * t * (3 - 2 * t));
    const lo = 9 + armPx;
    const hi = this.width - 9 - armPx;
    if (lo <= hi) origin = clamp(origin, lo, hi); // 滑动时整段留在底边直线上，不绕进圆角
    const ring = this.ringPath(origin, G).d;
    const width = lerp(7, 2, ease(q)) * (1 + 0.22 * jig);
    const dash = `${n2(s)} ${n2(100 - 2 * s)} ${n2(s)}`;
    const vis = q > 0.006 ? 1 : 0;
    this.rim.setAttribute('d', ring);
    Object.assign(this.rim.style, { stroke: color, strokeWidth: n2(width), strokeDasharray: dash });
    // 常驻态：外圈保持档位原色；偏白描边只透过遮罩露出光点——
    // 遮罩是沿切线拉长的径向渐变椭圆，中心最亮、两端平滑淡出（无分段）
    this.rim.style.opacity = vis;
    this.glint.setAttribute('d', ring);
    Object.assign(this.glint.style, {
      stroke: 'var(--effort-knob-bg)',
      strokeWidth: n2(width),
      strokeDasharray: dash,
      opacity: n2(vis * glow * 0.95)
    });
    if (glow > 0.01) {
      // 光点位置沿一条起点固定在底边正中的路径计算 → 换档时不跳位；两个光点、3.2s 一圈
      this.measure.setAttribute('d', this.ringPath(this.width / 2, G).d);
      const len = this.measure.getTotalLength();
      const f = ((now - this.t0) / 3200) % 1;
      this.spots.forEach((el, i) => {
        const at = ((f + i * 0.5) % 1) * len;
        const p0 = this.measure.getPointAtLength(at);
        const p1 = this.measure.getPointAtLength((at + 1) % len);
        const ang = Math.atan2(p1.y - p0.y, p1.x - p0.x) / DEG;
        attr(el, {
          cx: n2(p0.x),
          cy: n2(p0.y),
          rx: 44,
          ry: 7,
          transform: `rotate(${n2(ang)} ${n2(p0.x)} ${n2(p0.y)})`
        });
      });
    }

    // 果冻本体：只在轨道与外圈之间的缝里淡淡露出
    attr(this.body, {
      x: n2(-G),
      y: n2(4 - G),
      width: n2(this.width + 2 * G),
      height: n2(18 + 2 * G),
      rx: n2(9 + G)
    });
    this.body.style.fill = color;
    this.body.style.opacity = n2(0.1 * q * q);
  }
}
