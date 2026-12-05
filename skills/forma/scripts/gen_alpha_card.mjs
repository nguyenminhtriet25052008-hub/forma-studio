#!/usr/bin/env node
/**
 * gen_alpha_card.mjs — Zero-Dependency Universal RGBA Alpha-Cutout PBR Card Generator for Forma
 * Generates matched albedo.png (RGBA sRGB + Alpha mask), normal_gl.png (OpenGL +Y Up Linear),
 * and arm.png (R=AO, G=Roughness, B=Metallic Linear) ready for pack_pbr_glb.mjs (alphaMode: "MASK").
 *
 * Presets (multi-genre):
 *   Hard-Surface / Architecture : grille:hex | grille:lattice | vent:louvers
 *   Botanical / Nature          : foliage:broadleaf | foliage:fern | foliage:pine
 *   Surface Decals / Wear       : decal:crack | decal:grime
 *
 * Usage:
 *   node gen_alpha_card.mjs <preset> <outDir> [--size 512|1024] [--seed 42]
 */
import fs from 'fs';
import path from 'path';
import zlib from 'zlib';

// ---- Pure-JS CRC32 & PNG Encoder (RGB or RGBA, Sub-filter) ----
const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) c = (c & 1) ? (0xEDB88320 ^ (c >>> 1)) : (c >>> 1);
  CRC_TABLE[n] = c >>> 0;
}
function crc32(buf) {
  let c = 0xFFFFFFFF;
  for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xFF] ^ (c >>> 8);
  return (c ^ 0xFFFFFFFF) >>> 0;
}
function pngChunk(type, data) {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length, 0);
  const tb = Buffer.from(type, 'ascii');
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([tb, data])), 0);
  return Buffer.concat([len, tb, data, crc]);
}
function encodePNG(w, h, channels, data) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; ihdr[9] = channels === 4 ? 6 : 2; // 6=RGBA, 2=RGB
  const stride = w * channels;
  const raw = Buffer.alloc(h * (1 + stride));
  for (let y = 0; y < h; y++) {
    const rowOff = y * (1 + stride);
    raw[rowOff] = 1; // Sub filter
    const srcOff = y * stride;
    for (let i = 0; i < stride; i++) {
      const a = i >= channels ? data[srcOff + i - channels] : 0;
      raw[rowOff + 1 + i] = (data[srcOff + i] - a) & 0xFF;
    }
  }
  const idat = zlib.deflateSync(raw, { level: 6 });
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', idat),
    pngChunk('IEND', Buffer.alloc(0))
  ]);
}

// ---- Deterministic PRNG & Noise Helpers ----
function makeRng(seed) {
  let s = (seed >>> 0) || 1;
  return () => { s = (Math.imul(1664525, s) + 1013904223) >>> 0; return s / 4294967296; };
}
function hash2(x, y, seed = 1) {
  let h = Math.imul(x, 374761393) + Math.imul(y, 668265263) + Math.imul(seed, 1442695041);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}
function vnoise(x, y, seed = 1) {
  const xi = Math.floor(x), yi = Math.floor(y);
  const xf = x - xi, yf = y - yi;
  const u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf);
  const a = hash2(xi, yi, seed), b = hash2(xi + 1, yi, seed);
  const c = hash2(xi, yi + 1, seed), d = hash2(xi + 1, yi + 1, seed);
  return (a * (1 - u) + b * u) * (1 - v) + (c * (1 - u) + d * u) * v;
}
function fbm(x, y, oct = 4, seed = 1) {
  let val = 0, amp = 0.5, freq = 1;
  for (let i = 0; i < oct; i++) { val += amp * vnoise(x * freq, y * freq, seed + i * 17); freq *= 2.02; amp *= 0.5; }
  return val;
}
const clamp01 = (v) => v < 0 ? 0 : (v > 1 ? 1 : v);
const smoothstep = (e0, e1, x) => { const t = clamp01((x - e0) / (e1 - e0)); return t * t * (3 - 2 * t); };

function createCanvas(size) {
  return {
    size,
    rgba: new Uint8Array(size * size * 4),
    height: new Float32Array(size * size),
    rough: new Float32Array(size * size).fill(0.55),
    metal: new Float32Array(size * size).fill(0.0),
    ao: new Float32Array(size * size).fill(1.0)
  };
}

