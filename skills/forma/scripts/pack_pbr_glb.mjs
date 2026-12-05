#!/usr/bin/env node
/**
 * pack_pbr_glb.mjs — Zero-Dependency Universal glTF 2.0 Geometry Refinement & PBR Injector for Forma GLBs (v3.0)
 *
 * Per-material rule capabilities (materials_config.json):
 *   Geometry Refinement (runs BEFORE UV/TANGENT baking):
 *     - subdivide: 0 | 1 | 2        — Curved Phong/PN-Triangle subdivision (turns coarse polygons into smooth rounds)
 *     - displace: { strength, freq, octaves, ridge, seed } — Watertight 3D world-space displacement along welded smooth normals
 *     - smoothAngle: 0..180         — Recomputes area-weighted smooth vertex normals across crease threshold (e.g. 35 CAD, 75 organic)
 *   Smart UV Projection & Tangents:
 *     - uvMode: "box" | "cylindrical" | "spherical" | "keep" (default "box")
 *     - tileSizeM: number | [tx, ty] (physical meters per texture tile)
 *     - Automatic Gram-Schmidt per-vertex TANGENT (VEC4) generation
 *   Materials & glTF 2.0 Extensions:
 *     - Deduplicated real CC0 / Alpha-card JPG or PNG embedding (albedo sRGB, normal_gl OpenGL +Y, arm/orm Linear)
 *     - alphaMode: "OPAQUE" | "MASK" | "BLEND", alphaCutoff, doubleSided
 *     - Color-safe tinting: default [1,1,1,1], explicit linear RGBA, or "hue" (luminance-normalized tint)
 *     - KHR_texture_transform, KHR_materials_clearcoat, sheen, ior, specular, transmission, volume, anisotropy
 *
 * Usage:
 *   node pack_pbr_glb.mjs <input_raw.glb> <output_pbr.glb> <materials_config.json>
 */
import fs from 'fs';
import path from 'path';

const DEFAULT_LIB = process.env.FORMA_PBR_LIB || path.resolve(process.cwd(), 'forma_pbr_library');

// ---- Continuous 3D Value/Ridged fBm Noise (Watertight World-Space Displacement) ----
function hash3(x, y, z, seed = 1) {
  let h = Math.imul(x, 374761393) + Math.imul(y, 668265263) + Math.imul(z, 2147483647) + Math.imul(seed, 1442695041);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}
function noise3(x, y, z, seed = 1) {
  const xi = Math.floor(x), yi = Math.floor(y), zi = Math.floor(z);
  const xf = x - xi, yf = y - yi, zf = z - zi;
  const u = xf * xf * (3 - 2 * xf), v = yf * yf * (3 - 2 * yf), w = zf * zf * (3 - 2 * zf);
  const lerp = (a, b, t) => a + (b - a) * t;
  const c000 = hash3(xi, yi, zi, seed),     c100 = hash3(xi + 1, yi, zi, seed);
  const c010 = hash3(xi, yi + 1, zi, seed), c110 = hash3(xi + 1, yi + 1, zi, seed);
  const c001 = hash3(xi, yi, zi + 1, seed), c101 = hash3(xi + 1, yi, zi + 1, seed);
  const c011 = hash3(xi, yi + 1, zi + 1, seed), c111 = hash3(xi + 1, yi + 1, zi + 1, seed);
  return lerp(
    lerp(lerp(c000, c100, u), lerp(c010, c110, u), v),
    lerp(lerp(c001, c101, u), lerp(c011, c111, u), v),
    w
  );
}
function fbm3(x, y, z, octaves = 4, ridge = false, seed = 1) {
  let sum = 0, amp = 0.5, freq = 1, norm = 0;
  for (let i = 0; i < octaves; i++) {
    let n = noise3(x * freq, y * freq, z * freq, seed + i * 31);
    if (ridge) n = 1.0 - Math.abs(n * 2.0 - 1.0);
    sum += n * amp;
    norm += amp;
    freq *= 2.05;
    amp *= 0.5;
  }
  return sum / (norm || 1);
}

// ---- GLB Binary Framing ----
function parseGlb(buf) {
  if (buf.readUInt32LE(0) !== 0x46546C67) throw new Error('Invalid GLB magic header');
  const jsonLen = buf.readUInt32LE(12);
  if (buf.readUInt32LE(16) !== 0x4E4F534A) throw new Error('Missing JSON chunk');
  const gltf = JSON.parse(buf.slice(20, 20 + jsonLen).toString('utf8'));
  const binOff = 20 + jsonLen;
  const binLen = buf.readUInt32LE(binOff);
  if (buf.readUInt32LE(binOff + 4) !== 0x004E4942) throw new Error('Missing BIN chunk');
  const bin = buf.slice(binOff + 8, binOff + 8 + binLen);
  return { gltf, bin };
}

