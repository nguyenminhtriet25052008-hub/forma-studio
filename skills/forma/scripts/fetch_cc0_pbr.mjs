#!/usr/bin/env node
/**
 * fetch_cc0_pbr.mjs — Zero-dependency CC0 PBR & HDRI Search + On-Demand Cache CLI for Forma
 * Searches ~2,875+ locally indexed Poly Haven + ambientCG assets in ~10ms,
 * downloads 1K/2K/4K CC0 maps on demand, and caches them locally for instant offline reuse.
 *
 * Usage:
 *   node fetch_cc0_pbr.mjs search "<query>" [--type texture|hdri|all] [--limit 15]
 *   node fetch_cc0_pbr.mjs get polyhaven <slug> [1k|2k|4k] [--format jpg|png]
 *   node fetch_cc0_pbr.mjs get ambientcg <AssetId> [1K-JPG|2K-JPG|4K-PNG]
 *   node fetch_cc0_pbr.mjs get-hdri <slug> [1k|2k|4k]
 *   node fetch_cc0_pbr.mjs lookup-mat "<name>"
 *   node fetch_cc0_pbr.mjs list-local
 */
import fs from 'fs';
import path from 'path';
import { execFileSync } from 'child_process';

const LIB_ROOT = process.env.FORMA_PBR_LIB || path.resolve(process.cwd(), 'forma_pbr_library');
const DB_DIR = path.join(LIB_ROOT, '_database');
const CACHE_DIR = path.join(LIB_ROOT, 'cache');
const HDRI_DIR = path.join(LIB_ROOT, '_hdri');
const HEADERS = { 'User-Agent': 'FormaPBRSkill/2.0 (CC0 Asset Fetcher)' };

async function fetchJson(url) {
  const res = await fetch(url, { headers: HEADERS });
  if (!res.ok) throw new Error(`HTTP ${res.status} for ${url}`);
  return res.json();
}

async function downloadFile(url, dest) {
  const res = await fetch(url, { headers: HEADERS });
  if (!res.ok) throw new Error(`HTTP ${res.status} downloading ${url}`);
  const ab = await res.arrayBuffer();
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, Buffer.from(ab));
  return ab.byteLength;
}

function loadLocalSlugs() {
  const found = new Map();
  const catPath = path.join(LIB_ROOT, 'catalog.json');
  if (fs.existsSync(catPath)) {
    const cat = JSON.parse(fs.readFileSync(catPath, 'utf8'));
    for (const m of cat.materials || []) found.set(m.slug, path.join(LIB_ROOT, m.folder));
    for (const h of cat.hdris || []) found.set(h.slug, path.join(HDRI_DIR, h.file));
  }
  for (const prov of ['polyhaven', 'ambientcg']) {
    const pdir = path.join(CACHE_DIR, prov);
    if (!fs.existsSync(pdir)) continue;
    for (const entry of fs.readdirSync(pdir)) {
      const slug = entry.replace(/_(1k|2k|4k|1K-JPG|2K-JPG|4K-PNG)$/i, '');
      found.set(slug, path.join(pdir, entry));
    }
  }
  return found;
}