function paintPixel(cv, x, y, r, g, b, a, hVal, roughVal, metalVal, aoVal) {
  if (x < 0 || y < 0 || x >= cv.size || y >= cv.size) return;
  const i = y * cv.size + x;
  if (a <= 0.01) return;
  const prevA = cv.rgba[i * 4 + 3] / 255;
  // Front-to-back height overwrite or alpha blend
  if (hVal >= cv.height[i] - 0.02 || prevA < 0.5) {
    const outA = Math.max(prevA, a);
    const blend = prevA < 0.05 ? 1.0 : a;
    cv.rgba[i * 4]     = Math.round(clamp01((cv.rgba[i * 4] / 255) * (1 - blend) + r * blend) * 255);
    cv.rgba[i * 4 + 1] = Math.round(clamp01((cv.rgba[i * 4 + 1] / 255) * (1 - blend) + g * blend) * 255);
    cv.rgba[i * 4 + 2] = Math.round(clamp01((cv.rgba[i * 4 + 2] / 255) * (1 - blend) + b * blend) * 255);
    cv.rgba[i * 4 + 3] = Math.round(clamp01(outA) * 255);
    cv.height[i] = Math.max(cv.height[i], hVal);
    cv.rough[i] = roughVal;
    cv.metal[i] = metalVal;
    cv.ao[i] = aoVal;
  }
}

// ---- Segment & Botanical Leaf Rasterizers ----
function drawSegment(cv, x0, y0, x1, y1, r0, r1, col, hBase, rough = 0.85, metal = 0.0) {
  const S = cv.size;
  const pad = Math.ceil(Math.max(r0, r1) * S) + 2;
  const minX = Math.max(0, Math.floor(Math.min(x0, x1) * S) - pad);
  const maxX = Math.min(S - 1, Math.ceil(Math.max(x0, x1) * S) + pad);
  const minY = Math.max(0, Math.floor(Math.min(y0, y1) * S) - pad);
  const maxY = Math.min(S - 1, Math.ceil(Math.max(y0, y1) * S) + pad);
  const dx = x1 - x0, dy = y1 - y0, len2 = dx * dx + dy * dy || 1e-8;
  for (let py = minY; py <= maxY; py++) {
    const uy = py / S;
    for (let px = minX; px <= maxX; px++) {
      const ux = px / S;
      const t = clamp01(((ux - x0) * dx + (uy - y0) * dy) / len2);
      const cx = x0 + dx * t, cy = y0 + dy * t;
      const rad = r0 + (r1 - r0) * t;
      const d = Math.hypot(ux - cx, uy - cy);
      if (d <= rad + 1.5 / S) {
        const edge = 1 - smoothstep(rad - 1.2 / S, rad + 1.2 / S, d);
        const profile = Math.sqrt(Math.max(0, 1 - (d / Math.max(rad, 1e-5)) ** 2));
        const shade = 0.72 + 0.28 * profile;
        paintPixel(cv, px, py, col[0] * shade, col[1] * shade, col[2] * shade, edge, hBase + 0.18 * profile, rough, metal, 0.7 + 0.3 * profile);
      }
    }
  }
}