function buildGlb(gltf, binChunks) {
  const totalBinRaw = binChunks.reduce((s, b) => s + b.length, 0);
  const binPad = (4 - (totalBinRaw % 4)) % 4;
  const totalBin = totalBinRaw + binPad;
  gltf.buffers[0].byteLength = totalBin;

  let jsonBuf = Buffer.from(JSON.stringify(gltf), 'utf8');
  const jsonPad = (4 - (jsonBuf.length % 4)) % 4;
  if (jsonPad) jsonBuf = Buffer.concat([jsonBuf, Buffer.alloc(jsonPad, 0x20)]);

  const totalLen = 12 + 8 + jsonBuf.length + 8 + totalBin;
  const header = Buffer.alloc(12);
  header.writeUInt32LE(0x46546C67, 0); header.writeUInt32LE(2, 4); header.writeUInt32LE(totalLen, 8);
  const jsonHdr = Buffer.alloc(8);
  jsonHdr.writeUInt32LE(jsonBuf.length, 0); jsonHdr.writeUInt32LE(0x4E4F534A, 4);
  const binHdr = Buffer.alloc(8);
  binHdr.writeUInt32LE(totalBin, 0); binHdr.writeUInt32LE(0x004E4942, 4);

  return Buffer.concat([header, jsonHdr, jsonBuf, binHdr, ...binChunks, Buffer.alloc(binPad, 0)]);
}

function resolveMapFile(dir, baseNames) {
  for (const base of baseNames) {
    for (const ext of ['.png', '.jpg', '.jpeg']) {
      const p = path.join(dir, base + ext);
      if (fs.existsSync(p)) return p;
    }
  }
  return null;
}

function detectMime(filePath, buf) {
  if (buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4E && buf[3] === 0x47) return 'image/png';
  if (buf[0] === 0xFF && buf[1] === 0xD8 && buf[2] === 0xFF) return 'image/jpeg';
  throw new Error(`Unsupported or corrupt image file: ${filePath}`);
}

function readAccessor(gltf, bin, accIdx) {
  const acc = gltf.accessors[accIdx];
  const bv = gltf.bufferViews[acc.bufferView];
  const byteOffset = (bv.byteOffset || 0) + (acc.byteOffset || 0);
  const compCount = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4 }[acc.type];
  const stride = bv.byteStride || 0;
  const total = acc.count * compCount;

  if (acc.componentType === 5126) {
    const out = new Float32Array(total);
    if (!stride || stride === compCount * 4) {
      for (let i = 0; i < total; i++) out[i] = bin.readFloatLE(byteOffset + i * 4);
    } else {
      for (let v = 0; v < acc.count; v++)
        for (let c = 0; c < compCount; c++)
          out[v * compCount + c] = bin.readFloatLE(byteOffset + v * stride + c * 4);
    }
    return out;
  }
  if (acc.componentType === 5123) {
    const out = new Uint32Array(total);
    for (let i = 0; i < total; i++) out[i] = bin.readUInt16LE(byteOffset + i * 2);
    return out;
  }
  if (acc.componentType === 5125) {
    const out = new Uint32Array(total);
    for (let i = 0; i < total; i++) out[i] = bin.readUInt32LE(byteOffset + i * 4);
    return out;
  }
  if (acc.componentType === 5121) {
    const out = new Uint32Array(total);
    for (let i = 0; i < total; i++) out[i] = bin.readUInt8(byteOffset + i);
    return out;
  }
  throw new Error(`Unsupported accessor componentType ${acc.componentType}`);
}

// ---- Geometry Refinement Helpers (Unwelded Triangle Soup -> Welded Smooth Normals -> PN Subdiv -> Watertight Displace) ----
const posKey = (x, y, z) => `${Math.round(x * 1e4)},${Math.round(y * 1e4)},${Math.round(z * 1e4)}`;

function computeWeldedNormals(posArr, creaseDeg = 180) {
  const numVerts = posArr.length / 3;
  const numTris = Math.floor(numVerts / 3);
  const faceNormals = new Float32Array(numTris * 3);
  const buckets = new Map();

  for (let t = 0; t < numTris; t++) {
    const o = t * 9;
    const e1x = posArr[o + 3] - posArr[o],     e1y = posArr[o + 4] - posArr[o + 1], e1z = posArr[o + 5] - posArr[o + 2];
    const e2x = posArr[o + 6] - posArr[o],     e2y = posArr[o + 7] - posArr[o + 1], e2z = posArr[o + 8] - posArr[o + 2];
    // Area-weighted unnormalized cross product naturally weights larger faces cleanly
    const nx = e1y * e2z - e1z * e2y;
    const ny = e1z * e2x - e1x * e2z;
    const nz = e1x * e2y - e1y * e2x;
    faceNormals[t * 3] = nx; faceNormals[t * 3 + 1] = ny; faceNormals[t * 3 + 2] = nz;

    for (let k = 0; k < 3; k++) {
      const vo = t * 3 + k;
      const key = posKey(posArr[vo * 3], posArr[vo * 3 + 1], posArr[vo * 3 + 2]);
      let list = buckets.get(key);
      if (!list) { list = []; buckets.set(key, list); }
      list.push(t);
    }
  }

  const out = new Float32Array(numVerts * 3);
  const cosThresh = Math.cos((creaseDeg * Math.PI) / 180);

  for (let t = 0; t < numTris; t++) {
    let fnx = faceNormals[t * 3], fny = faceNormals[t * 3 + 1], fnz = faceNormals[t * 3 + 2];
    const fLen = Math.hypot(fnx, fny, fnz) || 1;
    const ufnx = fnx / fLen, ufny = fny / fLen, ufnz = fnz / fLen;

    for (let k = 0; k < 3; k++) {
      const vo = t * 3 + k;
      const key = posKey(posArr[vo * 3], posArr[vo * 3 + 1], posArr[vo * 3 + 2]);
      const tris = buckets.get(key);
      let sx = 0, sy = 0, sz = 0;
      for (const nt of tris) {
        const anx = faceNormals[nt * 3], any = faceNormals[nt * 3 + 1], anz = faceNormals[nt * 3 + 2];
        const aLen = Math.hypot(anx, any, anz) || 1;
        if (creaseDeg >= 179 || ((anx / aLen) * ufnx + (any / aLen) * ufny + (anz / aLen) * ufnz) >= cosThresh) {
          sx += anx; sy += any; sz += anz;
        }
      }
      const sLen = Math.hypot(sx, sy, sz) || 1;
      out[vo * 3] = sx / sLen; out[vo * 3 + 1] = sy / sLen; out[vo * 3 + 2] = sz / sLen;
    }
  }
  return out;
}