function cmdSearch(args) {
  const query = (args[0] || '').toLowerCase().trim();
  let typeFilter = 'all';
  let limit = 15;
  for (let i = 1; i < args.length; i++) {
    if (args[i] === '--type' && args[i + 1]) typeFilter = args[++i].toLowerCase();
    if (args[i] === '--limit' && args[i + 1]) limit = parseInt(args[++i], 10) || 15;
  }
  const tokens = query.split(/[\s,]+/).filter(Boolean);
  const localSlugs = loadLocalSlugs();
  const results = [];

  const scoreText = (slug, name, cats, tags) => {
    const hay = `${slug} ${name} ${(cats || []).join(' ')} ${(tags || []).join(' ')}`.toLowerCase();
    let score = 0;
    for (const t of tokens) {
      if (slug.toLowerCase().includes(t)) score += 4;
      else if ((name || '').toLowerCase().includes(t)) score += 3;
      else if (hay.includes(t)) score += 2;
      else return 0; // require all tokens to match
    }
    return score;
  };

  if (typeFilter === 'all' || typeFilter === 'texture') {
    const phPath = path.join(DB_DIR, 'polyhaven_textures.json');
    if (fs.existsSync(phPath)) {
      const ph = JSON.parse(fs.readFileSync(phPath, 'utf8'));
      for (const [slug, info] of Object.entries(ph)) {
        const s = scoreText(slug, info.name, info.categories, info.tags);
        if (s > 0) results.push({ score: s + 0.5, provider: 'polyhaven', type: 'texture', id: slug, name: info.name, local: localSlugs.get(slug) || null });
      }
    }
    const acgPath = path.join(DB_DIR, 'ambientcg_materials.json');
    if (fs.existsSync(acgPath)) {
      const acg = JSON.parse(fs.readFileSync(acgPath, 'utf8'));
      for (const a of acg.assets || []) {
        const s = scoreText(a.id, a.title, [a.technique], a.tags);
        if (s > 0) results.push({ score: s, provider: 'ambientcg', type: 'texture', id: a.id, name: a.title, local: localSlugs.get(a.id) || null });
      }
    }
  }

  if (typeFilter === 'all' || typeFilter === 'hdri') {
    const hPath = path.join(DB_DIR, 'polyhaven_hdris.json');
    if (fs.existsSync(hPath)) {
      const phH = JSON.parse(fs.readFileSync(hPath, 'utf8'));
      for (const [slug, info] of Object.entries(phH)) {
        const s = scoreText(slug, info.name, info.categories, info.tags);
        if (s > 0) results.push({ score: s, provider: 'polyhaven', type: 'hdri', id: slug, name: info.name, local: localSlugs.get(slug) || null });
      }
    }
  }

  results.sort((a, b) => (b.local ? 1 : 0) - (a.local ? 1 : 0) || b.score - a.score);
  const top = results.slice(0, limit);
  console.log(JSON.stringify({ query, totalMatches: results.length, showing: top.length, results: top }, null, 2));
}

async function cmdGetPolyhaven(slug, res = '1k', fmt = 'jpg') {
  const destDir = path.join(CACHE_DIR, 'polyhaven', `${slug}_${res}`);
  const metaPath = path.join(destDir, 'metadata.json');
  if (fs.existsSync(metaPath)) {
    console.log(`CACHE HIT: ${destDir}`);
    return;
  }
  const files = await fetchJson(`https://api.polyhaven.com/files/${encodeURIComponent(slug)}`);
  fs.mkdirSync(destDir, { recursive: true });

  // Poly Haven diffuse key can be Diffuse, col1, col, or diff depending on scan vintage
  const diffuseKey = ['Diffuse', 'col1', 'coll1', 'col', 'diff', 'albedo'].find(k => files[k]);
  const mapSpecs = [
    [diffuseKey, 'albedo'],
    ['nor_gl', 'normal_gl'],
    ['arm', 'arm']
  ].filter(([k]) => Boolean(k));

  const maps = {};
  for (const [key, outBase] of mapSpecs) {
    const entry = files[key]?.[res];
    const picked = entry?.[fmt] || entry?.jpg || entry?.png;
    if (!picked?.url) continue;
    const ext = picked.url.toLowerCase().endsWith('.png') ? '.png' : '.jpg';
    const fname = `${outBase}${ext}`;
    const bytes = await downloadFile(picked.url, path.join(destDir, fname));
    maps[outBase] = { sourceKey: key, file: fname, bytes, url: picked.url };
  }
  const meta = { provider: 'polyhaven', slug, resolution: res, license: 'CC0 1.0 Universal', maps, dir: destDir };
  fs.writeFileSync(metaPath, JSON.stringify(meta, null, 2));
  console.log(`DOWNLOADED: ${destDir}`);
  console.log(JSON.stringify(meta, null, 2));
}