function drawBotanicalLeaf(cv, cx, cy, angle, len, wid, baseCol, hLayer, seed) {
  const S = cv.size;
  const ca = Math.cos(angle), sa = Math.sin(angle);
  const rad = Math.max(len, wid) * 1.15;
  const minX = Math.max(0, Math.floor((cx - rad) * S));
  const maxX = Math.min(S - 1, Math.ceil((cx + rad) * S));
  const minY = Math.max(0, Math.floor((cy - rad) * S));
  const maxY = Math.min(S - 1, Math.ceil((cy + rad) * S));

  for (let py = minY; py <= maxY; py++) {
    const wy = py / S - cy;
    for (let px = minX; px <= maxX; px++) {
      const wx = px / S - cx;
      // Rotate into leaf local coords: u in [0, len] along midrib, v perpendicular
      const u = (wx * ca + wy * sa) / len;
      const v = (-wx * sa + wy * ca) / wid;
      if (u < -0.02 || u > 1.03) continue;
      // Smooth realistic botanical ovate-acuminate leaf silhouette (rounded belly, gently pointed drip tip!)
      const halfW = u > 0 && u < 1
        ? Math.sin(Math.pow(u, 0.72) * Math.PI) * (0.92 + 0.14 * Math.sin(u * Math.PI * 2))
        : 0;
      const av = Math.abs(v);
      const feather = 2.0 / (S * Math.max(wid, 0.01));
      if (av <= halfW + feather) {
        const alpha = 1 - smoothstep(halfW - feather, halfW + feather, av);
        const midrib = Math.exp(-Math.pow(av / 0.065, 2)) * (1 - u * 0.45);
        // Pinnate angled lateral veins
        const veinPhase = Math.sin((u * 9.5 - av * 2.4) * Math.PI * 2);
        const lateralVein = smoothstep(0.65, 0.98, veinPhase) * (1 - av / Math.max(halfW, 0.05)) * 0.35;
        const mottle = (fbm(px * 0.04, py * 0.04, 3, seed) - 0.5) * 0.14;
        const tipLight = 0.86 + 0.24 * u;
        const veinTint = midrib * 0.14 + lateralVein * 0.06;
        const r = clamp01(baseCol[0] * tipLight + veinTint * 0.9 + mottle * 0.6);
        const g = clamp01(baseCol[1] * tipLight + veinTint * 1.1 + mottle);
        const b = clamp01(baseCol[2] * tipLight + veinTint * 0.4 + mottle * 0.4);
        // Cupped 3D leaf height profile + raised midrib
        const cup = 0.12 * (1 - (av / Math.max(halfW, 0.05)) ** 2) + 0.08 * midrib + 0.03 * lateralVein;
        const rough = clamp01(0.46 + 0.18 * midrib + 0.10 * lateralVein - 0.06 * u);
        const ao = clamp01(0.68 + 0.32 * (1 - Math.exp(-u * 4.0)));
        paintPixel(cv, px, py, r, g, b, alpha, hLayer + cup, rough, 0.0, ao);
      }
    }
  }
}

// ---- Preset Builders ----
function buildFoliageBroadleaf(cv, seed) {
  const rng = makeRng(seed);
  const twigCol = [0.28, 0.22, 0.16];
  // Main curved woody stem + 3 secondary shoots
  drawSegment(cv, 0.50, 0.96, 0.48, 0.54, 0.015, 0.009, twigCol, 0.30, 0.90);
  drawSegment(cv, 0.48, 0.54, 0.52, 0.14, 0.009, 0.004, twigCol, 0.30, 0.90);
  drawSegment(cv, 0.49, 0.72, 0.20, 0.44, 0.008, 0.003, twigCol, 0.28, 0.90);
  drawSegment(cv, 0.48, 0.65, 0.80, 0.40, 0.008, 0.003, twigCol, 0.28, 0.90);
  drawSegment(cv, 0.50, 0.38, 0.26, 0.20, 0.006, 0.003, twigCol, 0.28, 0.90);
  drawSegment(cv, 0.51, 0.36, 0.76, 0.19, 0.006, 0.003, twigCol, 0.28, 0.90);

  // 24 distinct botanical ovate leaves arranged naturally along all shoots
  const leaves = [
    [0.52, 0.15, -1.55, 0.20, 0.075], [0.49, 0.22, -2.25, 0.21, 0.082], [0.52, 0.23, -0.88, 0.21, 0.080],
    [0.49, 0.34, -2.45, 0.23, 0.088], [0.51, 0.35, -0.70, 0.22, 0.085],
    [0.28, 0.22, -2.55, 0.20, 0.078], [0.36, 0.29, -1.95, 0.19, 0.074], [0.34, 0.31, -2.95, 0.19, 0.072],
    [0.74, 0.21, -0.60, 0.20, 0.078], [0.65, 0.28, -1.20, 0.19, 0.074], [0.66, 0.30, -0.20, 0.19, 0.072],
    [0.21, 0.45, -2.45, 0.22, 0.082], [0.30, 0.52, -1.85, 0.22, 0.085], [0.27, 0.54, -2.90, 0.21, 0.080],
    [0.39, 0.62, -2.20, 0.23, 0.090], [0.37, 0.65, -2.95, 0.20, 0.078],
    [0.79, 0.41, -0.65, 0.22, 0.082], [0.70, 0.49, -1.25, 0.22, 0.084], [0.72, 0.51, -0.18, 0.21, 0.080],
    [0.60, 0.59, -0.95, 0.23, 0.088], [0.62, 0.62, -0.22, 0.20, 0.076],
    [0.48, 0.48, -1.80, 0.21, 0.082], [0.50, 0.50, -1.25, 0.21, 0.080], [0.49, 0.78, -2.50, 0.18, 0.070],
    [0.50, 0.79, -0.65, 0.18, 0.070]
  ];
  leaves.forEach(([x, y, ang, l, w], idx) => {
    const jitter = (rng() - 0.5) * 0.12;
    const shade = 0.82 + rng() * 0.32;
    const col = [0.24 * shade, 0.40 * shade, 0.16 * shade];
    drawBotanicalLeaf(cv, x, y, ang + jitter, l, w, col, 0.38 + (idx % 6) * 0.06, seed + idx * 31);
  });
}