function phongMidpoint(pA, nA, pB, nB, curveWeight = 0.65) {
  const mx = 0.5 * (pA[0] + pB[0]), my = 0.5 * (pA[1] + pB[1]), mz = 0.5 * (pA[2] + pB[2]);
  const dA = (mx - pA[0]) * nA[0] + (my - pA[1]) * nA[1] + (mz - pA[2]) * nA[2];
  const dB = (mx - pB[0]) * nB[0] + (my - pB[1]) * nB[1] + (mz - pB[2]) * nB[2];
  const qAx = mx - dA * nA[0], qAy = my - dA * nA[1], qAz = mz - dA * nA[2];
  const qBx = mx - dB * nB[0], qBy = my - dB * nB[1], qBz = mz - dB * nB[2];
  return [
    mx + curveWeight * (0.5 * (qAx + qBx) - mx),
    my + curveWeight * (0.5 * (qAy + qBy) - my),
    mz + curveWeight * (0.5 * (qAz + qBz) - mz)
  ];
}

function subdivideCurved(posArr, normArr, uvArr, levels, curveWeight = 0.65) {
  let curPos = posArr, curNorm = normArr, curUV = uvArr;
  for (let lv = 0; lv < levels; lv++) {
    // Always use globally welded smooth normals for midpoint curving so shared edges stay 100% crack-free!
    const weldNorm = computeWeldedNormals(curPos, 180);
    const numTris = Math.floor(curPos.length / 9);
    const nextPos = new Float32Array(numTris * 4 * 9);
    const nextNorm = new Float32Array(numTris * 4 * 9);
    const nextUV = curUV ? new Float32Array(numTris * 4 * 6) : null;

    let wp = 0, wu = 0;
    const pushV = (p, n, uv) => {
      nextPos[wp] = p[0]; nextPos[wp + 1] = p[1]; nextPos[wp + 2] = p[2];
      nextNorm[wp] = n[0]; nextNorm[wp + 1] = n[1]; nextNorm[wp + 2] = n[2];
      wp += 3;
      if (nextUV && uv) { nextUV[wu] = uv[0]; nextUV[wu + 1] = uv[1]; wu += 2; }
    };
    const normSum = (a, b) => {
      const x = a[0] + b[0], y = a[1] + b[1], z = a[2] + b[2];
      const l = Math.hypot(x, y, z) || 1;
      return [x / l, y / l, z / l];
    };

    for (let t = 0; t < numTris; t++) {
      const o = t * 9, uo = t * 6;
      const p0 = [curPos[o], curPos[o + 1], curPos[o + 2]];
      const p1 = [curPos[o + 3], curPos[o + 4], curPos[o + 5]];
      const p2 = [curPos[o + 6], curPos[o + 7], curPos[o + 8]];
      const w0 = [weldNorm[o], weldNorm[o + 1], weldNorm[o + 2]];
      const w1 = [weldNorm[o + 3], weldNorm[o + 4], weldNorm[o + 5]];
      const w2 = [weldNorm[o + 6], weldNorm[o + 7], weldNorm[o + 8]];
      const n0 = [curNorm[o], curNorm[o + 1], curNorm[o + 2]];
      const n1 = [curNorm[o + 3], curNorm[o + 4], curNorm[o + 5]];
      const n2 = [curNorm[o + 6], curNorm[o + 7], curNorm[o + 8]];

      const m01 = phongMidpoint(p0, w0, p1, w1, curveWeight);
      const m12 = phongMidpoint(p1, w1, p2, w2, curveWeight);
      const m20 = phongMidpoint(p2, w2, p0, w0, curveWeight);
      const n01 = normSum(n0, n1), n12 = normSum(n1, n2), n20 = normSum(n2, n0);

      let uv0 = null, uv1 = null, uv2 = null, uv01 = null, uv12 = null, uv20 = null;
      if (curUV) {
        uv0 = [curUV[uo], curUV[uo + 1]];
        uv1 = [curUV[uo + 2], curUV[uo + 3]];
        uv2 = [curUV[uo + 4], curUV[uo + 5]];
        uv01 = [0.5 * (uv0[0] + uv1[0]), 0.5 * (uv0[1] + uv1[1])];
        uv12 = [0.5 * (uv1[0] + uv2[0]), 0.5 * (uv1[1] + uv2[1])];
        uv20 = [0.5 * (uv2[0] + uv0[0]), 0.5 * (uv2[1] + uv0[1])];
      }
      // Emit 4 watertight sub-triangles preserving winding
      pushV(p0, n0, uv0); pushV(m01, n01, uv01); pushV(m20, n20, uv20);
      pushV(m01, n01, uv01); pushV(p1, n1, uv1); pushV(m12, n12, uv12);
      pushV(m20, n20, uv20); pushV(m12, n12, uv12); pushV(p2, n2, uv2);
      pushV(m01, n01, uv01); pushV(m12, n12, uv12); pushV(m20, n20, uv20);
    }
    curPos = nextPos; curNorm = nextNorm; curUV = nextUV;
  }
  return { pos: curPos, norm: curNorm, uv: curUV };
}

