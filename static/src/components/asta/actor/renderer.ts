// @ts-nocheck
import { ASTA_POSES } from './poses';
import { createProgramCache } from './programs';
import type { ActorAppearance, ActorFrame } from './protocol';
// Renderer adapted from the Asta concept demo. poses.js and shaders.js are its original sources.
export function createActorRenderer(glCanvas: OffscreenCanvas) {
  'use strict';
  const { I, PALETTES, STATE_FN, blendPose, clamp, easeInOut, hexToLin, pokeEyeFold, pokeOverlay } =
    ASTA_POSES;
  const gl = glCanvas.getContext('webgl2', {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    depth: false,
    stencil: false,
    failIfMajorPerformanceCaveat: true
  });
  if (!gl) throw new Error('Asta WebGL2 unavailable');
  const drawWithProp = createProgramCache(gl);
  const vbo = gl.createBuffer();
  if (!vbo) throw new Error('Asta could not allocate vertex buffer');
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);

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

  function setGlobals(U, settings: ActorAppearance) {
    const pal = PALETTES[settings.palette];
    gl.uniform1i(U.uMat, settings.material);
    gl.uniform3fv(U.uBodyCol, hexToLin(pal.body));
    gl.uniform3fv(U.uEyeCol, hexToLin(pal.eye));
    gl.uniform3fv(U.uBlushCol, hexToLin(pal.blush));
    gl.uniform3fv(U.uAccCol, hexToLin(pal.acc));
    gl.uniform1f(
      U.uSeam,
      settings.seam && (settings.material === 0 || settings.material === 3) ? 1 : 0
    );
    gl.uniform1f(U.uFloorY, -1.1);
  }

  function drawInst(U, inst, pose, settings: ActorAppearance) {
    const { width: w, height: h } = glCanvas;
    gl.viewport(0, 0, w, h);

    const f = pose.f;
    const half = inst.compact ? 1.04 : 1.62;
    const tgtY = inst.compact ? 0.0 : 0.2;
    const dist = 8.0,
      cp = 0.07;
    const cam = [0, tgtY + Math.sin(cp) * dist, Math.cos(cp) * dist];
    const fwd = norm3([-cam[0], tgtY - cam[1], -cam[2]]);
    const right = norm3(cross3(fwd, [0, 1, 0]));
    const up = cross3(right, fwd);
    gl.uniform4f(U.uView, 0, 0, w, h);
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
    gl.uniform4fv(U.uP, pose.pp);
    gl.uniform3fv(U.uBgCol, inst.bg);
    gl.uniform1f(U.uShadow, inst.compact ? 0 : 0.3);
    gl.uniform1f(U.uFlash, f[I.flash]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  function makeInst() {
    return {
      state: 'idle',
      prev: null,
      tStart: 0,
      prevStart: 0,
      transStart: -10,
      compact: false,
      track: null,
      seed: 1.3,
      lx: 0,
      ly: 0,
      blinkNext: 1 + Math.random() * 3,
      blinkAt: -10,
      blinkDouble: false,
      pokeAt: null,
      pokeEyeFrom: 0,
      bg: [0.95, 0.95, 0.95],
      rect: null
    };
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

  return {
    isContextLost: () => gl.isContextLost(),
    createActor() {
      const actor = makeInst();
      let lastPoke = 0;
      return (frame: ActorFrame): Promise<ImageBitmap> => {
        if (gl.isContextLost()) throw new Error('Asta WebGL context lost');
        const now = frame.portrait ? 4 : performance.now() / 1000;
        if (Object.hasOwn(STATE_FN, frame.state)) setState(actor, frame.state, now);
        if (frame.poke !== lastPoke) {
          lastPoke = frame.poke;
          actor.pokeEyeFrom =
            actor.state === 'idle' && actor.pokeAt !== null
              ? pokeEyeFold(now - actor.pokeAt, actor.pokeEyeFrom)
              : 0;
          actor.pokeAt = now;
        }
        actor.rect = frame.rect;
        actor.track = frame.pointer;
        // Transitions can still show the previous state's prop.
        const pose = computePose(actor, now);
        return drawWithProp(actor.compact ? 0 : pose.prop, (U) => {
          if (glCanvas.width !== frame.width || glCanvas.height !== frame.height) {
            glCanvas.width = frame.width;
            glCanvas.height = frame.height;
          }
          gl.clearColor(0, 0, 0, 0);
          gl.clear(gl.COLOR_BUFFER_BIT);
          setGlobals(U, frame.appearance);
          drawInst(U, actor, pose, frame.appearance);
          return glCanvas.transferToImageBitmap();
        });
      };
    }
  };
}