function buildFoliageFern(cv, seed) {
  const rng = makeRng(seed);
  drawSegment(cv, 0.50, 0.96, 0.50, 0.08, 0.010, 0.002, [0.22, 0.34, 0.14], 0.35, 0.75);
  for (let i = 0; i < 14; i++) {
    const t = i / 13;
    const y = 0.88 - t * 0.76;
    const span = Math.sin(Math.pow(t * 0.85 + 0.1, 0.7) * Math.PI) * 0.36;
    const wid = 0.032 * (1 - t * 0.45);
    const shade = 0.85 + rng() * 0.25;
    const col = [0.22 * shade, 0.42 * shade, 0.15 * shade];
    drawBotanicalLeaf(cv, 0.50, y, -0.35 - t * 0.35, span, wid, col, 0.40 + t * 0.15, seed + i * 19);
    drawBotanicalLeaf(cv, 0.50, y, -Math.PI + 0.35 + t * 0.35, span, wid, col, 0.40 + t * 0.15, seed + i * 29);
  }
}

function buildFoliagePine(cv, seed) {
  const rng = makeRng(seed);
  drawSegment(cv, 0.50, 0.95, 0.50, 0.10, 0.014, 0.005, [0.30, 0.22, 0.14], 0.42, 0.90);
  for (let i = 0; i < 64; i++) {
    const t = 0.08 + (i / 64) * 0.82;
    const y = 0.92 - t * 0.80;
    const side = (i % 2 === 0 ? 1 : -1);
    const ang = -Math.PI / 2 + side * (0.45 + rng() * 0.65);
    const len = (0.14 + rng() * 0.18) * (1.1 - t * 0.45);
    const s = 0.8 + rng() * 0.35;
    drawSegment(cv, 0.50, y, 0.50 + Math.cos(ang) * len, y + Math.sin(ang) * len, 0.007, 0.002, [0.16 * s, 0.30 * s, 0.14 * s], 0.45 + (i % 4) * 0.05, 0.62);
  }
}

function buildGrilleHex(cv) {
  const S = cv.size;
  const cols = 10;
  const r3 = Math.sqrt(3);
  for (let py = 0; py < S; py++) {
    for (let px = 0; px < S; px++) {
      const u = (px / S) * cols;
      const v = (py / S) * cols;
      // Exact periodic hexagonal distance field
      const sx = 1.0, sy = r3;
      const ax = ((u % sx) + sx) % sx - 0.5 * sx;
      const ay = ((v % sy) + sy) % sy - 0.5 * sy;
      const bx = (((u + 0.5 * sx) % sx) + sx) % sx - 0.5 * sx;
      const by = (((v + 0.5 * sy) % sy) + sy) % sy - 0.5 * sy;
      const hexDist = (x, y) => { const qx = Math.abs(x), qy = Math.abs(y); return Math.max(qx, qx * 0.5 + qy * (r3 * 0.5)); };
      const d = Math.min(hexDist(ax, ay), hexDist(bx, by));
      const holeR = 0.39;
      const edge = smoothstep(holeR - 0.025, holeR + 0.025, d);
      if (edge > 0.01) {
        const bevel = smoothstep(holeR, 0.46, d);
        const grain = 0.94 + 0.06 * vnoise(px * 0.25, py * 0.04, 7);
        paintPixel(cv, px, py, 0.68 * grain, 0.70 * grain, 0.73 * grain, edge, 0.35 + 0.45 * bevel, 0.30 + 0.10 * (1 - bevel), 0.92, 0.65 + 0.35 * bevel);
      }
    }
  }
}