function displaceWatertight3D(posArr, cfg) {
  const strength = cfg.strength || 0.02;
  const freq = cfg.freq || 3.0;
  const octaves = cfg.octaves || 4;
  const ridge = Boolean(cfg.ridge);
  const seed = cfg.seed || 7;
  // Globally welded smooth normals guarantee shared edge vertices move by the EXACT same 3D vector!
  const weldNorm = computeWeldedNormals(posArr, 180);
  const out = new Float32Array(posArr.length);
  for (let i = 0; i < posArr.length; i += 3) {
    const x = posArr[i], y = posArr[i + 1], z = posArr[i + 2];
    const h = (fbm3(x * freq, y * freq, z * freq, octaves, ridge, seed) - 0.5) * 2.0 * strength;
    out[i]     = x + weldNorm[i] * h;
    out[i + 1] = y + weldNorm[i + 1] * h;
    out[i + 2] = z + weldNorm[i + 2] * h;
  }
  return out;
}

/**
 * Full per-primitive refinement:
 *   1) Unweld triangles
 *   2) Optional Curved PN-Triangle Subdivision
 *   3) Optional Watertight 3D Displacement
 *   4) Optional Area-Weighted Smooth Normal Recomputation
 *   5) Smart World-Scale UV Projection (box / cylindrical / spherical / keep)
 *   6) Gram-Schmidt Per-Vertex TANGENT (VEC4) Computation
 */