async function cmdGetAmbientCG(assetId, attr = '1K-JPG') {
  const destDir = path.join(CACHE_DIR, 'ambientcg', `${assetId}_${attr}`);
  const metaPath = path.join(destDir, 'metadata.json');
  if (fs.existsSync(metaPath)) {
    console.log(`CACHE HIT: ${destDir}`);
    return;
  }
  const data = await fetchJson(`https://ambientcg.com/api/v3/assets?id=${encodeURIComponent(assetId)}&include=title,maps,dimensions,downloads`);
  const asset = (data.assets || [])[0];
  if (!asset) throw new Error(`ambientCG asset not found: ${assetId}`);
  const dlEntry = (asset.downloads || []).find(d => d.attributes === attr)
    || (asset.downloads || []).find(d => /1K-JPG/i.test(d.attributes))
    || (asset.downloads || [])[0];
  if (!dlEntry?.url) throw new Error(`No downloadable ZIP for ${assetId}`);

  fs.mkdirSync(destDir, { recursive: true });
  const zipPath = path.join(destDir, `${assetId}.zip`);
  await downloadFile(dlEntry.url, zipPath);
  execFileSync('powershell', ['-NoProfile', '-Command', `Expand-Archive -Path '${zipPath.replace(/'/g, "''")}' -DestinationPath '${destDir.replace(/'/g, "''")}' -Force`]);
  fs.unlinkSync(zipPath);

  const files = fs.readdirSync(destDir);
  const maps = {};
  const matchCopy = (re, outBase) => {
    const f = files.find(n => re.test(n) && /\.(jpg|jpeg|png)$/i.test(n));
    if (!f) return;
    const ext = path.extname(f).toLowerCase() === '.png' ? '.png' : '.jpg';
    const target = `${outBase}${ext}`;
    if (f !== target) fs.copyFileSync(path.join(destDir, f), path.join(destDir, target));
    maps[outBase] = { file: target, bytes: fs.statSync(path.join(destDir, target)).size };
  };
  matchCopy(/_Color\./i, 'albedo');
  matchCopy(/_NormalGL\./i, 'normal_gl');
  matchCopy(/_Roughness\./i, 'roughness');
  matchCopy(/_AmbientOcclusion\./i, 'ao');
  matchCopy(/_Metalness\./i, 'metallic');

  const meta = { provider: 'ambientcg', id: assetId, title: asset.title, attributes: dlEntry.attributes, license: 'CC0 1.0 Universal', maps, dir: destDir };
  fs.writeFileSync(metaPath, JSON.stringify(meta, null, 2));
  console.log(`DOWNLOADED & EXTRACTED: ${destDir}`);
  console.log(JSON.stringify(meta, null, 2));
}

async function cmdGetHdri(slug, res = '1k') {
  const dest = path.join(HDRI_DIR, `${slug}_${res}.hdr`);
  if (fs.existsSync(dest)) {
    console.log(`CACHE HIT: ${dest}`);
    return;
  }
  const files = await fetchJson(`https://api.polyhaven.com/files/${encodeURIComponent(slug)}`);
  const url = files?.hdri?.[res]?.hdr?.url;
  if (!url) throw new Error(`HDRI ${slug} (${res}) not found on Poly Haven`);
  const bytes = await downloadFile(url, dest);
  console.log(`DOWNLOADED HDRI: ${dest} (${(bytes / 1024).toFixed(1)} KB)`);
}

function cmdLookupMat(query) {
  const mPath = path.join(DB_DIR, 'materials.json');
  const raw = JSON.parse(fs.readFileSync(mPath, 'utf8'));
  const list = raw.data || raw;
  const q = (query || '').toLowerCase();
  const hits = list.filter(m => (m.name || '').toLowerCase().includes(q) || (m.category || []).some(c => c.toLowerCase().includes(q))).slice(0, 8);
  console.log(JSON.stringify(hits.map(m => ({
    name: m.name,
    category: m.category,
    color: m.color,
    ior: m.ior,
    metalness: m.metalness,
    roughness: m.roughness,
    density: m.density
  })), null, 2));
}

function cmdListLocal() {
  const local = loadLocalSlugs();
  const entries = [...local.entries()].map(([slug, p]) => ({ slug, path: p }));
  console.log(JSON.stringify({ libraryRoot: LIB_ROOT, count: entries.length, entries }, null, 2));
}

const [cmd, ...rest] = process.argv.slice(2);
try {
  if (cmd === 'search') cmdSearch(rest);
  else if (cmd === 'get' && rest[0] === 'polyhaven') {
    const fmtIdx = rest.indexOf('--format');
    const fmt = fmtIdx >= 0 ? rest[fmtIdx + 1] : 'jpg';
    await cmdGetPolyhaven(rest[1], rest[2] && !rest[2].startsWith('--') ? rest[2] : '1k', fmt);
  }
  else if (cmd === 'get' && rest[0] === 'ambientcg') await cmdGetAmbientCG(rest[1], rest[2] || '1K-JPG');
  else if (cmd === 'get-hdri') await cmdGetHdri(rest[0], rest[1] || '1k');
  else if (cmd === 'lookup-mat') cmdLookupMat(rest[0] || '');
  else if (cmd === 'list-local') cmdListLocal();
  else {
    console.log('Usage: fetch_cc0_pbr.mjs <search|get polyhaven|get ambientcg|get-hdri|lookup-mat|list-local> ...');
    process.exit(1);
  }
} catch (err) {
  console.error('ERROR:', err.message);
  process.exit(1);
}