function buildGrilleLattice(cv) {
  const S = cv.size;
  const freq = 6;
  for (let py = 0; py < S; py++) {
    for (let px = 0; px < S; px++) {
      const u = px / S, v = py / S;
      const frame = (u < 0.06 || u > 0.94 || v < 0.06 || v > 0.94) ? 1 : 0;
      const d1 = Math.abs((((u + v) * freq) % 1 + 1) % 1 - 0.5);
      const d2 = Math.abs((((u - v) * freq) % 1 + 1) % 1 - 0.5);
      const bar = Math.min(d1, d2);
      const mask = frame ? 1 : 1 - smoothstep(0.085, 0.11, bar);
      if (mask > 0.01) {
        const bevel = frame ? 0.9 : 1 - smoothstep(0.0, 0.10, bar);
        const g = 0.9 + 0.1 * fbm(u * 12, v * 12, 3, 11);
        paintPixel(cv, px, py, 0.48 * g, 0.36 * g, 0.24 * g, mask, 0.35 + 0.45 * bevel, 0.62, 0.0, 0.72 + 0.28 * bevel);
      }
    }
  }
}

function buildVentLouvers(cv) {
  const S = cv.size;
  const slats = 12;
  for (let py = 0; py < S; py++) {
    for (let px = 0; px < S; px++) {
      const u = px / S, v = py / S;
      const border = u < 0.07 || u > 0.93 || v < 0.05 || v > 0.95;
      const sv = (v * slats) % 1;
      const slat = !border && sv > 0.32;
      if (border || slat) {
        const slope = border ? 0.8 : (sv - 0.32) / 0.68;
        const g = 0.94 + 0.06 * vnoise(px * 0.3, py * 0.08, 19);
        const c = (0.42 + 0.18 * slope) * g;
        paintPixel(cv, px, py, c, c * 1.02, c * 1.05, 1.0, 0.25 + 0.60 * slope, 0.35, 0.85, 0.55 + 0.45 * slope);
      }
    }
  }
}

function buildDecalCrack(cv, seed) {
  const rng = makeRng(seed);
  const drawBranch = (x, y, ang, steps, w) => {
    let cx = x, cy = y, a = ang;
    for (let i = 0; i < steps; i++) {
      a += (rng() - 0.5) * 0.55;
      const nx = cx + Math.cos(a) * 0.045, ny = cy + Math.sin(a) * 0.045;
      drawSegment(cv, cx, cy, nx, ny, w * (1 - i / steps), w * (1 - (i + 1) / steps), [0.10, 0.09, 0.08], 0.15, 0.95, 0.0);
      if (i > 1 && i < steps - 2 && rng() < 0.32) drawBranch(nx, ny, a + (rng() < 0.5 ? 0.7 : -0.7), Math.floor(steps * 0.55), w * 0.65);
      cx = nx; cy = ny;
    }
  };
  drawBranch(0.15, 0.50, 0.1, 16, 0.014);
}

function buildDecalGrime(cv, seed) {
  const S = cv.size;
  for (let py = 0; py < S; py++) {
    for (let px = 0; px < S; px++) {
      const u = px / S, v = py / S;
      const radial = 1 - Math.hypot(u - 0.5, v - 0.5) * 2.15;
      const n = fbm(u * 6, v * 6, 5, seed);
      const a = smoothstep(0.35, 0.65, radial * 0.55 + n * 0.75);
      if (a > 0.01) {
        const m = fbm(u * 16, v * 16, 3, seed + 99);
        paintPixel(cv, px, py, 0.16 + 0.08 * m, 0.24 + 0.12 * m, 0.11 + 0.05 * m, a, 0.3 + 0.4 * m, 0.92, 0.0, 0.75 + 0.25 * m);
      }
    }
  }
}

