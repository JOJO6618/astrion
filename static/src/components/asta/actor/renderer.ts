// @ts-nocheck
import { ASTA_POSES } from "./poses";
import { ASTA_SHADERS } from "./shaders";
// Renderer adapted from the Asta concept demo. poses.js and shaders.js are its original sources.
export function createActor(glCanvas: HTMLCanvasElement) {
  'use strict';

  const { VS, FS } = ASTA_SHADERS;
  const { I, PALETTES, STATES, STATE_FN, blendPose, clamp, easeInOut, hexToLin, pokeEyeFold, pokeOverlay } =
    ASTA_POSES;
  const gl = glCanvas.getContext('webgl2', {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    depth: false,
    stencil: false
  });
  const instances = [];
  const pointer = { x: 0, y: 0, active: false };
  let renderScale = 1;
  if (!gl) {
    glCanvas.hidden = true;
    return null;
  }
  function compile(type, src) {
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
      const log = gl.getShaderInfoLog(s);
      console.error(log);
      throw new Error('shader compile failed: ' + log);
    }
    return s;
  }
  const prog = gl.createProgram();
  gl.attachShader(prog, compile(gl.VERTEX_SHADER, VS));
  gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, FS));
  gl.bindAttribLocation(prog, 0, 'aPos');
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog));
  gl.useProgram(prog);
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);

  const U = {};
  [
    'uView',
    'uCamPos',
    'uCamFwd',
    'uCamRight',
    'uCamUp',
    'uTanHalf',
    'uPxPerUnit',
    'uBodyRot',
    'uBodyPos',
    'uBodyScl',
    'uMini',
    'uMiniK',
    'uMiniFace',
    'uGly',
    'uFace',
    'uProp',
    'uP',
    'uMat',
    'uBodyCol',
    'uEyeCol',
    'uBlushCol',
    'uAccCol',
    'uBgCol',
    'uShadow',
    'uFloorY',
    'uFlash',
    'uSeam'
  ].forEach((n) => {
    U[n] = gl.getUniformLocation(prog, n);
  });

  function bodyRot(pitch, yaw, roll) {
    const cx = Math.cos(pitch),
      sx = Math.sin(pitch),
      cy = Math.cos(yaw),
      sy = Math.sin(yaw),
      cz = Math.cos(roll),
      sz = Math.sin(roll);
    const a0 = [cz, -sz, 0],
      a1 = [cx * sz, cx * cz, -sx],
      a2 = [sx * sz, sx * cz, cx];
    const m0 = [cy * a0[0] + sy * a2[0], cy * a0[1] + sy * a2[1], cy * a0[2] + sy * a2[2]];
    const m2 = [-sy * a0[0] + cy * a2[0], -sy * a0[1] + cy * a2[1], -sy * a0[2] + cy * a2[2]];
    // row-major body->world uploaded as column-major == world->body
    return new Float32Array([m0[0], m0[1], m0[2], a1[0], a1[1], a1[2], m2[0], m2[1], m2[2]]);
  }
  const norm3 = (v) => {
    const l = Math.hypot(v[0], v[1], v[2]);
    return [v[0] / l, v[1] / l, v[2] / l];
  };
  const cross3 = (a, b) => [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0]
  ];

  const settings = { mat: 0, pal: 0, blush: true, seam: true };

  function setGlobals() {
    const pal = PALETTES[settings.pal];
    gl.uniform1i(U.uMat, settings.mat);
    gl.uniform3fv(U.uBodyCol, hexToLin(pal.body));
    gl.uniform3fv(U.uEyeCol, hexToLin(pal.eye));
    gl.uniform3fv(U.uBlushCol, hexToLin(pal.blush));
    gl.uniform3fv(U.uAccCol, hexToLin(pal.acc));
    gl.uniform1f(U.uSeam, settings.seam && (settings.mat === 0 || settings.mat === 3) ? 1 : 0);
    gl.uniform1f(U.uFloorY, -1.1);
  }

  function drawInst(inst, pose, r) {
    const s = renderScale,
      H = glCanvas.height;
    const x = Math.round(r.left * s),
      y = Math.round(r.top * s);
    const w = Math.round(r.width * s),
      h = Math.round(r.height * s);
    if (w < 2 || h < 2) return;
    const y0 = H - (y + h);
    gl.viewport(x, y0, w, h);
    gl.scissor(x, y0, w, h);

    const f = pose.f;
    const half = inst.compact ? 1.04 : 1.62;
    const tgtY = inst.compact ? 0.0 : 0.2;
    const dist = 8.0,
      cp = 0.07;
    const cam = [0, tgtY + Math.sin(cp) * dist, Math.cos(cp) * dist];
    const fwd = norm3([-cam[0], tgtY - cam[1], -cam[2]]);
    const right = norm3(cross3(fwd, [0, 1, 0]));
    const up = cross3(right, fwd);
    gl.uniform4f(U.uView, x, y0, w, h);
    gl.uniform3fv(U.uCamPos, cam);
    gl.uniform3fv(U.uCamFwd, fwd);
    gl.uniform3fv(U.uCamRight, right);
    gl.uniform3fv(U.uCamUp, up);
    gl.uniform1f(U.uTanHalf, half / dist);
    gl.uniform1f(U.uPxPerUnit, h / (2 * half));

    const sy = f[I.sy],
      sxz = 1 / Math.sqrt(sy);
    gl.uniform3f(U.uBodyPos, f[I.pos], f[I.pos + 1] + (sy - 1) * 0.845, f[I.pos + 2]);
    gl.uniform3f(U.uBodyScl, sxz, sy, sxz);
    gl.uniformMatrix3fv(U.uBodyRot, false, bodyRot(f[I.rot], f[I.rot + 1], f[I.rot + 2]));
    gl.uniform4f(
      U.uMini,
      f[I.mini],
      f[I.mini + 1],
      f[I.mini + 2],
      inst.compact ? 0 : f[I.mini + 3]
    );
    gl.uniform1f(U.uMiniK, Math.max(f[I.miniK], 0.001));
    gl.uniform3f(U.uMiniFace, f[I.miniFace], f[I.miniFace + 1], f[I.miniFace + 2]);
    gl.uniform4fv(U.uGly, f.subarray(I.eyeL, I.eyeR + 8));
    gl.uniform3f(U.uFace, f[I.look], f[I.look + 1], settings.blush ? f[I.blush] : 0);
    gl.uniform1i(U.uProp, inst.compact ? 0 : pose.prop);
    gl.uniform4fv(U.uP, pose.pp);
    gl.uniform3fv(U.uBgCol, inst.bg);
    gl.uniform1f(U.uShadow, inst.compact ? 0 : 0.3);
    gl.uniform1f(U.uFlash, f[I.flash]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  function makeInst(el, opts) {
    const inst = {
      el,
      state: opts.state || 'idle',
      prev: null,
      tStart: 0,
      prevStart: 0,
      transStart: -10,
      compact: !!opts.compact,
      track: opts.track,
      seed: opts.seed != null ? opts.seed : Math.random() * 50,
      lx: 0,
      ly: 0,
      blinkNext: 1 + Math.random() * 3,
      blinkAt: -10,
      blinkDouble: false,
      pokeAt: null,
      pokeEyeFrom: 0,
      bg: [0.9, 0.9, 0.9],
      mirror: opts.mirror || null,
      bgEl: opts.bgEl || el.parentElement,
      lastPose: null,
      rect: null
    };
    instances.push(inst);
    return inst;
  }
  function setState(inst, s, now) {
    if (inst.state === s) return;
    inst.prev = inst.state;
    inst.prevStart = inst.tStart;
    inst.state = s;
    inst.tStart = now;
    inst.transStart = now;
  }
  function computePose(inst, now) {
    let pose = STATE_FN[inst.state](inst, now - inst.tStart, now);
    const k = clamp((now - inst.transStart) / 0.42, 0, 1);
    if (k < 1 && inst.prev) {
      const from = STATE_FN[inst.prev](inst, now - inst.prevStart, now);
      pose = blendPose(from, pose, easeInOut(k));
    }
    if (inst.pokeAt != null) {
      const u = now - inst.pokeAt;
      if (u > 1.3) inst.pokeAt = null;
      else pokeOverlay(pose, u, inst.state === 'idle', inst.pokeEyeFrom);
    }
    return pose;
  }

  const actor = makeInst(glCanvas, { state: 'idle', track: pointer, seed: 1.3 });
  actor.bg = [0.95, 0.95, 0.95];
  let lastTick = -1;
  let visible = false;
  let scheduled = 0;
  function paint(ms, force = false) {
    const tick = Math.floor(((ms + 0.5) * 60) / 1000);
    if (!force && tick === lastTick) return;
    lastTick = tick;
    const r = glCanvas.getBoundingClientRect();
    // Size from layout, not the on-screen rect: AstaShell slides the actor with a
    // transform, and the buffer should be allocated once for the destination size.
    const cw = glCanvas.clientWidth,
      ch = glCanvas.clientHeight;
    renderScale = Math.min(window.devicePixelRatio || 1, 2);
    const w = Math.max(1, Math.round(cw * renderScale)),
      h = Math.max(1, Math.round(ch * renderScale));
    if (glCanvas.width !== w || glCanvas.height !== h) {
      glCanvas.width = w;
      glCanvas.height = h;
    }
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
    actor.rect = r;
    setGlobals();
    drawInst(actor, computePose(actor, ms / 1000), {
      left: 0,
      top: 0,
      width: cw,
      height: ch
    });
  }
  function frame(ms) {
    scheduled = 0;
    if (!visible || document.hidden) return;
    paint(ms);
    scheduled = requestAnimationFrame(frame);
  }
  function syncVisibility() {
    if (visible && !document.hidden) {
      if (!scheduled) scheduled = requestAnimationFrame(frame);
    } else {
      cancelAnimationFrame(scheduled);
      scheduled = 0;
    }
  }
  const intersection = new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    syncVisibility();
  });
  intersection.observe(glCanvas);
  document.addEventListener('visibilitychange', syncVisibility);
  const onPointer = (e) => {
    pointer.x = e.clientX;
    pointer.y = e.clientY;
    pointer.active = true;
  };
  window.addEventListener('pointermove', onPointer);
  const onLeave = () => {
    pointer.active = false;
  };
  document.addEventListener('pointerleave', onLeave);
  return {
    paintFrame() {
      paint(performance.now(), true);
    },
    dispose() {
      visible = false; cancelAnimationFrame(scheduled); intersection.disconnect();
      document.removeEventListener('visibilitychange', syncVisibility);
      window.removeEventListener('pointermove', onPointer); document.removeEventListener('pointerleave', onLeave);
      gl.deleteBuffer(vbo); gl.deleteProgram(prog);
      // A dialog leave transition keeps the canvas on screen after unmount; losing the context
      // there paints the browser's broken-canvas placeholder, so wait until it is detached.
      const release = () => {
        if (glCanvas.isConnected) requestAnimationFrame(release);
        else gl.getExtension('WEBGL_lose_context')?.loseContext();
      };
      release();
    },
    state(key) {
      if (STATE_FN[key]) setState(actor, key, performance.now() / 1000);
    },
    appearance({ material, palette, blush, seam }) {
      Object.assign(settings, { mat: material, pal: palette, blush, seam });
    },
    poke() {
      const now = performance.now() / 1000;
      actor.pokeEyeFrom = actor.state === 'idle' && actor.pokeAt !== null
        ? pokeEyeFold(now - actor.pokeAt, actor.pokeEyeFrom)
        : 0;
      actor.pokeAt = now;
    },
    capture(key, t, pal = 0, detail = settings) {
      const previous = { ...actor };
      const saved = { ...settings };
      const wasTracking = pointer.active;
      Object.assign(settings, { pal, mat: detail.mat, blush: detail.blush, seam: detail.seam });
      actor.state = key;
      actor.prev = null;
      actor.transStart = -10;
      actor.tStart = 0;
      actor.pokeAt = null;
      pointer.active = false;
      paint(t * 1000, true);
      const uri = glCanvas.toDataURL();
      Object.assign(actor, previous);
      Object.assign(settings, saved);
      pointer.active = wasTracking;
      lastTick = -1;
      return uri;
    }
  };
}