function processPrimitive(gltf, bin, prim, rule, defaults) {
  if (prim.mode !== undefined && prim.mode !== 4) return null;
  const posIn = readAccessor(gltf, bin, prim.attributes.POSITION);
  const normIn = prim.attributes.NORMAL !== undefined ? readAccessor(gltf, bin, prim.attributes.NORMAL) : null;
  const uvIn = prim.attributes.TEXCOORD_0 !== undefined ? readAccessor(gltf, bin, prim.attributes.TEXCOORD_0) : null;
  const indices = prim.indices !== undefined
    ? readAccessor(gltf, bin, prim.indices)
    : Uint32Array.from({ length: posIn.length / 3 }, (_, i) => i);

  const numTris0 = Math.floor(indices.length / 3);
  if (numTris0 === 0) return null;

  // Step 1: Unweld into triangle soup
  let pos = new Float32Array(numTris0 * 9);
  let norm = new Float32Array(numTris0 * 9);
  let uv = uvIn ? new Float32Array(numTris0 * 6) : null;

  for (let t = 0; t < numTris0; t++) {
    for (let k = 0; k < 3; k++) {
      const idx = indices[t * 3 + k];
      const vo = t * 3 + k;
      pos[vo * 3] = posIn[idx * 3]; pos[vo * 3 + 1] = posIn[idx * 3 + 1]; pos[vo * 3 + 2] = posIn[idx * 3 + 2];
      if (normIn) {
        norm[vo * 3] = normIn[idx * 3]; norm[vo * 3 + 1] = normIn[idx * 3 + 1]; norm[vo * 3 + 2] = normIn[idx * 3 + 2];
      }
      if (uv && uvIn) {
        uv[vo * 2] = uvIn[idx * 2]; uv[vo * 2 + 1] = uvIn[idx * 2 + 1];
      }
    }
  }
  if (!normIn) norm = computeWeldedNormals(pos, 60);

  // Step 2: Optional Curved PN-Triangle Subdivision
  const subLevels = Math.min(2, Math.max(0, rule.subdivide || 0));
  if (subLevels > 0) {
    const sub = subdivideCurved(pos, norm, uv, subLevels, rule.curveWeight ?? 0.65);
    pos = sub.pos; norm = sub.norm; uv = sub.uv;
  }

  // Step 3: Optional Watertight 3D Geometric Displacement
  if (rule.displace && rule.displace.strength) {
    pos = displaceWatertight3D(pos, rule.displace);
  }

  // Step 4: Recompute smooth normals if requested or after geometry refinement
  if (rule.smoothAngle !== undefined || subLevels > 0 || (rule.displace && rule.displace.strength)) {
    const angle = rule.smoothAngle !== undefined ? rule.smoothAngle : 75;
    norm = computeWeldedNormals(pos, angle);
  }

  // Step 5 & 6: UV Projection + Gram-Schmidt TANGENT (VEC4)
  const numTris = Math.floor(pos.length / 9);
  const outVerts = numTris * 3;
  const uvOut = new Float32Array(outVerts * 2);
  const tanOut = new Float32Array(outVerts * 4);

  const uvMode = rule.uvMode || defaults.uvMode || 'box';
  const tileSize = rule.tileSizeM || defaults.tileSizeM || 1.0;
  const tileX = Array.isArray(tileSize) ? tileSize[0] : tileSize;
  const tileY = Array.isArray(tileSize) ? tileSize[1] : tileSize;

  // Mesh centroid & radius for cylindrical/spherical projection
  let cx = 0, cy = 0, cz = 0;
  for (let i = 0; i < outVerts; i++) { cx += pos[i * 3]; cy += pos[i * 3 + 1]; cz += pos[i * 3 + 2]; }
  cx /= outVerts; cy /= outVerts; cz /= outVerts;
  let meanR = 0, meanSphR = 0;
  for (let i = 0; i < outVerts; i++) {
    const dx = pos[i * 3] - cx, dy = pos[i * 3 + 1] - cy, dz = pos[i * 3 + 2] - cz;
    meanR += Math.hypot(dx, dz);
    meanSphR += Math.hypot(dx, dy, dz);
  }
  meanR = Math.max(0.05, meanR / outVerts);
  meanSphR = Math.max(0.05, meanSphR / outVerts);
  const cylCirc = 2 * Math.PI * meanR;
  const sphCirc = 2 * Math.PI * meanSphR;

  const minPos = [Infinity, Infinity, Infinity];
  const maxPos = [-Infinity, -Infinity, -Infinity];
  let stretchSum = 0, stretchSamples = 0;

  for (let t = 0; t < numTris; t++) {
    const o = t * 9;
    const p0 = [pos[o], pos[o + 1], pos[o + 2]];
    const p1 = [pos[o + 3], pos[o + 4], pos[o + 5]];
    const p2 = [pos[o + 6], pos[o + 7], pos[o + 8]];
    const e1x = p1[0] - p0[0], e1y = p1[1] - p0[1], e1z = p1[2] - p0[2];
    const e2x = p2[0] - p0[0], e2y = p2[1] - p0[1], e2z = p2[2] - p0[2];
    let fnx = e1y * e2z - e1z * e2y, fny = e1z * e2x - e1x * e2z, fnz = e1x * e2y - e1y * e2x;
    const fnLen = Math.hypot(fnx, fny, fnz) || 1;
    fnx /= fnLen; fny /= fnLen; fnz /= fnLen;
    const ax = Math.abs(fnx), ay = Math.abs(fny), az = Math.abs(fnz);

    const pts = [p0, p1, p2];
    const triUV = [[0, 0], [0, 0], [0, 0]];

    if (uvMode === 'keep' && uv) {
      for (let k = 0; k < 3; k++) { triUV[k][0] = uv[(t * 3 + k) * 2]; triUV[k][1] = uv[(t * 3 + k) * 2 + 1]; }
    } else if (uvMode === 'cylindrical') {
      const angs = pts.map(([x, , z]) => Math.atan2(x - cx, z - cz));
      let [a0, a1, a2] = angs;
      if (a1 - a0 > Math.PI) a1 -= 2 * Math.PI; else if (a1 - a0 < -Math.PI) a1 += 2 * Math.PI;
      if (a2 - a0 > Math.PI) a2 -= 2 * Math.PI; else if (a2 - a0 < -Math.PI) a2 += 2 * Math.PI;
      const fa = [a0, a1, a2];
      for (let k = 0; k < 3; k++) {
        triUV[k][0] = (fa[k] / (2 * Math.PI) + 0.5) * (cylCirc / tileX);
        triUV[k][1] = -pts[k][1] / tileY;
      }
    } else if (uvMode === 'spherical') {
      const angs = pts.map(([x, , z]) => Math.atan2(x - cx, z - cz));
      let [a0, a1, a2] = angs;
      if (a1 - a0 > Math.PI) a1 -= 2 * Math.PI; else if (a1 - a0 < -Math.PI) a1 += 2 * Math.PI;
      if (a2 - a0 > Math.PI) a2 -= 2 * Math.PI; else if (a2 - a0 < -Math.PI) a2 += 2 * Math.PI;
      const fa = [a0, a1, a2];
      for (let k = 0; k < 3; k++) {
        const dx = pts[k][0] - cx, dy = pts[k][1] - cy, dz = pts[k][2] - cz;
        const r = Math.hypot(dx, dy, dz) || 1;
        const phi = Math.acos(Math.max(-1, Math.min(1, dy / r)));
        triUV[k][0] = (fa[k] / (2 * Math.PI) + 0.5) * (sphCirc / tileX);
        triUV[k][1] = (phi / Math.PI) * (0.5 * sphCirc / tileY);
      }
    } else {
      // World-scale meter-accurate Triplanar Box projection
      for (let k = 0; k < 3; k++) {
        const [x, y, z] = pts[k];
        if (ay >= ax && ay >= az) { triUV[k][0] = x / tileX; triUV[k][1] = (fny >= 0 ? z : -z) / tileY; }
        else if (ax >= ay && ax >= az) { triUV[k][0] = (fnx >= 0 ? -z : z) / tileX; triUV[k][1] = -y / tileY; }
        else { triUV[k][0] = (fnz >= 0 ? x : -x) / tileX; triUV[k][1] = -y / tileY; }
      }
    }

    // Per-triangle tangent & bitangent
    const du1 = triUV[1][0] - triUV[0][0], dv1 = triUV[1][1] - triUV[0][1];
    const du2 = triUV[2][0] - triUV[0][0], dv2 = triUV[2][1] - triUV[0][1];
    const det = du1 * dv2 - du2 * dv1;
    let tx = 1, ty = 0, tz = 0, bx = 0, by = 1, bz = 0;
    if (Math.abs(det) > 1e-10) {
      const inv = 1 / det;
      tx = (e1x * dv2 - e2x * dv1) * inv; ty = (e1y * dv2 - e2y * dv1) * inv; tz = (e1z * dv2 - e2z * dv1) * inv;
      bx = (e2x * du1 - e1x * du2) * inv; by = (e2y * du1 - e1y * du2) * inv; bz = (e2z * du1 - e1z * du2) * inv;
      const tL = Math.hypot(tx, ty, tz); if (tL > 1e-8) { tx /= tL; ty /= tL; tz /= tL; }
      const bL = Math.hypot(bx, by, bz); if (bL > 1e-8) { bx /= bL; by /= bL; bz /= bL; }
      if (uvMode !== 'keep') {
        const area3D = 0.5 * fnLen, areaUV = 0.5 * Math.abs(det) * tileX * tileY;
        if (area3D > 1e-7 && areaUV > 1e-7) {
          const r = Math.max(area3D / areaUV, areaUV / area3D);
          if (Number.isFinite(r) && r < 20) { stretchSum += Math.sqrt(r); stretchSamples++; }
        }
      }
    }

    for (let k = 0; k < 3; k++) {
      const vo = t * 3 + k;
      const [px, py, pz] = pts[k];
      if (px < minPos[0]) minPos[0] = px; if (px > maxPos[0]) maxPos[0] = px;
      if (py < minPos[1]) minPos[1] = py; if (py > maxPos[1]) maxPos[1] = py;
      if (pz < minPos[2]) minPos[2] = pz; if (pz > maxPos[2]) maxPos[2] = pz;

      uvOut[vo * 2] = triUV[k][0]; uvOut[vo * 2 + 1] = triUV[k][1];
      const nx = norm[vo * 3], ny = norm[vo * 3 + 1], nz = norm[vo * 3 + 2];
      const ndt = nx * tx + ny * ty + nz * tz;
      let otx = tx - nx * ndt, oty = ty - ny * ndt, otz = tz - nz * ndt;
      const otL = Math.hypot(otx, oty, otz);
      if (otL > 1e-6) { otx /= otL; oty /= otL; otz /= otL; }
      else {
        if (Math.abs(ny) < 0.9) { otx = nz; oty = 0; otz = -nx; } else { otx = 1; oty = 0; otz = 0; }
        const fl = Math.hypot(otx, oty, otz) || 1; otx /= fl; oty /= fl; otz /= fl;
      }
      const cx2 = ny * otz - nz * oty, cy2 = nz * otx - nx * otz, cz2 = nx * oty - ny * otx;
      const w = (cx2 * bx + cy2 * by + cz2 * bz) < 0 ? -1.0 : 1.0;
      tanOut[vo * 4] = otx; tanOut[vo * 4 + 1] = oty; tanOut[vo * 4 + 2] = otz; tanOut[vo * 4 + 3] = w;
    }
  }

  return {
    trisBefore: numTris0, trisAfter: numTris,
    posOut: pos, normOut: norm, uvOut, tanOut, minPos, maxPos,
    avgStretch: stretchSamples > 0 ? stretchSum / stretchSamples : 1.0
  };
}

