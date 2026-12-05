#!/usr/bin/env node
/**
 * stamp_glb.mjs — Zero-dependency glTF 2.0 `asset.extras.forma_stamp` stamper for Forma Studio.
 *
 * Embeds the dual-track mode ("cad" | "game") and optional technical metadata (title, drawing_no,
 * units, material, scale, mass_kg, bom) directly inside a binary `.glb` without modifying geometry.
 *
 * Usage:
 *   node stamp_glb.mjs <input.glb> [--out output.glb] --track cad|game [--title "..."] [--dwg "..."]
 *                      [--units mm|m] [--material "..."] [--scale auto|1:1|1:2] [--mass 127.2] [--meta meta.json]
 */
import fs from 'fs';

const args = process.argv.slice(2);
const inPath = args[0];
if (!inPath) {
  console.error('Usage: node stamp_glb.mjs <input.glb> [--out output.glb] --track cad|game [--meta meta.json]');
  process.exit(1);
}

let outPath = inPath;
const stamp = {
  schema: 1,
  track: 'cad',
  units: 'mm',
  title: '',
  drawing_no: '',
  material: '',
  scale: 'auto',
  mass_kg: null,
  default_mood: 'studio',
  bom: [],
};

for (let i = 1; i < args.length; i++) {
  const a = args[i];
  const next = () => args[++i];
  if (a === '--out' || a === '-o') outPath = next();
  else if (a === '--track') stamp.track = (next() || 'cad').toLowerCase() === 'game' ? 'game' : 'cad';
  else if (a === '--units') stamp.units = next();
  else if (a === '--title') stamp.title = next();
  else if (a === '--dwg' || a === '--drawing-no') stamp.drawing_no = next();
  else if (a === '--material') stamp.material = next();
  else if (a === '--scale') stamp.scale = next();
  else if (a === '--mass') { const m = parseFloat(next()); if (Number.isFinite(m)) stamp.mass_kg = m; }
  else if (a === '--mood') stamp.default_mood = next();
  else if (a === '--meta') {
    const meta = JSON.parse(fs.readFileSync(next(), 'utf8'));
    Object.assign(stamp, meta);
  }
}

const buf = fs.readFileSync(inPath);
if (buf.length < 20 || buf.readUInt32LE(0) !== 0x46546C67) {
  throw new Error('Invalid GLB file: missing glTF magic');
}
const jsonLen = buf.readUInt32LE(12);
if (buf.readUInt32LE(16) !== 0x4E4F534A) {
  throw new Error('Invalid GLB file: missing JSON chunk');
}
const gltf = JSON.parse(buf.slice(20, 20 + jsonLen).toString('utf8'));
const rest = buf.slice(20 + jsonLen);

gltf.asset = gltf.asset || { version: '2.0' };
gltf.asset.extras = gltf.asset.extras || {};
gltf.asset.extras.forma_stamp = stamp;

let jsonBuf = Buffer.from(JSON.stringify(gltf), 'utf8');
const pad = (4 - (jsonBuf.length % 4)) % 4;
if (pad) jsonBuf = Buffer.concat([jsonBuf, Buffer.alloc(pad, 0x20)]);

const totalLen = 12 + 8 + jsonBuf.length + rest.length;
const header = Buffer.alloc(12);
header.writeUInt32LE(0x46546C67, 0);
header.writeUInt32LE(2, 4);
header.writeUInt32LE(totalLen, 8);

const jsonHdr = Buffer.alloc(8);
jsonHdr.writeUInt32LE(jsonBuf.length, 0);
jsonHdr.writeUInt32LE(0x4E4F534A, 4);

fs.writeFileSync(outPath, Buffer.concat([header, jsonHdr, jsonBuf, rest]));
console.log(JSON.stringify({ status: 'OK', output: outPath, forma_stamp: stamp }, null, 2));