// ---- Sobel OpenGL +Y Up Normal & ORM Generator ----
function bakeNormalAndArm(cv, normalStrength = 3.5) {
  const S = cv.size;
  const norm = new Uint8Array(S * S * 3);
  const arm = new Uint8Array(S * S * 3);
  const hAt = (x, y) => cv.height[Math.max(0, Math.min(S - 1, y)) * S + Math.max(0, Math.min(S - 1, x))];
  for (let y = 0; y < S; y++) {
    for (let x = 0; x < S; x++) {
      const tl = hAt(x - 1, y - 1), t = hAt(x, y - 1), tr = hAt(x + 1, y - 1);
      const l = hAt(x - 1, y), r = hAt(x + 1, y);
      const bl = hAt(x - 1, y + 1), b = hAt(x, y + 1), br = hAt(x + 1, y + 1);
      const dx = (tr + 2 * r + br - tl - 2 * l - bl) * normalStrength;
      const dy = (bl + 2 * b + br - tl - 2 * t - tr) * normalStrength;
      // OpenGL +Y Up: flip dy sign for top-down image rows
      let nx = -dx, ny = dy, nz = 1.0;
      const inv = 1 / Math.hypot(nx, ny, nz);
      nx *= inv; ny *= inv; nz *= inv;
      const i = y * S + x;
      norm[i * 3]     = Math.round((nx * 0.5 + 0.5) * 255);
      norm[i * 3 + 1] = Math.round((ny * 0.5 + 0.5) * 255);
      norm[i * 3 + 2] = Math.round((nz * 0.5 + 0.5) * 255);
      arm[i * 3]     = Math.round(clamp01(cv.ao[i]) * 255);    // R = AO
      arm[i * 3 + 1] = Math.round(clamp01(cv.rough[i]) * 255); // G = Roughness
      arm[i * 3 + 2] = Math.round(clamp01(cv.metal[i]) * 255); // B = Metallic
    }
  }
  return { norm, arm };
}

// ---- CLI ----
const args = process.argv.slice(2);
const preset = args[0];
const outDir = args[1];
if (!preset || !outDir) {
  console.error('Usage: node gen_alpha_card.mjs <grille:hex|grille:lattice|vent:louvers|foliage:broadleaf|foliage:fern|foliage:pine|decal:crack|decal:grime> <outDir> [--size 512|1024] [--seed 42]');
  process.exit(1);
}
let size = 1024, seed = 42;
for (let i = 2; i < args.length; i++) {
  if (args[i] === '--size' && args[i + 1]) size = parseInt(args[++i], 10) || 1024;
  if (args[i] === '--seed' && args[i + 1]) seed = parseInt(args[++i], 10) || 42;
}

const cv = createCanvas(size);
const builders = {
  'foliage:broadleaf': buildFoliageBroadleaf,
  'foliage:fern': buildFoliageFern,
  'foliage:pine': buildFoliagePine,
  'grille:hex': buildGrilleHex,
  'grille:lattice': buildGrilleLattice,
  'vent:louvers': buildVentLouvers,
  'decal:crack': buildDecalCrack,
  'decal:grime': buildDecalGrime
};
if (!builders[preset]) {
  console.error(`Unknown preset "${preset}". Valid: ${Object.keys(builders).join(', ')}`);
  process.exit(1);
}

const t0 = Date.now();
builders[preset](cv, seed);
const { norm, arm } = bakeNormalAndArm(cv, preset.startsWith('grille') || preset.startsWith('vent') ? 5.0 : 3.2);

fs.mkdirSync(outDir, { recursive: true });
const aBuf = encodePNG(size, size, 4, cv.rgba);
const nBuf = encodePNG(size, size, 3, norm);
const rBuf = encodePNG(size, size, 3, arm);
fs.writeFileSync(path.join(outDir, 'albedo.png'), aBuf);
fs.writeFileSync(path.join(outDir, 'normal_gl.png'), nBuf);
fs.writeFileSync(path.join(outDir, 'arm.png'), rBuf);

console.log(JSON.stringify({
  status: 'OK',
  preset,
  size,
  outDir,
  files: {
    'albedo.png': Math.round(aBuf.length / 1024) + 'KB (RGBA)',
    'normal_gl.png': Math.round(nBuf.length / 1024) + 'KB',
    'arm.png': Math.round(rBuf.length / 1024) + 'KB'
  },
  ms: Date.now() - t0
}, null, 2));
