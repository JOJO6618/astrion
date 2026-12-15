// @ts-nocheck
'use strict';

export const ASTA_SHADERS = (() => {
  const PROP = {
    none: 0,
    think: 1,
    read: 2,
    write: 3,
    search: 4,
    web: 5,
    vision: 6,
    memory: 7,
    todo: 8,
    ask: 9,
    sleep: 10,
    signal: 11,
    conversations: 12,
    settings: 13,
    schedule: 14,
    browser: 15
  };

  const VS = `#version 300 es
in vec2 aPos;
void main() { gl_Position = vec4(aPos, 0.0, 1.0); }`;

  // Specialize before linking so ANGLE can discard all unused prop branches.
  const fragmentForProp = (prop: number) => `#version 300 es
precision highp float;
precision highp int;
out vec4 outColor;

uniform vec4 uView;
uniform vec3 uCamPos;
uniform vec3 uCamFwd;
uniform vec3 uCamRight;
uniform vec3 uCamUp;
uniform float uTanHalf;
uniform float uPxPerUnit;
uniform mat3 uBodyRot;
uniform vec3 uBodyPos;
uniform vec3 uBodyScl;
uniform vec4 uMini;
uniform float uMiniK;
uniform vec3 uMiniFace;
uniform vec4 uGly[4];
uniform vec3 uFace;
const int uProp = ${prop};
uniform vec4 uP[6];
uniform int uMat;
uniform vec3 uBodyCol;
uniform vec3 uEyeCol;
uniform vec3 uBlushCol;
uniform vec3 uAccCol;
uniform vec3 uBgCol;
uniform float uShadow;
uniform float uFloorY;
uniform float uFlash;
uniform float uSeam;

#define PI 3.14159265359

const vec3 KEY = normalize(vec3(-0.55, 0.8, 0.62));
const vec3 FILL = normalize(vec3(0.85, 0.12, 0.5));
const vec3 RIM = normalize(vec3(0.3, 0.55, -0.8));
const vec3 KEYC = vec3(1.08, 1.03, 0.96);
const vec3 FILLC = vec3(0.17, 0.19, 0.23);
const vec3 RIMC = vec3(0.6, 0.6, 0.64);

vec3 srgb(vec3 c) { return pow(c, vec3(2.2)); }

// ---------------------------------------------------------------- noise
float hash13(vec3 p) {
  uvec3 q = uvec3(ivec3(floor(p)) + 32768) * uvec3(1597334673u, 3812015801u, 2798796415u);
  uint n = (q.x ^ q.y ^ q.z) * 1597334673u;
  return float(n) * 2.3283064365386963e-10;
}
vec4 noised(vec3 x) {
  vec3 i = floor(x);
  vec3 w = fract(x);
  vec3 u = w * w * w * (w * (w * 6.0 - 15.0) + 10.0);
  vec3 du = 30.0 * w * w * (w * (w - 2.0) + 1.0);
  float a = hash13(i + vec3(0.0, 0.0, 0.0));
  float b = hash13(i + vec3(1.0, 0.0, 0.0));
  float c = hash13(i + vec3(0.0, 1.0, 0.0));
  float d = hash13(i + vec3(1.0, 1.0, 0.0));
  float e = hash13(i + vec3(0.0, 0.0, 1.0));
  float f = hash13(i + vec3(1.0, 0.0, 1.0));
  float g = hash13(i + vec3(0.0, 1.0, 1.0));
  float h = hash13(i + vec3(1.0, 1.0, 1.0));
  float k0 = a, k1 = b - a, k2 = c - a, k3 = e - a, k4 = a - b - c + d;
  float k5 = a - c - e + g, k6 = a - b - e + f, k7 = -a + b + c - d + e - f - g + h;
  return vec4(k0 + k1 * u.x + k2 * u.y + k3 * u.z + k4 * u.x * u.y + k5 * u.y * u.z + k6 * u.z * u.x + k7 * u.x * u.y * u.z,
              du * vec3(k1 + k4 * u.y + k6 * u.z + k7 * u.y * u.z,
                        k2 + k5 * u.z + k4 * u.x + k7 * u.z * u.x,
                        k3 + k6 * u.x + k5 * u.y + k7 * u.x * u.y));
}

// ---------------------------------------------------------------- primitives
float smin(float a, float b, float k) {
  float h = max(k - abs(a - b), 0.0) / k;
  return min(a, b) - 0.25 * k * h * h;
}
mat2 rot2(float a) { float c = cos(a), s = sin(a); return mat2(c, s, -s, c); }
vec3 rotX(vec3 p, float a) { float c = cos(a), s = sin(a); return vec3(p.x, c * p.y - s * p.z, s * p.y + c * p.z); }
vec3 rotY(vec3 p, float a) { float c = cos(a), s = sin(a); return vec3(c * p.x + s * p.z, p.y, -s * p.x + c * p.z); }
vec3 rotZ(vec3 p, float a) { float c = cos(a), s = sin(a); return vec3(c * p.x - s * p.y, s * p.x + c * p.y, p.z); }

float sdCapsule(vec3 p, vec3 a, vec3 b, float r) {
  vec3 pa = p - a, ba = b - a;
  float h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
  return length(pa - ba * h) - r;
}
float sdRoundBox(vec3 p, vec3 b, float r) {
  vec3 q = abs(p) - b + r;
  return length(max(q, 0.0)) + min(max(q.x, max(q.y, q.z)), 0.0) - r;
}
float sdTorus(vec3 p, vec2 t) { vec2 q = vec2(length(p.xy) - t.x, p.z); return length(q) - t.y; }
float sdCylZ(vec3 p, float r, float h) {
  vec2 d = abs(vec2(length(p.xy), p.z)) - vec2(r, h);
  return min(max(d.x, d.y), 0.0) + length(max(d, 0.0));
}
float sdCylY(vec3 p, float r, float h) {
  vec2 d = abs(vec2(length(p.xz), p.y)) - vec2(r, h);
  return min(max(d.x, d.y), 0.0) + length(max(d, 0.0));
}
float sdHexPrismY(vec3 p, float r, float h) {
  const vec3 k = vec3(-0.8660254, 0.5, 0.57735);
  vec3 a = abs(p);
  vec2 q = a.xz;
  q -= 2.0 * min(dot(k.xy, q), 0.0) * k.xy;
  vec2 d = vec2(length(q - vec2(clamp(q.x, -k.z * r, k.z * r), r)) * sign(q.y - r), a.y - h);
  return min(max(d.x, d.y), 0.0) + length(max(d, 0.0));
}
float sdHexPrismZ(vec3 p, float r, float h) {
  const vec3 k = vec3(-0.8660254, 0.5, 0.57735);
  p = abs(p);
  p.xy -= 2.0 * min(dot(k.xy, p.xy), 0.0) * k.xy;
  vec2 d = vec2(length(p.xy - vec2(clamp(p.x, -k.z * r, k.z * r), r)) * sign(p.y - r), p.z - h);
  return min(max(d.x, d.y), 0.0) + length(max(d, 0.0));
}
float sdRoundCone(vec3 p, float r1, float r2, float h) {
  float b = (r1 - r2) / h;
  float a = sqrt(1.0 - b * b);
  vec2 q = vec2(length(p.xz), p.y);
  float k = dot(q, vec2(-b, a));
  if (k < 0.0) return length(q) - r1;
  if (k > a * h) return length(q - vec2(0.0, h)) - r2;
  return dot(q, vec2(a, b)) - r1;
}
float arcDist(vec2 p, float ra, float ap) {
  vec2 sc = vec2(sin(ap), cos(ap));
  p.x = abs(p.x);
  return (sc.y * p.x > sc.x * p.y) ? length(p - sc * ra) : abs(length(p) - ra);
}

// ---------------------------------------------------------------- body
// Smooth flat-top hexagon: an L^k norm over the three edge normals. Every inner contour is a
// rounded hexagon too, so the pillow rim and dome have no creases toward the corners.
float hexNorm(vec2 p) {
  p.x *= 1.0 + 0.04 * p.y;
  vec3 d = abs(vec3(p.y, 0.8660254 * p.x + 0.5 * p.y, 0.8660254 * p.x - 0.5 * p.y));
  // Factor out the largest projection so the 13th powers stay finite when a child shrinks.
  float peak = max(d.x, max(d.y, d.z));
  d /= max(peak, 1e-8);
  vec3 d2 = d * d, d4 = d2 * d2;
  vec3 dk = d4 * d4 * d4 * d;
  float h = peak * pow(dk.x + dk.y + dk.z, 1.0 / 13.0);
  return mix(h, length(p) * 0.93, 0.12);             // a touch of circle so the six edges bulge softly
}
float body2D(vec2 p) { return hexNorm(p) - 0.835; }
// Pillow = a superellipse profile (exponent 3) swept over the hexagon norm: thick sides, softly
// domed face, one closed-form surface with no junctions, so gloss shows no seams.
const float BA = 0.835;   // apothem of the outline
const float BC = 0.45;    // half thickness at the center
float frontZ(vec2 xy) {
  float u = hexNorm(xy) / BA;
  return BC * pow(max(1.0 - u * u * u, 0.0), 1.0 / 3.0);
}
float sdBody(vec3 p) {
  float u = hexNorm(p.xy) / BA;
  float z = abs(p.z) / BC;
  return (pow(u * u * u + z * z * z, 1.0 / 3.0) - 1.0) * BC * 0.92;
}

// ---------------------------------------------------------------- face glyphs
// a = (x, y, length, radius)   b = (foldX, foldY, spread, open)
vec2 segVec(vec2 p, vec2 a, vec2 b) {
  vec2 pa = p - a, ba = b - a;
  float h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-8), 0.0, 1.0);
  return pa - ba * h;
}
float glyph(vec2 p, vec4 a, vec4 b) {
  if (a.w < 0.0015) return 1.0;
  vec2 q = p - a.xy;
  float op = max(b.w, 0.06);
  q.y /= op;
  // Let the vertical stroke contract before the horizontal arms grow from its center.
  float vertical = 1.0 - smoothstep(0.0, 0.5, b.z);
  float horizontal = smoothstep(0.5, 1.0, b.z);
  vec2 fold = vec2(b.x, b.y * smoothstep(0.5, 0.88, b.z));
  float halfLength = a.z * 0.5;
  vec2 hinge = fold * halfLength;
  vec2 arm = vec2(horizontal, vertical) * (halfLength * sqrt(max(1.0 - dot(fold, fold), 0.0)));
  vec2 v1 = segVec(q, hinge, -hinge + arm);
  vec2 v2 = segVec(q, hinge, -hinge - arm);
  vec2 vb = dot(v1, v1) < dot(v2, v2) ? v1 : v2;
  float d = length(vb);
  vec2 g = d > 1e-5 ? vb / d : vec2(0.0, 1.0);
  return (d - a.w) / length(vec2(g.x, g.y / op));
}
float faceEval(vec2 f, bool mini, out float eyeR) {
  if (mini) {
    vec2 fl = f - uMiniFace.xy;
    vec4 gb = vec4(0.0, 0.0, 0.0, uMiniFace.z);
    eyeR = 0.062;
    return min(glyph(fl, vec4(-0.2, 0.03, 0.15, eyeR), gb),
               glyph(fl, vec4(0.2, 0.03, 0.15, eyeR), gb));
  }
  vec2 fl = f - uFace.xy;
  float eL = glyph(fl, uGly[0], uGly[1]);
  float eR = glyph(fl, uGly[2], uGly[3]);
  eyeR = eL < eR ? uGly[0].w : uGly[2].w;
  return min(eL, eR);
}
float eyeField(vec2 f, bool mini) { float eyeR; return faceEval(f, mini, eyeR); }

// ---------------------------------------------------------------- props
float sdZ(vec3 p) {
  float w = 0.1, h = 0.11, r = 0.034;
  float d = sdCapsule(p, vec3(-w, h, 0.0), vec3(w, h, 0.0), r);
  d = min(d, sdCapsule(p, vec3(w, h, 0.0), vec3(-w, -h, 0.0), r));
  d = min(d, sdCapsule(p, vec3(-w, -h, 0.0), vec3(w, -h, 0.0), r));
  return d;
}
vec2 pencil(vec3 l) {
  float body = sdHexPrismY(l - vec3(0.0, 0.53, 0.0), 0.058, 0.36) - 0.004;
  vec2 r = vec2(body, 4.0);
  float cone = sdRoundCone(l, 0.007, 0.058, 0.18);
  if (cone < r.x) r = vec2(cone, l.y < 0.065 ? 7.0 : 6.0);
  float fer = sdCylY(l - vec3(0.0, 0.92, 0.0), 0.061, 0.04) - 0.004;
  if (fer < r.x) r = vec2(fer, 8.0);
  float era = sdCylY(l - vec3(0.0, 1.0, 0.0), 0.05, 0.045) - 0.012;
  if (era < r.x) r = vec2(era, 5.0);
  return r;
}
// book frame: x across (spine at 0, mirrored), y up the page, z = page normal (toward viewer)
vec3 bookLocal(vec3 pb) {
  vec3 b = rotX(pb - uP[1].xyz, uP[2].x);
  vec3 h = vec3(abs(b.x), b.y, b.z);
  return rotY(h, uP[2].y);
}
// Light bulb (thinking): uP[0].xyz = globe center, uP[1] = yaw/pitch/roll, uP[2] = (glow, rays, -, pop),
// uP[5].x = presence. Local frame: globe at the origin, screw base below, rays fan out above.
vec2 nearer(vec2 surface, float d, float material) {
  return d < surface.x ? vec2(d, material) : surface;
}
const float BULB_GLASS = 23.0;
const float BULB_RAY = 24.0;
float bulbScale() { return max(uP[5].x * uP[2].w, 0.001); }
vec3 bulbLocal(vec3 pb) {
  vec3 p = rotY(pb - uP[0].xyz, -uP[1].x);
  p = rotX(p, -uP[1].y);
  return rotZ(p, -uP[1].z) / bulbScale();
}
vec2 propThink(vec3 pb) {
  float s = bulbScale();
  if (s < 0.01) return vec2(1e5, BULB_GLASS);
  vec3 l = bulbLocal(pb);
  // glass: globe blended into a tapered neck
  float globe = length(l) - 0.2;
  float neck = sdRoundCone(l - vec3(0.0, -0.245, 0.0), 0.082, 0.13, 0.12);
  vec2 res = vec2(smin(globe, neck, 0.07), BULB_GLASS);
  // screw base: a core with three threads, then the contact tip
  vec3 b = l - vec3(0.0, -0.305, 0.0);
  float core = sdCylY(b, 0.078, 0.062) - 0.006;
  float thread = 1e5;
  for (int i = 0; i < 3; i++) thread = min(thread, sdTorus(rotX(b - vec3(0.0, 0.04 - 0.04 * float(i), 0.0), 1.5708), vec2(0.078, 0.017)));
  res = nearer(res, min(core, thread), 8.0);
  res = nearer(res, sdRoundCone(l - vec3(0.0, -0.405, 0.0), 0.028, 0.052, 0.035), 7.0);
  // rays: five short dashes fanning over the top, sliding out as the bulb lights up
  float e = uP[2].y;
  if (e > 0.01) {
    float d = 1e5;
    for (int i = 0; i < 5; i++) {
      float a = (float(i) - 2.0) * 0.62;
      vec2 dir = vec2(sin(a), cos(a));
      float r0 = 0.285 + 0.035 * (1.0 - e);
      float len = (i == 2 ? 0.105 : 0.085) * e;
      d = min(d, sdCapsule(l, vec3(dir * r0, 0.0), vec3(dir * (r0 + len), 0.0), 0.024 * e));
    }
    res = nearer(res, d, BULB_RAY);
  }
  res.x *= s;
  return res;
}
// Filament drawn on the glass: two supports and a small zigzag coil between them.
float bulbFilament(vec2 p) {
  float d = length(segVec(p, vec2(-0.05, -0.2), vec2(-0.05, -0.02)));
  d = min(d, length(segVec(p, vec2(0.05, -0.2), vec2(0.05, -0.02))));
  d = min(d, length(segVec(p, vec2(-0.05, -0.02), vec2(-0.025, 0.035))));
  d = min(d, length(segVec(p, vec2(-0.025, 0.035), vec2(0.0, -0.01))));
  d = min(d, length(segVec(p, vec2(0.0, -0.01), vec2(0.025, 0.035))));
  d = min(d, length(segVec(p, vec2(0.025, 0.035), vec2(0.05, -0.02))));
  return d;
}
vec3 bulbWorld() { return uBodyPos + transpose(uBodyRot) * uP[0].xyz; }
vec3 bulbLightCol() { return vec3(1.0, 0.72, 0.3); }
vec2 propRead(vec3 pb, vec3 q) {
  float v = uP[5].x;
  vec2 res = vec2(1e5, 3.0);
  // glasses ride on the (squashed) face, just above the surface
  float gz = frontZ(vec2(0.2, 0.035)) + 0.035;
  vec3 g = q - vec3(0.0, 0.035 + (1.0 - v) * 0.6, gz);
  vec3 gs = vec3(abs(g.x) - 0.2, g.y, g.z);
  float ring = sdTorus(gs, vec2(0.148, 0.026));
  vec3 gb = g - vec3(0.0, 0.0, 0.012);
  float bridge = sdCapsule(gb, vec3(-0.06, 0.03, 0.0), vec3(0.06, 0.03, 0.0), 0.019);
  float dg = min(ring, bridge) * min(uBodyScl.x, uBodyScl.y);
  res = vec2(dg, 18.0);
  // open book on a slant: pages face up-forward (Asta reads from above, we can see the text too)
  vec3 h = bookLocal(pb) / max(v, 0.001);
  float pages = sdRoundBox(h - vec3(0.215, 0.0, 0.0), vec3(0.205, 0.26, 0.022), 0.012) * v;
  float cover = sdRoundBox(h - vec3(0.232, 0.0, -0.034), vec3(0.232, 0.28, 0.011), 0.01) * v;
  if (cover < res.x) res = vec2(cover, 10.0);
  if (pages < res.x) res = vec2(pages, 9.0);
  return res;
}
vec2 propWrite(vec3 pb) {
  float v = uP[5].x;
  vec3 lp = rotX(pb - uP[2].xyz, -uP[2].w);
  float dp = sdRoundBox(lp / max(v, 0.001), vec3(0.34, 0.008, 0.24), 0.006) * v;
  vec2 res = vec2(dp, 9.0);
  vec3 u = normalize(uP[1].xyz);
  vec3 t1 = normalize(cross(u, vec3(0.0, 0.0, 1.0)));
  vec3 t2 = cross(t1, u);
  vec3 d = pb - uP[0].xyz;
  float s = max(v, 0.001) * 0.95;
  vec3 l = vec3(dot(d, t1), dot(d, u), dot(d, t2)) / s;
  l.xz = rot2(uP[1].w) * l.xz;
  vec2 pc = pencil(l);
  pc.x *= s;
  if (pc.x < res.x) res = pc;
  return res;
}
vec2 propSearch(vec3 pb) {
  float v = uP[5].x;
  vec3 c = uP[0].xyz;
  float R = uP[0].w * v;
  vec3 l = pb - c;
  vec2 res = vec2(sdTorus(l, vec2(R, 0.036 * v)), 8.0);
  vec2 dir = vec2(cos(uP[1].x), sin(uP[1].x));
  float neck = sdCapsule(l, vec3(dir * (R + 0.02 * v), 0.0), vec3(dir * (R + 0.1 * v), 0.0), 0.032 * v);
  float handle = sdCapsule(l, vec3(dir * (R + 0.11 * v), 0.0), vec3(dir * (R + 0.42 * v), 0.0), 0.05 * v);
  if (neck < res.x) res = vec2(neck, 8.0);
  if (handle < res.x) res = vec2(handle, 12.0);
  return res;
}
vec2 propWeb(vec3 pb) {
  return vec2(length(pb - uP[0].xyz) - uP[0].w * uP[5].x, 11.0);
}
vec2 propVision(vec3 pb) {
  float v = uP[5].x;
  vec3 l = pb - uP[0].xyz;
  l = rotY(l, -uP[1].x);
  l = rotX(l, -uP[1].y);
  l /= max(v, 0.001);
  l.y /= uP[1].z;
  float body = sdRoundBox(l, vec3(0.3, 0.19, 0.11), 0.07);
  vec2 res = vec2(body, 15.0);
  float top = sdRoundBox(l - vec3(-0.11, 0.19, 0.0), vec3(0.09, 0.055, 0.075), 0.035);
  if (top < res.x) res = vec2(top, 15.0);
  float band = sdRoundBox(l - vec3(0.0, -0.04, 0.0), vec3(0.305, 0.075, 0.115), 0.05);
  if (band < res.x) res = vec2(band, 3.0);
  float barrel = sdCylZ(l - vec3(0.03, -0.01, 0.12), 0.125, 0.05) - 0.012;
  if (barrel < res.x) res = vec2(barrel, 8.0);
  float glass = sdCylZ(l - vec3(0.03, -0.01, 0.17), 0.088, 0.012) - 0.01;
  if (glass < res.x) res = vec2(glass, 16.0);
  float btn = sdCylY(l - vec3(0.17, 0.2, 0.0), 0.04, 0.03) - 0.008;
  if (btn < res.x) res = vec2(btn, 12.0);
  float fl = sdRoundBox(l - vec3(-0.19, 0.1, 0.11), vec3(0.055, 0.03, 0.012), 0.012);
  if (fl < res.x) res = vec2(fl, 17.0);
  res.x *= v * min(uP[1].z, 1.0);
  return res;
}
vec2 propMemory(vec3 pb) {
  float v = uP[5].x * uP[0].w;
  vec3 l = rotY(pb - uP[0].xyz, -uP[1].x) / max(v, 0.001);
  float d = sdHexPrismZ(l, 0.13, 0.045) - 0.045;
  return vec2(d * v, 12.0);
}
vec2 propTodo(vec3 pb) {
  float v = uP[5].x * uP[0].w;
  vec3 l = rotY(pb - uP[0].xyz, -uP[1].x) / max(v, 0.001);
  vec2 res = vec2(sdCylZ(l, 0.19, 0.032) - 0.045, 14.0);
  vec3 cl = l - vec3(0.0, 0.0, 0.085);
  float ck = min(sdCapsule(cl, vec3(-0.1, 0.005, 0.0), vec3(-0.03, -0.068, 0.0), 0.036),
                 sdCapsule(cl, vec3(-0.03, -0.068, 0.0), vec3(0.11, 0.085, 0.0), 0.036));
  if (ck < res.x) res = vec2(ck, 13.0);
  res.x *= v;
  return res;
}
vec2 propAsk(vec3 pb) {
  float v = uP[5].x;
  vec3 l = pb - uP[0].xyz;
  l = rotY(l, -uP[1].x);
  l = rotZ(l, -uP[1].y);
  l /= max(v, 0.001);
  vec2 a2 = rot2(0.5236) * (l.xy - vec2(0.0, 0.13));
  float d = length(vec2(arcDist(a2, 0.15, 1.7453), l.z)) - 0.056;
  vec3 e = vec3(0.1149, 0.0336, 0.0);
  d = min(d, sdCapsule(l, e, vec3(0.0, -0.06, 0.0), 0.056));
  d = min(d, sdCapsule(l, vec3(0.0, -0.06, 0.0), vec3(0.0, -0.1, 0.0), 0.056));
  d = min(d, length(l - vec3(0.0, -0.27, 0.0)) - 0.064);
  return vec2(d * v, 12.0);
}
vec2 propSleep(vec3 pb) {
  float v = uP[5].x;
  float d = 1e5;
  for (int i = 0; i < 3; i++) {
    float ph = fract(uP[1].x + float(i) / 3.0);
    float env = smoothstep(0.0, 0.18, ph) * (1.0 - smoothstep(0.7, 1.0, ph));
    float s = (0.55 + 0.8 * ph) * env * v;
    if (s < 0.02) continue;
    vec3 c = uP[0].xyz + vec3(0.32 * ph + 0.05 * sin(ph * 9.0), 0.7 * ph, 0.0);
    vec3 l = rotZ(pb - c, 0.25) / s;
    d = min(d, sdZ(l) * s);
  }
  return vec2(d, 12.0);
}
// signal arcs (waiting for the model): three arcs light up one after another, like a Wi-Fi icon
vec2 propSignal(vec3 pb) {
  float v = uP[5].x;
  vec3 l = pb - uP[0].xyz;
  vec2 q = rot2(1.5708 - uP[0].w) * l.xy;
  float d = 1e5;
  for (int i = 0; i < 3; i++) {
    float on = clamp(uP[1].y * 3.0 - float(i), 0.0, 1.0);
    float tube = 0.036 * v * on;
    if (tube < 0.002) continue;
    float ra = (0.1 + 0.13 * float(i)) * v;
    d = min(d, length(vec2(arcDist(q, ra, 0.72), l.z)) - tube);
  }
  d = min(d, length(l) - 0.05 * v);
  return vec2(d, 12.0);
}

const float TOOL_PANEL = 19.0;
const float TOOL_CONTROL = 20.0;
const float TOOL_ACCENT = 21.0;
const float TOOL_DETAIL = 22.0;

// These props use uP[0] for position, uP[1] for yaw/pitch/roll, and uP[5].x for scale.
vec3 toolLocal(vec3 pb) {
  vec3 p = rotY(pb - uP[0].xyz, -uP[1].x);
  p = rotX(p, -uP[1].y);
  return rotZ(p, -uP[1].z) / uP[5].x;
}
float extrude(float face, float depth) {
  vec2 d = vec2(face, depth);
  return min(max(d.x, d.y), 0.0) + length(max(d, 0.0));
}
float bubble(vec3 l, float side) {
  float card = sdRoundBox(l, vec3(0.245, 0.14, 0.064), 0.058);
  vec3 tail = rotZ(l - vec3(side * 0.143, -0.211, 0.004), -side * 0.33);
  return smin(card, sdRoundCone(tail, 0.012, 0.053, 0.12), 0.028);
}
vec2 propConversations(vec3 l) {
  float a = bubble(l - uP[2].xyz, -1.0);
  float b = bubble(l - uP[3].xyz, 1.0);
  return nearer(vec2(a, TOOL_PANEL), b, TOOL_CONTROL);
}
vec2 propSettings(vec3 l) {
  vec2 res = vec2(sdRoundBox(l, vec3(0.35, 0.22, 0.072), 0.064), TOOL_PANEL);
  float top = sdCapsule(l, vec3(-0.22, 0.092, 0.071), vec3(0.22, 0.092, 0.071), 0.025);
  float bottom = sdCapsule(l, vec3(-0.10, -0.096, 0.071), vec3(0.22, -0.096, 0.071), 0.025);
  res = nearer(res, min(top, bottom), TOOL_CONTROL);
  float first = sdCylZ(l - vec3(uP[2].x, 0.092, 0.09), 0.054, 0.025) - 0.012;
  float second = sdCylZ(l - vec3(uP[2].y, -0.096, 0.09), 0.054, 0.025) - 0.012;
  vec3 moon = l - vec3(-0.231, -0.096, 0.075);
  float crescent = max(length(moon.xy) - 0.054, 0.048 - length(moon.xy - vec2(0.028, 0.022)));
  res = nearer(res, min(first, extrude(crescent, abs(moon.z) - 0.013) - 0.004), TOOL_ACCENT);
  return nearer(res, second, TOOL_DETAIL);
}
vec2 propSchedule(vec3 l) {
  vec2 res = vec2(sdCylZ(l, 0.247, 0.061) - 0.031, TOOL_PANEL);
  float dial = sdCylZ(l - vec3(0.0, 0.0, 0.089), 0.215, 0.019) - 0.009;
  res = nearer(res, dial, TOOL_CONTROL);
  float stem = sdCylY(l - vec3(0.0, 0.288, 0.0), 0.034, 0.033);
  float cap = sdRoundBox(l - vec3(0.0, 0.340 - uP[2].z, 0.0), vec3(0.090, 0.032, 0.051), 0.026);
  res = nearer(res, min(stem, cap), TOOL_ACCENT);
  vec2 tip = 0.157 * vec2(sin(uP[2].x), cos(uP[2].x));
  vec3 hand = l - vec3(0.0, 0.0, 0.12);
  float needle = sdCapsule(hand, vec3(0.0), vec3(tip, 0.0), 0.018);
  float hub = sdCylZ(hand, 0.031, 0.014) - 0.007;
  return nearer(res, min(needle, hub), TOOL_DETAIL);
}
float cross2(vec2 a, vec2 b) { return a.x * b.y - a.y * b.x; }
float cursorHead(vec2 p) {
  const vec2 a = vec2(-0.055, 0.080), b = vec2(-0.047, -0.070), c = vec2(0.080, -0.018);
  float edge = min(min(length(segVec(p, a, b)), length(segVec(p, b, c))), length(segVec(p, c, a)));
  float inside = min(min(cross2(b - a, p - a), cross2(c - b, p - b)), cross2(a - c, p - c));
  return inside >= 0.0 ? -edge : edge;
}
vec2 propBrowser(vec3 l) {
  vec2 res = vec2(sdRoundBox(l, vec3(0.37, 0.24, 0.061), 0.052), TOOL_PANEL);
  float page = sdRoundBox(l - vec3(0.0, -0.059, 0.060), vec3(0.324, 0.143, 0.018), 0.017);
  res = nearer(res, page, TOOL_CONTROL);
  vec3 tab = vec3(abs(l.x + 0.108) - 0.112, l.y - 0.145, l.z - 0.061);
  res = nearer(res, sdRoundBox(tab, vec3(0.098, 0.046, 0.021), 0.019), TOOL_ACCENT);
  vec3 cursor = l - uP[2].xyz;
  float head = extrude(cursorHead(cursor.xy), abs(cursor.z) - 0.013) - 0.009;
  float tail = sdCapsule(cursor, vec3(-0.015, -0.021, 0.0), vec3(0.034, -0.069, 0.0), 0.018);
  return nearer(res, min(head, tail), TOOL_DETAIL);
}

vec2 mapProp(vec3 pb, vec3 q) {
  if (uProp == ${PROP.signal}) return propSignal(pb);
  if (uProp == ${PROP.think}) return propThink(pb);
  if (uProp == ${PROP.read}) return propRead(pb, q);
  if (uProp == ${PROP.write}) return propWrite(pb);
  if (uProp == ${PROP.search}) return propSearch(pb);
  if (uProp == ${PROP.web}) return propWeb(pb);
  if (uProp == ${PROP.vision}) return propVision(pb);
  if (uProp == ${PROP.memory}) return propMemory(pb);
  if (uProp == ${PROP.todo}) return propTodo(pb);
  if (uProp == ${PROP.ask}) return propAsk(pb);
  if (uProp == ${PROP.sleep}) return propSleep(pb);

  vec3 l = toolLocal(pb);
  vec2 hit = vec2(1e5, 0.0);
  if (uProp == ${PROP.conversations}) hit = propConversations(l);
  else if (uProp == ${PROP.settings}) hit = propSettings(l);
  else if (uProp == ${PROP.schedule}) hit = propSchedule(l);
  else if (uProp == ${PROP.browser}) hit = propBrowser(l);
  return vec2(hit.x * uP[5].x, hit.y);
}

// ---------------------------------------------------------------- scene
float miniInfluence() { return smoothstep(0.002, 0.15, uMini.w); }
bool hasProp() { return uProp > ${PROP.none} && uP[5].x > 0.002; }

vec2 map(vec3 p) {
  vec3 pb = uBodyRot * (p - uBodyPos);
  vec3 q = pb / uBodyScl;
  float sc = min(uBodyScl.x, min(uBodyScl.y, uBodyScl.z));
  float d = sdBody(q) * sc;
  vec2 res = vec2(d, 1.0);
  if (uMini.w > 0.002) {
    float dm = sdBody((pb - uMini.xyz) / uMini.w) * uMini.w;
    float k = max(uMiniK * miniInfluence(), 0.001);
    res = vec2(smin(d, dm, k), dm < d ? 2.0 : 1.0);
  }
  if (hasProp()) {
    vec2 pr = mapProp(pb, q);
    if (uProp == ${PROP.memory} && uP[1].w > 0.002) {
      float dd = smin(res.x, pr.x, uP[1].w);
      res = vec2(dd, pr.x < res.x ? pr.y : res.y);
    } else if (pr.x < res.x) {
      res = pr;
    }
  }
  return res;
}
vec3 calcNormal(vec3 p) {
  const vec2 e = vec2(1.0, -1.0) * 0.0007;
  return normalize(e.xyy * map(p + e.xyy).x + e.yyx * map(p + e.yyx).x +
                   e.yxy * map(p + e.yxy).x + e.xxx * map(p + e.xxx).x);
}
// Occluders only: the convex body cannot shadow its own lit side (the wrap term handles the
// terminator), so shadow rays test props and the mini body only.
bool hasOccluders() { return hasProp() || uMini.w > 0.002; }
float mapOcc(vec3 p) {
  vec3 pb = uBodyRot * (p - uBodyPos);
  float d = 1e5;
  if (uMini.w > 0.002) d = sdBody((pb - uMini.xyz) / uMini.w) * uMini.w;
  if (hasProp() && uProp != ${PROP.memory}) d = min(d, mapProp(pb, pb / uBodyScl).x);
  return d;
}
float softShadow(vec3 ro, vec3 rd) {
  if (!hasOccluders()) return 1.0;
  float res = 1.0;
  float t = 0.03;
  for (int i = 0; i < 20; i++) {
    float h = mapOcc(ro + rd * t);
    res = min(res, 5.0 * h / t);
    t += clamp(h, 0.03, 0.3);
    if (res < 0.003 || t > 3.0) break;
  }
  res = clamp(res, 0.0, 1.0);
  return res * res * (3.0 - 2.0 * res);
}
float calcAO(vec3 p, vec3 n) {
  if (!hasOccluders()) return 1.0;
  float occ = 0.0, sca = 1.0;
  for (int i = 0; i < 4; i++) {
    float h = 0.015 + 0.11 * float(i) / 3.0;
    float d = map(p + n * h).x;
    occ += (h - d) * sca;
    sca *= 0.8;
  }
  float strength = hasProp() ? 1.0 : miniInfluence();
  return 1.0 - strength * clamp(2.4 * occ, 0.0, 1.0);
}

// ---------------------------------------------------------------- shading
struct Mat { vec3 alb; float rough; float spec; float sheen; float wrap; float sss; float metal; vec3 emit; float velvet; };

Mat hardMat(vec3 alb, float rough, float spec) {
  Mat m;
  m.alb = alb; m.rough = rough; m.spec = spec; m.sheen = 0.0; m.wrap = 0.15; m.sss = 0.0; m.metal = 0.0; m.emit = vec3(0.0); m.velvet = 0.0;
  return m;
}
Mat bodyMat(vec3 alb) {
  Mat m = hardMat(alb, 0.5, 0.3);
  if (uMat == 0) { m.rough = 0.86; m.spec = 0.14; m.sheen = 0.26; m.wrap = 0.44; m.sss = 0.16; }
  else if (uMat == 3) { m.rough = 0.92; m.spec = 0.03; m.sheen = 0.5; m.wrap = 0.62; m.sss = 0.22; m.velvet = 1.0; }
  else if (uMat == 1) { m.rough = 0.4; m.spec = 0.32; m.sheen = 0.06; m.wrap = 0.55; m.sss = 0.55; }
  else { m.rough = 0.17; m.spec = 1.0; m.sheen = 0.0; m.wrap = 0.2; m.sss = 0.12; }
  return m;
}
float ggx(vec3 n, vec3 v, vec3 l, float r) {
  vec3 h = normalize(v + l);
  float nl = max(dot(n, l), 0.0), nv = max(dot(n, v), 1e-3), nh = max(dot(n, h), 0.0);
  float a = r * r, a2 = a * a;
  float d = nh * nh * (a2 - 1.0) + 1.0;
  float D = a2 / (PI * d * d);
  float k = (r + 1.0) * (r + 1.0) / 8.0;
  return D * nl / (4.0 * (nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
}
vec3 envRefl(vec3 r, float rough) {
  vec3 sky = vec3(0.92, 0.94, 0.98);
  vec3 gnd = uBgCol * 0.5 + 0.03;
  vec3 col = mix(gnd, sky, smoothstep(-0.35, 0.55, r.y)) * 0.6;
  vec3 kz = KEY;
  vec3 kx = normalize(cross(vec3(0.0, 1.0, 0.0), kz));
  vec3 ky = cross(kz, kx);
  float c = dot(r, kz);
  if (c > 0.05) {
    vec2 q = vec2(dot(r, kx), dot(r, ky)) / c;
    float s = 0.04 + rough * 0.9;
    float m = (1.0 - smoothstep(0.55 - s, 0.55 + s, abs(q.x))) * (1.0 - smoothstep(0.38 - s, 0.38 + s, abs(q.y)));
    col += vec3(5.0, 4.85, 4.6) * m / (1.0 + rough * 10.0);
  }
  vec3 sz = normalize(vec3(0.95, 0.15, 0.3));
  vec3 sx = normalize(cross(vec3(0.0, 1.0, 0.0), sz));
  vec3 sy = cross(sz, sx);
  float c2 = dot(r, sz);
  if (c2 > 0.05) {
    vec2 q = vec2(dot(r, sx), dot(r, sy)) / c2;
    float s = 0.03 + rough * 0.8;
    float m = (1.0 - smoothstep(0.12 - s, 0.12 + s, abs(q.x))) * (1.0 - smoothstep(0.9 - s, 0.9 + s, abs(q.y)));
    col += vec3(1.6, 1.7, 1.9) * m / (1.0 + rough * 10.0);
  }
  return col;
}
vec3 lightIt(vec3 n, vec3 v, Mat m, float sh, float ao) {
  float nv = clamp(dot(n, v), 0.0, 1.0);
  float nk = dot(n, KEY);
  float dk = clamp((nk + m.wrap) / (1.0 + m.wrap), 0.0, 1.0);
  // cast shadows only dim the key light, never to black; self-shadow is left to the wrap term
  float shE = mix(1.0, mix(0.4, 1.0, sh), smoothstep(0.0, 0.3, nk));
  float df = clamp((dot(n, FILL) + m.wrap) / (1.0 + m.wrap), 0.0, 1.0);
  vec3 amb = mix(uBgCol * 0.22 + vec3(0.03, 0.025, 0.02), vec3(0.34, 0.36, 0.41), clamp(n.y * 0.5 + 0.5, 0.0, 1.0));
  vec3 col = m.alb * (KEYC * dk * shE + FILLC * df + amb * ao) * (1.0 - m.metal);
  float term = dk * (1.0 - dk) * 4.0;
  col += m.alb * m.alb * KEYC * term * m.sss * 0.45 * shE;
  float fr = pow(1.0 - nv, 2.4);
  col += mix(m.alb, vec3(1.0), 0.35) * fr * m.sheen * 0.32 * (0.4 + 0.6 * ao) * (0.5 + 0.5 * dk);
  float rim = pow(1.0 - nv, 3.0) * clamp(dot(n, RIM) + 0.35, 0.0, 1.0);
  col += RIMC * rim * (0.2 + m.sheen * 0.4) * mix(vec3(1.0), m.alb, 0.6) * ao;
  vec3 F0 = mix(vec3(0.04), m.alb, m.metal);
  vec3 fres = F0 + (1.0 - F0) * pow(1.0 - nv, 5.0);
  col += KEYC * ggx(n, v, KEY, max(m.rough, 0.05)) * fres * m.spec * shE;
  col += envRefl(reflect(-v, n), m.rough) * fres * m.spec * ao * (m.metal > 0.5 ? 1.0 : 0.6);
  if (m.velvet > 0.0) {
    // Charlie sheen (Estevez & Kulla) with Neubelt visibility: fibers standing up from the
    // surface catch the key light near the silhouette instead of at the mirror direction.
    vec3 hv = normalize(v + KEY);
    float nh = clamp(dot(n, hv), 0.0, 1.0);
    float nl = clamp(nk, 0.0, 1.0);
    float sin2 = max(1.0 - nh * nh, 0.0078125);
    const float INV_R = 1.0 / 0.42;
    float D = (2.0 + INV_R) * pow(sin2, INV_R * 0.5) / (2.0 * PI);
    float V = 1.0 / (4.0 * (nl + nv - nl * nv) + 1e-3);
    vec3 tint = mix(m.alb, vec3(1.0), 0.4);
    col += tint * KEYC * D * V * nl * shE * m.velvet * 1.6;
    // The same fibers scatter the sky back at grazing angles: a soft, wide halo along the edge.
    float sky = clamp(n.y * 0.5 + 0.6, 0.0, 1.0);
    col += tint * pow(1.0 - nv, 2.2) * 0.22 * m.velvet * ao * sky;
  }
  col += m.emit;
  return col;
}
vec3 toneMap(vec3 c) {
  // keep colors exact below the knee, roll highlights off softly (preserves the felt's saturation)
  const float K = 0.78;
  vec3 hi = K + (1.0 - K) * (1.0 - exp(-(c - K) / (1.0 - K)));
  c = mix(c, hi, step(K, c));
  return pow(clamp(c, 0.0, 1.0), vec3(1.0 / 2.2));
}

Mat toolMaterial(vec3 pb, float mid, float pix) {
  vec3 l = toolLocal(pb);
  float aa = min(pix / uP[5].x, 0.027);
  vec3 color;
  if (uProp == ${PROP.conversations}) {
    bool first = mid == TOOL_PANEL;
    l -= first ? uP[2].xyz : uP[3].xyz;
    float dx = min(abs(l.x), abs(abs(l.x) - 0.092));
    float dots = 1.0 - smoothstep(0.025 - aa, 0.025 + aa, length(vec2(dx, l.y)));
    vec3 bubbleColor = first ? vec3(0.78, 0.73, 0.91) : vec3(0.55, 0.63, 0.83);
    color = mix(bubbleColor, vec3(0.31, 0.32, 0.49), dots * smoothstep(0.040, 0.061, l.z));
  } else if (uProp == ${PROP.settings}) {
    if (mid == TOOL_PANEL) color = vec3(0.80, 0.77, 0.87);
    else if (mid == TOOL_CONTROL) color = vec3(0.48, 0.46, 0.62);
    else if (mid == TOOL_ACCENT) color = vec3(0.91, 0.66, 0.32);
    else color = vec3(0.52, 0.59, 0.86);
  } else if (uProp == ${PROP.schedule}) {
    if (mid == TOOL_PANEL) color = vec3(0.36, 0.61, 0.57);
    else if (mid == TOOL_ACCENT) color = vec3(0.88, 0.65, 0.34);
    else if (mid == TOOL_DETAIL) color = vec3(0.19, 0.33, 0.34);
    else {
      vec2 xy = abs(l.xy);
      float tick = min(length(xy - vec2(0.183, 0.0)), length(xy - vec2(0.0, 0.183)));
      float ticks = 1.0 - smoothstep(0.015 - aa, 0.015 + aa, tick);
      vec2 target = 0.186 * vec2(sin(uP[2].y), cos(uP[2].y));
      float size = 0.019 + 0.012 * uP[2].w;
      float dotMark = 1.0 - smoothstep(size - aa, size + aa, length(l.xy - target));
      color = mix(vec3(0.94, 0.92, 0.86), vec3(0.43, 0.56, 0.53), ticks);
      color = mix(color, vec3(0.88, 0.53, 0.26), dotMark);
    }
  } else {
    if (mid == TOOL_PANEL) color = vec3(0.44, 0.61, 0.75);
    else if (mid == TOOL_DETAIL) color = vec3(0.19, 0.27, 0.37);
    else if (mid == TOOL_ACCENT) {
      float selected = mix(1.0 - uP[3].y, uP[3].y, step(-0.108, l.x));
      color = mix(vec3(0.64, 0.75, 0.85), vec3(0.90, 0.94, 0.96), selected);
    } else {
      float row = (l.y + 0.06 - uP[3].x) / 0.083;
      float y = (fract(row) - 0.5) * 0.083;
      float end = mix(0.10, 0.24, mod(floor(row), 2.0));
      float line = length(vec2(l.x - clamp(l.x, -0.23, end), y));
      float ink = 1.0 - smoothstep(0.014 - aa, 0.014 + aa, line);
      float clip = (1.0 - smoothstep(0.098, 0.132, abs(l.y + 0.059))) * smoothstep(0.068, 0.077, l.z);
      color = mix(vec3(0.88, 0.91, 0.93), vec3(0.49, 0.63, 0.73), ink * clip);
    }
  }
  return bodyMat(srgb(color));
}

Mat bulbMaterial(vec3 pb, float mid, float pix) {
  float g = uP[2].x;
  vec3 warm = bulbLightCol();
  if (mid > 23.5) {
    Mat m = bodyMat(srgb(vec3(1.0, 0.8, 0.26)));
    m.emit = srgb(vec3(1.0, 0.74, 0.2)) * 0.55 * g;
    return m;
  }
  vec3 l = bulbLocal(pb);
  float aa = pix / bulbScale();
  float fd = bulbFilament(l.xy);
  float wire = (1.0 - smoothstep(0.009 - aa, 0.009 + aa, fd)) * smoothstep(0.0, 0.06, l.z);
  float core = exp(-fd * fd / 0.0016) * smoothstep(-0.05, 0.08, l.y);   // hot glow around the coil
  vec3 off = srgb(vec3(0.95, 0.95, 0.92));
  vec3 on = srgb(vec3(1.0, 0.8, 0.32));
  Mat m = hardMat(mix(off, on, g), 0.12, 1.0);
  m.wrap = 0.5;
  m.sss = 0.5;
  m.alb = mix(m.alb, mix(srgb(vec3(0.52, 0.48, 0.45)), srgb(vec3(1.0, 0.95, 0.8)), g), wire);
  // the glass glows from the coil outward; the rim of the globe stays deeper amber
  float inner = 0.35 + 0.65 * smoothstep(0.08, 0.2, l.z);
  m.emit = srgb(vec3(1.0, 0.68, 0.18)) * g * (0.5 * inner + 1.4 * core) + vec3(1.0, 0.92, 0.7) * wire * g * 1.8;
  return m;
}

vec3 shadeProp(vec3 n, vec3 v, float mid, float sh, float ao, vec3 pb, float pix) {
  if (uProp == ${PROP.think} && mid > 22.5) return lightIt(n, v, bulbMaterial(pb, mid, pix), sh, ao);
  if (mid >= TOOL_PANEL) return lightIt(n, v, toolMaterial(pb, mid, pix), sh, ao);
  Mat m = hardMat(vec3(0.5), 0.5, 0.3);
  if (mid < 3.5) m = hardMat(vec3(0.012), 0.18, 1.0);
  else if (mid < 4.5) m = hardMat(srgb(vec3(0.98, 0.76, 0.2)), 0.26, 0.85);
  else if (mid < 5.5) m = hardMat(srgb(vec3(0.95, 0.6, 0.64)), 0.6, 0.15);
  else if (mid < 6.5) m = hardMat(srgb(vec3(0.93, 0.8, 0.62)), 0.7, 0.1);
  else if (mid < 7.5) m = hardMat(vec3(0.03), 0.35, 0.7);
  else if (mid < 8.5) { m = hardMat(srgb(vec3(0.86, 0.87, 0.88)), 0.26, 1.0); m.metal = 1.0; }
  else if (mid < 9.5) {
    vec3 alb = srgb(vec3(0.97, 0.96, 0.93));
    if (uProp == 3) {
      vec3 lp = rotX(pb - uP[2].xyz, -uP[2].w);
      float ink = 0.0;
      for (int i = 0; i < 3; i++) {
        float len = clamp(uP[3].x - float(i), 0.0, 1.0) * 0.36;
        if (len <= 0.001) continue;
        float rowZ = -0.1 + float(i) * 0.075;
        float cx = clamp(lp.x, -0.18, -0.18 + len);
        float wave = 0.008 * sin(cx * 70.0) + 0.004 * sin(cx * 151.0);
        float dl = length(vec2(lp.x - cx, lp.z - rowZ - wave)) - 0.0075;
        ink = max(ink, 1.0 - smoothstep(-pix, pix, dl));
      }
      alb = mix(alb, srgb(vec3(0.2, 0.22, 0.3)), ink * step(0.0, lp.y));
    } else if (uProp == 2) {
      vec3 h = bookLocal(pb) / max(uP[5].x, 0.001);
      float ink = 0.0;
      for (int i = 0; i < 7; i++) {
        float y = 0.19 - float(i) * 0.062;
        float x1 = 0.36 - 0.1 * fract(float(i) * 0.618 + 0.3) * step(0.5, fract(float(i) * 0.37 + 0.2));
        float cx = clamp(h.x, 0.06, x1);
        float dl = length(vec2(h.x - cx, h.y - y)) - 0.009;
        ink = max(ink, 1.0 - smoothstep(-pix, pix, dl));
      }
      alb = mix(alb, srgb(vec3(0.55, 0.53, 0.5)), ink * smoothstep(0.012, 0.02, h.z));
    }
    m = hardMat(alb, 0.75, 0.08);
    m.wrap = 0.3;
  }
  else if (mid < 10.5) m = bodyMat(srgb(vec3(0.2, 0.47, 0.56)));
  else if (mid < 11.5) {
    vec3 l = pb - uP[0].xyz;
    l = rotZ(l, -uP[1].y);
    l = rotY(l, -uP[1].x);
    vec3 sn = normalize(l);
    float lat = asin(clamp(sn.y, -1.0, 1.0));
    float lon = atan(sn.z, sn.x);
    float R = uP[0].w * uP[5].x;
    float wp = pix / max(R, 0.01);
    float mer = abs(fract(lon / (PI / 3.0) + 0.5) - 0.5) * (PI / 3.0) * cos(lat);
    float par = abs(fract(lat / (PI / 6.0) + 0.5) - 0.5) * (PI / 6.0);
    float line = 1.0 - smoothstep(0.045 - wp, 0.045 + wp, min(mer, par));
    m = bodyMat(mix(srgb(vec3(0.38, 0.62, 0.96)), srgb(vec3(0.97, 0.96, 0.92)), line));
  }
  else if (mid < 12.5) m = bodyMat(uAccCol);
  else if (mid < 13.5) m = bodyMat(srgb(vec3(0.98, 0.97, 0.95)));
  else if (mid < 14.5) m = bodyMat(srgb(vec3(0.42, 0.8, 0.55)));
  else if (mid < 15.5) m = bodyMat(srgb(vec3(0.95, 0.93, 0.9)));
  else if (mid < 16.5) m = hardMat(vec3(0.01, 0.014, 0.025), 0.06, 1.0);
  else if (mid < 17.5) { m = hardMat(vec3(0.9), 0.2, 0.5); m.emit = vec3(3.2, 3.1, 2.9) * uFlash; }
  else m = hardMat(uEyeCol, 0.2, 1.0);   // glasses follow the eye color (dark body → light frames)
  return lightIt(n, v, m, sh, ao);
}

// Crossed yarns alternate which strand sits on top. Return height and its surface slopes.
vec3 weavePlane(vec2 p) {
  vec2 wave = cos(p * PI);
  vec2 derivative = -PI * sin(p * PI);
  vec2 squared = wave * wave;
  vec2 threads = squared * squared;
  float crossing = wave.x * wave.y;
  vec2 weights = vec2(0.39 + 0.22 * crossing, 0.39 - 0.22 * crossing);
  vec2 slope = weights * 4.0 * wave * squared * derivative
    + 0.22 * (threads.x - threads.y) * derivative * wave.yx;
  return vec3(dot(threads, weights), slope);
}
vec4 weaveSurface(vec3 p, vec3 n) {
  vec3 weights = n * n;
  weights *= weights;
  weights /= weights.x + weights.y + weights.z;
  vec3 yz = weavePlane(p.yz);
  vec3 zx = weavePlane(p.zx);
  vec3 xy = weavePlane(p.xy);
  float height = dot(weights, vec3(yz.x, zx.x, xy.x));
  vec3 slope = weights.x * vec3(0.0, yz.yz) + weights.y * vec3(zx.z, 0.0, zx.y)
    + weights.z * vec3(xy.yz, 0.0);
  return vec4(height, slope);
}

// Plush fiber direction, set by the surface pass for strandLight.
vec3 gFurT = vec3(0.0, -1.0, 0.0);
// Kajiya-Kay strand highlights. The bright lobe sits where fibers run across the half vector;
// the second, dye-tinted lobe is shifted toward the root, as light that passed through a fiber.
vec3 strandLight(vec3 T, vec3 n, vec3 v, vec3 alb, float sh) {
  vec3 hv = normalize(v + KEY);
  float vis = smoothstep(-0.15, 0.45, dot(n, KEY)) * mix(0.45, 1.0, sh);
  float t1 = dot(T, hv);
  float s1 = pow(max(1.0 - t1 * t1, 0.0), 7.0);
  float t2 = dot(normalize(T - n * 0.3), hv);
  float s2 = pow(max(1.0 - t2 * t2, 0.0), 2.5);
  return KEYC * vis * (vec3(1.0, 0.97, 0.92) * s1 * 0.07 + alb * s2 * 0.16);
}
vec3 shadeN(vec3 p, vec3 n, vec3 rd, float mid, float t, bool lensOn, vec3 lensC);
vec3 shade(vec3 p, vec3 rd, float mid, float t, bool lensOn, vec3 lensC) {
  return shadeN(p, calcNormal(p), rd, mid, t, lensOn, lensC);
}
vec3 shadeN(vec3 p, vec3 n, vec3 rd, float mid, float t, bool lensOn, vec3 lensC) {
  vec3 v = -rd;
  float sh = softShadow(p + n * 0.004, KEY);
  float ao = calcAO(p, n);
  vec3 pb = uBodyRot * (p - uBodyPos);
  mat3 B2W = transpose(uBodyRot);
  float pix = t * 2.0 * uTanHalf / uView.w;
  if (mid > 2.5) return shadeProp(n, v, mid, sh, ao, pb, pix);

  bool mini = mid > 1.5;
  vec3 q;
  float scl;
  if (mini) { q = (pb - uMini.xyz) / uMini.w; scl = uMini.w; }
  else { q = pb / uBodyScl; scl = min(uBodyScl.x, min(uBodyScl.y, uBodyScl.z)); }
  vec3 alb = uBodyCol;
  vec3 nb = n;
  float front = smoothstep(0.1, 0.28, q.z);
  float lod = uPxPerUnit * scl;
  float nap = 0.0;
  float fib = 0.5, fibDetail = 0.0, pile = 0.5;
  if (uMat == 0) {
    // The concept demo drew the weave at 48 threads per unit on a 420px stage. In the app the
    // actor is 100-150px tall, so each thread fell under 2px and the LOD fade removed the weave.
    // Keep every thread about 3.6 device pixels wide; the density is fixed per canvas size (not
    // per frame), so the cloth does not swim while Asta squashes and stretches.
    float threadsPerUnit = clamp(uPxPerUnit / 3.6, 14.0, 48.0);
    float facing = clamp(dot(n, v), 0.0, 1.0);
    float pixelsPerThread = lod * mix(0.25, 1.0, facing) / threadsPerUnit;
    float detail = smoothstep(1.6, 2.9, pixelsPerThread);
    if (detail > 0.001) {
      vec4 weave = weaveSurface(q * threadsPerUnit, uBodyRot * n);
      // Coarser threads on screen need more relief to read at 100-150px.
      const float relief = 1.7;
      alb *= 1.0 + 0.062 * relief * (weave.x - 0.30) * detail;
      vec3 g = (B2W * weave.yzw) * (0.041 * relief * detail);
      nb = normalize(nb - (g - dot(g, nb) * nb));
    }
    // Fine nap only modulates the grazing-angle reflection.
    float napDetail = smoothstep(1.4, 2.6, lod / 71.0) * (1.0 - smoothstep(0.34, 0.83, facing));
    if (napDetail > 0.001) {
      float fibers = noised(q * vec3(78.0, 64.0, 81.0) + 19.0).x;
      nap = (fibers - 0.5) * 0.17 * napDetail;
    }
    if (uSeam > 0.5 && !mini) {
      float d2 = body2D(q.xy);
      float x = d2 + 0.115;
      // Keep the seam at least ~1.5px wide so it stays visible on the small header avatar.
      float w = max(0.011, 1.5 / lod);
      float ex = exp(-x * x / (w * w));
      vec2 e2 = vec2(0.003, 0.0);
      vec2 gd = vec2(body2D(q.xy + e2.xy) - body2D(q.xy - e2.xy), body2D(q.xy + e2.yx) - body2D(q.xy - e2.yx));
      gd /= max(length(gd), 1e-5);
      float vis = front;
      float slope = 0.0035 * 2.0 * x / (w * w) * ex * vis;
      nb = normalize(nb - B2W * vec3(gd * slope, 0.0));
      alb *= 1.0 - 0.16 * ex * vis;
    }
  } else if (uMat == 3) {
    float facing = clamp(dot(n, v), 0.0, 1.0);
    // Plush reads through how its combed fibers catch light, not through dye blotches. So the
    // surface keeps a flat dye and the texture lives in the lighting:
    // 1. Brushed patches: broad areas where the pile leans more or less, scaling the sheen only.
    pile = noised(q * vec3(2.4, 1.7, 2.4) + 11.0).x;
    // 2. Pile grain: short tips (3:1 along the combing direction) about 2.4 device pixels across,
    //    at low contrast. It nudges the strand highlight below more than it changes the dye.
    float fibF = clamp(uPxPerUnit / 2.4, 24.0, 110.0);
    fibDetail = smoothstep(1.4, 2.3, uPxPerUnit / fibF * mix(0.35, 1.0, facing));
    if (fibDetail > 0.001) fib = noised(q * vec3(fibF, fibF * 0.33, fibF) + 5.0).x;
    alb *= (1.0 + (fib - 0.5) * 0.09 * fibDetail) * 0.94;
    // 3. Fiber direction: combed down along the surface and lifted a little off it.
    vec3 nB = uBodyRot * n;
    vec3 t = vec3(0.0, -1.0, 0.0) + nB * nB.y;
    t = dot(t, t) > 1e-6 ? normalize(t) : vec3(1.0, 0.0, 0.0);
    float lift = 0.4 + (pile - 0.5) * 0.5 + (fib - 0.5) * 0.35 * fibDetail;
    gFurT = normalize(B2W * (t + nB * lift));
    if (uSeam > 0.5 && !mini) {
      // A seam on fur is a parting: a soft dark groove the pile leans away from.
      float x = body2D(q.xy) + 0.115;
      float w = max(0.016, 2.0 / lod);
      float ex = exp(-x * x / (w * w));
      alb *= 1.0 - 0.28 * ex * front;
    }
  } else if (uMat == 1) {
    float f1 = smoothstep(1.3, 3.0, lod / 60.0);
    alb *= 1.0 + 0.04 * (noised(q * 60.0).x - 0.5) * f1;
  }

  vec2 f = q.xy;
  float mag = max(uP[1].y, 1.0);
  if (lensOn && !mini) f = lensC.xy + (f - lensC.xy) / mag;
  float eyeR;
  float e = faceEval(f, mini, eyeR);
  if (uMat == 3) e += (fib - 0.5) * 0.006 * fibDetail;   // fibers creep over the eye edge
  float aa = pix / scl / max(dot(n, v), 0.35) / (lensOn && !mini ? mag : 1.0);
  float eyeM = (1.0 - smoothstep(-aa, aa, e)) * front;
  alb *= 1.0 - 0.3 * exp(-max(e, 0.0) / 0.02) * front;
  if (!mini) {
    vec2 bq = vec2(abs(f.x) - 0.43, f.y + 0.17) / vec2(0.15, 0.1);
    float bl = (1.0 - smoothstep(0.3, 1.0, length(bq))) * front;
    alb = mix(alb, uBlushCol, min(bl * uFace.z * 0.5, 0.85));
  }
  Mat material = bodyMat(alb);
  material.sheen += nap;
  material.velvet *= mix(0.7, 1.3, pile);
  vec3 col = lightIt(nb, v, material, sh, ao);
  if (uMat == 3) col += strandLight(gFurT, nb, v, alb, sh);
  if (uProp == ${PROP.think} && hasProp() && uP[2].x > 0.001) {
    // the lit bulb throws a warm wash on the side facing it
    vec3 L = bulbWorld() - p;
    float dist = length(L);
    float ndl = clamp((dot(nb, L / dist) + 0.25) / 1.25, 0.0, 1.0);
    float k = uP[2].x * bulbScale() * ndl / (1.0 + 2.2 * dist * dist);
    col += alb * bulbLightCol() * k * 1.3;
  }
  if (eyeM > 0.001) {
    vec2 hh = vec2(0.0025, 0.0);
    vec2 grad = vec2(eyeField(f + hh.xy, mini) - eyeField(f - hh.xy, mini),
                     eyeField(f + hh.yx, mini) - eyeField(f - hh.yx, mini));
    grad /= max(length(grad), 1e-5);
    float s = clamp(-e / max(eyeR, 0.004), 0.0, 1.0);
    float tilt = pow(1.0 - s, 1.4) * 1.7;
    vec3 ne = normalize(n + B2W * vec3(grad * tilt, 0.0));
    col = mix(col, lightIt(ne, v, hardMat(uEyeCol, 0.13, 1.0), mix(1.0, sh, 0.6), ao), eyeM);
  }
  return col;
}

float floorShadow(vec3 ro, vec3 rd) {
  if (uShadow <= 0.0 || rd.y >= -1e-4) return 0.0;
  float tf = (uFloorY - ro.y) / rd.y;
  vec3 pf = ro + rd * tf;
  float gap = max(uBodyPos.y - 0.845 * uBodyScl.y - uFloorY, 0.0);
  vec2 rad = vec2(0.82 * uBodyScl.x, 0.4 * uBodyScl.z) * (1.0 + gap * 0.9);
  vec2 d = (pf.xz - uBodyPos.xz) / rad;
  float s = exp(-dot(d, d) * 1.6) / (1.0 + gap * 3.0);
  if (uMini.w > 0.01) {
    vec3 mw = uBodyPos + transpose(uBodyRot) * uMini.xyz;
    float mg = max(mw.y - 0.845 * uMini.w - uFloorY, 0.0);
    vec2 r2 = vec2(0.82, 0.4) * uMini.w * (1.0 + mg * 0.9);
    vec2 d2 = (pf.xz - mw.xz) / r2;
    s = max(s, miniInfluence() * exp(-dot(d2, d2) * 1.6) / (1.0 + mg * 3.0));
  }
  return s * uShadow;
}

void main() {
  vec2 fc = gl_FragCoord.xy - uView.xy;
  vec2 uv = fc / uView.zw * 2.0 - 1.0;
  uv.x *= uView.z / uView.w;
  vec3 ro = uCamPos;
  vec3 rd = normalize(uCamFwd + uTanHalf * (uv.x * uCamRight + uv.y * uCamUp));
  float pixA = 2.0 * uTanHalf / uView.w;
  float shA = floorShadow(ro, rd);
  vec4 res = vec4(0.0, 0.0, 0.0, shA);

  vec3 bc = vec3(0.0, 0.3, 0.0);
  float bR = 2.8;
  vec3 oc = ro - bc;
  float b = dot(oc, rd);
  float c = dot(oc, oc) - bR * bR;
  float disc = b * b - c;
  if (disc > 0.0) {
    float sq = sqrt(disc);
    float t = max(-b - sq, 0.0);
    float tEnd = -b + sq;
    float bestR = 1e9, bestT = t, bestM = 0.0;
    bool hit = false;
    vec2 h = vec2(1e5, 0.0);
    for (int i = 0; i < 128; i++) {
      h = map(ro + rd * t);
      float r = h.x / (pixA * t);
      if (r < bestR) { bestR = r; bestT = t; bestM = h.y; }
      if (h.x < 0.00035 * t) { hit = true; break; }
      t += h.x * 0.82;
      if (t > tEnd) break;
    }
    float tS = hit ? t : bestT;
    float mS = hit ? h.y : bestM;
    float cov = hit ? 1.0 : clamp(1.0 - bestR, 0.0, 1.0);

    bool lensOn = false;
    vec3 lensC = vec3(0.0);
    float lensT = 1e9;
    vec2 lensUV = vec2(0.0);
    if (uProp == 4 && uP[5].x > 0.01) {
      vec3 rob = uBodyRot * (ro - uBodyPos);
      vec3 rdb = uBodyRot * rd;
      lensC = uP[0].xyz;
      float tl = (lensC.z - rob.z) / rdb.z;
      vec3 pl = rob + rdb * tl;
      float R = uP[0].w * uP[5].x;
      if (tl > 0.0 && length(pl.xy - lensC.xy) < R * 0.985) {
        lensOn = true;
        lensT = tl;
        lensUV = (pl.xy - lensC.xy) / R;
      }
    }

    if (cov > 0.002) {
      vec3 col = shade(ro + rd * tS, rd, mS, tS, lensOn && lensT < tS, lensC);
      res.rgb = toneMap(col) * cov;
      res.a = cov + shA * (1.0 - cov);
    }
    if (lensOn && (lensT < tS || cov < 0.999)) {
      vec2 g = rot2(0.785) * lensUV;
      float streak = (1.0 - smoothstep(0.1, 0.16, abs(g.x + 0.32))) + (1.0 - smoothstep(0.03, 0.07, abs(g.x + 0.02))) * 0.8;
      streak *= smoothstep(0.95, 0.7, length(lensUV)) * smoothstep(-0.2, 0.5, -g.y + 0.6);
      float edge = smoothstep(0.75, 0.98, length(lensUV));
      float ga = clamp(0.06 + streak * 0.5 + edge * 0.12, 0.0, 0.8);
      vec3 gcol = mix(vec3(0.85, 0.92, 1.0), vec3(1.0), streak);
      res = vec4(gcol * ga, ga) + res * (1.0 - ga);
    }
  }
  if (uProp == ${PROP.think} && hasProp() && uP[2].x > 0.001) {
    // soft halo around the lit bulb, layered over everything in premultiplied alpha
    vec3 oc2 = bulbWorld() - ro;
    float dperp = length(oc2 - rd * dot(oc2, rd));
    float R = 0.46 * bulbScale();
    float h = uP[2].x * 0.42 * exp(-dperp * dperp / (R * R));
    vec3 hc = toneMap(bulbLightCol() * 1.15);
    res = vec4(hc * h, h) + res * (1.0 - h);
  }
  outColor = res;
}`;

  return { VS, fragmentForProp, PROP };
})();