function makeHueSafeTint(linearRgba, strength = 0.35) {
  if (!Array.isArray(linearRgba) || linearRgba.length < 3) return [1, 1, 1, 1];
  const [r, g, b] = linearRgba;
  const maxC = Math.max(r, g, b, 1e-4);
  return [
    +(1 - strength + strength * (r / maxC)).toFixed(4),
    +(1 - strength + strength * (g / maxC)).toFixed(4),
    +(1 - strength + strength * (b / maxC)).toFixed(4),
    1.0
  ];
}

function main() {
  const [inPath, outPath, cfgPath] = process.argv.slice(2);
  if (!inPath || !outPath || !cfgPath) {
    console.error('Usage: node pack_pbr_glb.mjs <input_raw.glb> <output_pbr.glb> <materials_config.json>');
    process.exit(1);
  }

  const cfg = JSON.parse(fs.readFileSync(cfgPath, 'utf8'));
  const libRoot = cfg.libraryRoot || DEFAULT_LIB;
  const { gltf, bin } = parseGlb(fs.readFileSync(inPath));

  gltf.bufferViews = gltf.bufferViews || [];
  gltf.accessors = gltf.accessors || [];
  gltf.images = gltf.images || [];
  gltf.textures = gltf.textures || [];
  gltf.samplers = gltf.samplers || [];
  const extUsed = new Set(gltf.extensionsUsed || []);

  const repeatSamplerIdx = gltf.samplers.length;
  gltf.samplers.push({ magFilter: 9729, minFilter: 9987, wrapS: 10497, wrapT: 10497 });

  const binChunks = [bin];
  let binCursor = bin.length;
  const texCache = new Map();

  function appendBuffer(buf) {
    const pad = (4 - (binCursor % 4)) % 4;
    if (pad) { binChunks.push(Buffer.alloc(pad, 0)); binCursor += pad; }
    const bvIdx = gltf.bufferViews.length;
    gltf.bufferViews.push({ buffer: 0, byteOffset: binCursor, byteLength: buf.length });
    binChunks.push(buf);
    binCursor += buf.length;
    return bvIdx;
  }

  function appendFloatAccessor(f32, type, minArr, maxArr) {
    const bvIdx = appendBuffer(Buffer.from(f32.buffer, f32.byteOffset, f32.byteLength));
    const acc = { bufferView: bvIdx, componentType: 5126, count: f32.length / ({ VEC2: 2, VEC3: 3, VEC4: 4 }[type]), type };
    if (minArr) acc.min = minArr;
    if (maxArr) acc.max = maxArr;
    const accIdx = gltf.accessors.length;
    gltf.accessors.push(acc);
    return accIdx;
  }

  function embedImageTexture(absFile) {
    const key = path.resolve(absFile);
    if (texCache.has(key)) return texCache.get(key);
    const imgBuf = fs.readFileSync(key);
    const mimeType = detectMime(key, imgBuf);
    const bvIdx = appendBuffer(imgBuf);
    const imgIdx = gltf.images.length;
    gltf.images.push({ bufferView: bvIdx, mimeType, name: path.basename(key) });
    const texIdx = gltf.textures.length;
    gltf.textures.push({ sampler: repeatSamplerIdx, source: imgIdx });
    texCache.set(key, texIdx);
    return texIdx;
  }

  function makeTexInfo(texIdx, rule, extra = {}) {
    const info = { index: texIdx, ...extra };
    if (rule.uvScale || rule.uvOffset || rule.uvRotation) {
      const tr = {};
      if (rule.uvOffset) tr.offset = rule.uvOffset;
      if (rule.uvRotation) tr.rotation = rule.uvRotation;
      if (rule.uvScale) tr.scale = rule.uvScale;
      info.extensions = { KHR_texture_transform: tr };
      extUsed.add('KHR_texture_transform');
    }
    return info;
  }

  const matRules = new Map();
  let patched = 0;
  for (let mi = 0; mi < (gltf.materials || []).length; mi++) {
    const mat = gltf.materials[mi];
    const name = mat.name || '';
    const rule = (cfg.rules || []).find(r => new RegExp(r.match, 'i').test(name));
    if (!rule) continue;
    matRules.set(mi, rule);

    mat.pbrMetallicRoughness = mat.pbrMetallicRoughness || {};
    if (rule.source) {
      const srcDir = path.isAbsolute(rule.source) ? rule.source : path.join(libRoot, rule.source);
      if (!fs.existsSync(srcDir)) throw new Error(`Texture source directory not found: ${srcDir}`);

      const albedoFile = resolveMapFile(srcDir, ['albedo', 'diffuse', 'diff', 'color']);
      const normalFile = resolveMapFile(srcDir, ['normal_gl', 'nor_gl', 'normal']);
      const armFile = resolveMapFile(srcDir, ['arm', 'orm', 'roughness']);

      if (albedoFile) {
        const tIdx = embedImageTexture(albedoFile);
        mat.pbrMetallicRoughness.baseColorTexture = makeTexInfo(tIdx, rule);
        if (rule.tint === 'hue') {
          mat.pbrMetallicRoughness.baseColorFactor = makeHueSafeTint(mat.pbrMetallicRoughness.baseColorFactor, rule.hueStrength ?? 0.35);
        } else if (rule.tint === 'preserve') {
          // keep raw
        } else if (Array.isArray(rule.tint)) {
          mat.pbrMetallicRoughness.baseColorFactor = rule.tint;
        } else {
          mat.pbrMetallicRoughness.baseColorFactor = [1, 1, 1, 1];
        }
      }
      if (normalFile) {
        const tIdx = embedImageTexture(normalFile);
        mat.normalTexture = makeTexInfo(tIdx, rule, { scale: rule.normalScale ?? 1.0 });
      }
      if (armFile) {
        const tIdx = embedImageTexture(armFile);
        mat.pbrMetallicRoughness.metallicRoughnessTexture = makeTexInfo(tIdx, rule);
        mat.pbrMetallicRoughness.roughnessFactor = rule.roughnessFactor ?? 1.0;
        mat.pbrMetallicRoughness.metallicFactor = rule.metallicFactor ?? 1.0;
        if (/^(arm|orm)/i.test(path.basename(armFile))) {
          mat.occlusionTexture = makeTexInfo(tIdx, rule, { strength: rule.aoStrength ?? 0.85 });
        }
      }
    } else {
      if (Array.isArray(rule.tint)) mat.pbrMetallicRoughness.baseColorFactor = rule.tint;
      if (rule.roughnessFactor !== undefined) mat.pbrMetallicRoughness.roughnessFactor = rule.roughnessFactor;
      if (rule.metallicFactor !== undefined) mat.pbrMetallicRoughness.metallicFactor = rule.metallicFactor;
    }

    if (rule.alphaMode) {
      mat.alphaMode = rule.alphaMode;
      if (rule.alphaMode === 'MASK') mat.alphaCutoff = rule.alphaCutoff ?? 0.45;
    }
    if (rule.doubleSided !== undefined) mat.doubleSided = rule.doubleSided;
    if (rule.extensions) {
      mat.extensions = mat.extensions || {};
      for (const [extName, extVal] of Object.entries(rule.extensions)) {
        mat.extensions[extName] = extVal;
        extUsed.add(extName);
      }
    }
    patched++;
  }

  let prims = 0, processed = 0, trisBefore = 0, trisAfter = 0, stretchSum = 0;
  const defaults = { uvMode: cfg.defaultUvMode || 'box', tileSizeM: cfg.defaultTileSizeM || 1.0 };

  for (const mesh of gltf.meshes || []) {
    for (const prim of mesh.primitives || []) {
      prims++;
      const rule = prim.material !== undefined ? matRules.get(prim.material) : null;
      if (!rule) continue;
      if (!rule.source && !rule.subdivide && !rule.displace && rule.smoothAngle === undefined) continue;

      const res = processPrimitive(gltf, bin, prim, rule, defaults);
      if (!res) continue;

      delete prim.indices;
      prim.attributes.POSITION = appendFloatAccessor(res.posOut, 'VEC3', res.minPos, res.maxPos);
      prim.attributes.NORMAL = appendFloatAccessor(res.normOut, 'VEC3');
      prim.attributes.TEXCOORD_0 = appendFloatAccessor(res.uvOut, 'VEC2');
      prim.attributes.TANGENT = appendFloatAccessor(res.tanOut, 'VEC4');
      processed++;
      trisBefore += res.trisBefore;
      trisAfter += res.trisAfter;
      stretchSum += res.avgStretch;
    }
  }

  if (extUsed.size > 0) gltf.extensionsUsed = [...extUsed];
  // Auto-stamp Track 2 ("game") for Forma Studio UE5 mode
  gltf.asset = gltf.asset || { version: '2.0' };
  gltf.asset.extras = gltf.asset.extras || {};
  gltf.asset.extras.forma_stamp = Object.assign({
    schema: 1,
    track: 'game',
    units: 'm',
    title: path.basename(outPath, path.extname(outPath)),
    default_mood: cfg.defaultMood || 'studio',
  }, gltf.asset.extras.forma_stamp || {}, { track: 'game' });
  const outBuf = buildGlb(gltf, binChunks);
  fs.writeFileSync(outPath, outBuf);

  // Verify written GLB & embedded image headers
  const verify = parseGlb(outBuf);
  let validImgs = 0;
  const binStart = 20 + outBuf.readUInt32LE(12) + 8;
  for (const img of verify.gltf.images || []) {
    const bv = verify.gltf.bufferViews[img.bufferView];
    const b0 = outBuf[binStart + (bv.byteOffset || 0)], b1 = outBuf[binStart + (bv.byteOffset || 0) + 1];
    if ((b0 === 0x89 && b1 === 0x50) || (b0 === 0xFF && b1 === 0xD8)) validImgs++;
  }
  if (validImgs !== (verify.gltf.images || []).length) {
    throw new Error(`GLB image verification failed: ${validImgs}/${(verify.gltf.images || []).length}`);
  }

  console.log(JSON.stringify({
    status: 'OK',
    output: outPath,
    sizeMB: Number((outBuf.length / 1048576).toFixed(2)),
    primitives: prims,
    processedPrimitives: processed,
    triangles: `${trisBefore} -> ${trisAfter}`,
    avgTexelStretch: processed > 0 ? Number((stretchSum / processed).toFixed(3)) : null,
    materialsPatched: `${patched}/${(verify.gltf.materials || []).length}`,
    uniqueEmbeddedImages: validImgs,
    extensionsUsed: verify.gltf.extensionsUsed || []
  }, null, 2));
}

main();
