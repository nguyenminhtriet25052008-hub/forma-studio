#!/usr/bin/env node
/**
 * build_viewer.mjs — Universal AAA Look-Dev PBR Viewer Generator for Forma GLBs (v3.0)
 * Base64-embeds .glb (+ optional real CC0 .hdr IBL) into a single double-click HTML file with:
 *   - 5:1 Cinematic Key-to-Fill lighting contrast (zero flat ambient washout!)
 *   - Real-time GTAOPass (Ground-Truth Ambient Occlusion) + selective UnrealBloomPass + OutputPass
 *   - Tight auto-fitted PCFSoft shadow frustum with normalBias & radius tuning
 *   - 4 domain-agnostic Look-Dev presets: Studio Look-Dev, Overcast Mist, Golden Hour, Dark Dramatic
 *   - HUD inspection toggles: GTAO, Bloom, Wireframe, Auto-Rotate + auto-fitted 4 camera presets
 *
 * Usage:
 *   node build_viewer.mjs <model.glb> <viewer.html> [--title "..."] [--hdri path.hdr] [--presets presets.json] [--mood studio|mist|golden|night]
 */
import fs from 'fs';

const args = process.argv.slice(2);
const glbPath = args[0];
const outPath = args[1];
if (!glbPath || !outPath) {
  console.error('Usage: node build_viewer.mjs <model.glb> <viewer.html> [--title "..."] [--hdri path.hdr] [--presets presets.json] [--mood studio|mist|golden|night]');
  process.exit(1);
}

let title = 'Forma 3D Look-Dev Viewer';
let hdriPath = null;
let presetsPath = null;
let defaultMood = 'studio';
for (let i = 2; i < args.length; i++) {
  if (args[i] === '--title' && args[i + 1]) title = args[++i];
  if (args[i] === '--hdri' && args[i + 1]) hdriPath = args[++i];
  if (args[i] === '--presets' && args[i + 1]) presetsPath = args[++i];
  if (args[i] === '--mood' && args[i + 1]) defaultMood = args[++i];
}

const glbBuf = fs.readFileSync(glbPath);
const glbB64 = glbBuf.toString('base64');
const hdriB64 = hdriPath && fs.existsSync(hdriPath) ? fs.readFileSync(hdriPath).toString('base64') : '';
const customPresets = presetsPath && fs.existsSync(presetsPath) ? JSON.parse(fs.readFileSync(presetsPath, 'utf8')) : null;
const safeTitle = title.replace(/[<>&"]/g, '');

const html = `<!DOCTYPE html>
<html lang="vi">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<title>${safeTitle}</title>
<style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  html, body { width: 100%; height: 100%; overflow: hidden; background: #14171c; font-family: system-ui, -apple-system, 'Segoe UI', sans-serif; color: #e8edf2; }
  #hud { position: fixed; top: 14px; left: 14px; z-index: 10; background: rgba(15, 19, 25, 0.80); backdrop-filter: blur(12px); border: 1px solid rgba(255,255,255,0.12); border-radius: 12px; padding: 12px 14px; width: 300px; box-shadow: 0 14px 36px rgba(0,0,0,0.5); }
  #hud h1 { font-size: 14px; font-weight: 700; margin-bottom: 4px; color: #f4f7fa; }
  #hud p { font-size: 11px; color: #96a8ba; margin-bottom: 8px; line-height: 1.4; }
  .section-label { font-size: 10px; text-transform: uppercase; letter-spacing: 0.08em; color: #7c90a4; margin: 9px 0 5px; }
  .btn-grid { display: flex; flex-wrap: wrap; gap: 5px; }
  button { background: rgba(255,255,255,0.07); color: #e4ebf3; border: 1px solid rgba(255,255,255,0.13); border-radius: 7px; padding: 5px 8px; font-size: 11px; cursor: pointer; transition: all 0.14s; }
  button:hover { background: rgba(255,255,255,0.16); }
  button.active { background: #3b82f6; border-color: #60a5fa; color: #fff; }
  button.toggle-on { background: #10b981; border-color: #34d399; color: #062118; font-weight: 600; }
  #status { position: fixed; bottom: 14px; left: 14px; font-size: 11px; background: rgba(15,19,25,0.78); padding: 6px 10px; border-radius: 8px; border: 1px solid rgba(255,255,255,0.1); color: #b5c4d4; }
</style>
<script type="importmap">
{
  "imports": {
    "three": "https://esm.sh/three@0.170.0",
    "three/addons/": "https://esm.sh/three@0.170.0/examples/jsm/"
  }
}
</script>
</head>
<body>
<div id="hud">
  <h1>${safeTitle}</h1>
  <p>Chuột trái: xoay · Chuột phải: dịch chuyển · Cuộn: phóng to/nhỏ · glTF 2.0 PBR${hdriB64 ? ' + HDRI IBL' : ''} + GTAO</p>
  <div class="section-label">Góc máy (Camera)</div>
  <div class="btn-grid" id="cam-btns"></div>
  <div class="section-label">Ánh sáng Look-Dev (Tương phản 5:1)</div>
  <div class="btn-grid" id="mood-btns">
    <button data-mood="studio">Studio Look-Dev</button>
    <button data-mood="mist">Overcast Mist</button>
    <button data-mood="golden">Golden Hour</button>
    <button data-mood="night">Dark Dramatic</button>
  </div>
  <div class="section-label">Kiểm định & Hậu kỳ</div>
  <div class="btn-grid">
    <button id="btn-ao" class="toggle-on">GTAO</button>
    <button id="btn-bloom" class="toggle-on">Bloom</button>
    <button id="btn-wire">Wireframe</button>
    <button id="btn-spin">Auto-Rotate</button>
  </div>
</div>
<div id="status">Đang giải mã mô hình PBR...</div>

<script type="module">
import * as THREE from 'three';
import { OrbitControls } from 'three/addons/controls/OrbitControls.js';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { RGBELoader } from 'three/addons/loaders/RGBELoader.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import { EffectComposer } from 'three/addons/postprocessing/EffectComposer.js';
import { RenderPass } from 'three/addons/postprocessing/RenderPass.js';
import { GTAOPass } from 'three/addons/postprocessing/GTAOPass.js';
import { UnrealBloomPass } from 'three/addons/postprocessing/UnrealBloomPass.js';
import { OutputPass } from 'three/addons/postprocessing/OutputPass.js';

const GLB_B64 = "${glbB64}";
const HDRI_B64 = "${hdriB64}";
const CUSTOM_PRESETS = ${JSON.stringify(customPresets)};
const DEFAULT_MOOD = "${defaultMood}";

function b64ToArrayBuffer(b64) {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes.buffer;
}

const renderer = new THREE.WebGLRenderer({ antialias: true, powerPreference: 'high-performance' });
renderer.setSize(window.innerWidth, window.innerHeight);
renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
renderer.shadowMap.enabled = true;
renderer.shadowMap.type = THREE.PCFSoftShadowMap;
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.toneMappingExposure = 1.06;
renderer.outputColorSpace = THREE.SRGBColorSpace;
document.body.appendChild(renderer.domElement);

const scene = new THREE.Scene();
const camera = new THREE.PerspectiveCamera(40, window.innerWidth / window.innerHeight, 0.02, 500);
const controls = new OrbitControls(camera, renderer.domElement);
controls.enableDamping = true;
controls.dampingFactor = 0.06;

const pmrem = new THREE.PMREMGenerator(renderer);
if (HDRI_B64) {
  const hdrData = new RGBELoader().parse(b64ToArrayBuffer(HDRI_B64));
  const dataTex = new THREE.DataTexture(hdrData.data, hdrData.width, hdrData.height, THREE.RGBAFormat, hdrData.type);
  dataTex.mapping = THREE.EquirectangularReflectionMapping;
  dataTex.needsUpdate = true;
  scene.environment = pmrem.fromEquirectangular(dataTex).texture;
  dataTex.dispose();
} else {
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
}

// High-contrast 3-point sculpting rig (5:1 key-to-fill ratio prevents flat plastic look!)
const hemi = new THREE.HemisphereLight(0xd8e4f0, 0x24282e, 0.28);
scene.add(hemi);
const keyLight = new THREE.DirectionalLight(0xfff6e8, 2.8);
keyLight.castShadow = true;
keyLight.shadow.mapSize.set(2048, 2048);
keyLight.shadow.bias = -0.0003;
keyLight.shadow.normalBias = 0.022;
keyLight.shadow.radius = 2.2;
scene.add(keyLight);
scene.add(keyLight.target);
const rimLight = new THREE.DirectionalLight(0x9ec5ef, 0.85);
scene.add(rimLight);
scene.add(rimLight.target);

// Post-processing pipeline (RenderPass -> GTAOPass -> UnrealBloomPass -> OutputPass)
let composer = null, gtaoPass = null, bloomPass = null;
try {
  composer = new EffectComposer(renderer);
  composer.addPass(new RenderPass(scene, camera));
  gtaoPass = new GTAOPass(scene, camera, window.innerWidth, window.innerHeight);
  gtaoPass.output = GTAOPass.OUTPUT.Default;
  gtaoPass.updateGtaoMaterial({ radius: 0.45, distanceExponent: 1.8, thickness: 1.0, scale: 1.15, samples: 12 });
  composer.addPass(gtaoPass);
  bloomPass = new UnrealBloomPass(new THREE.Vector2(window.innerWidth, window.innerHeight), 0.26, 0.45, 0.92);
  composer.addPass(bloomPass);
  composer.addPass(new OutputPass());
} catch (e) {
  console.warn('Post-processing fallback to direct render:', e);
  composer = null;
}

let sceneCenter = new THREE.Vector3(0, 0, 0);
let sceneRadius = 2.0;
const accentLights = [];

const MOODS = {
  studio: { bg: 0x1b1f26, fogD: 0.000, exp: 1.06, envI: 0.55, keyC: 0xfff8ee, keyI: 2.8, keyDir: [0.85, 0.68, 0.80], rimC: 0x99c2f0, rimI: 0.90, hemiS: 0xdbe6f2, hemiG: 0x262a32, hemiI: 0.28 },
  mist:   { bg: 0x222c34, fogD: 0.018, exp: 1.05, envI: 0.42, keyC: 0xdfeaf5, keyI: 2.6, keyDir: [0.95, 0.52, 0.72], rimC: 0x8db6d8, rimI: 0.70, hemiS: 0xaec2d2, hemiG: 0x242a22, hemiI: 0.26 },
  golden: { bg: 0x2f231e, fogD: 0.012, exp: 1.10, envI: 0.45, keyC: 0xffb86c, keyI: 3.5, keyDir: [1.10, 0.36, 0.55], rimC: 0x7da4d4, rimI: 0.75, hemiS: 0xffd19e, hemiG: 0x2d2018, hemiI: 0.22 },
  night:  { bg: 0x0a1019, fogD: 0.020, exp: 1.00, envI: 0.22, keyC: 0x82aee6, keyI: 1.8, keyDir: [-0.90, 0.65, 0.70], rimC: 0xb4d2f8, rimI: 1.10, hemiS: 0x3b5375, hemiG: 0x0d1117, hemiI: 0.14 }
};

function positionLights(m) {
  const dist = sceneRadius * 3.2;
  keyLight.position.set(sceneCenter.x + m.keyDir[0] * dist, sceneCenter.y + m.keyDir[1] * dist, sceneCenter.z + m.keyDir[2] * dist);
  keyLight.target.position.copy(sceneCenter);
  rimLight.position.set(sceneCenter.x - m.keyDir[0] * dist, sceneCenter.y + m.keyDir[1] * dist * 0.6, sceneCenter.z - m.keyDir[2] * dist);
  rimLight.target.position.copy(sceneCenter);
}

let currentMood = DEFAULT_MOOD;
function applyMood(key) {
  currentMood = MOODS[key] ? key : 'studio';
  const m = MOODS[currentMood];
  scene.background = new THREE.Color(m.bg);
  scene.fog = m.fogD > 0 ? new THREE.FogExp2(m.bg, m.fogD / Math.max(1, sceneRadius / 8)) : null;
  renderer.toneMappingExposure = m.exp;
  scene.environmentIntensity = m.envI;
  keyLight.color.setHex(m.keyC); keyLight.intensity = m.keyI;
  rimLight.color.setHex(m.rimC); rimLight.intensity = m.rimI;
  hemi.color.setHex(m.hemiS); hemi.groundColor.setHex(m.hemiG); hemi.intensity = m.hemiI;
  positionLights(m);
  document.querySelectorAll('#mood-btns button').forEach(b => b.classList.toggle('active', b.dataset.mood === currentMood));
}
document.querySelectorAll('#mood-btns button').forEach(b => b.addEventListener('click', () => applyMood(b.dataset.mood)));

let wireOn = false, spinOn = false;
document.getElementById('btn-ao').addEventListener('click', (e) => {
  if (!gtaoPass) return;
  gtaoPass.enabled = !gtaoPass.enabled;
  e.target.classList.toggle('toggle-on', gtaoPass.enabled);
});
document.getElementById('btn-bloom').addEventListener('click', (e) => {
  if (!bloomPass) return;
  bloomPass.enabled = !bloomPass.enabled;
  e.target.classList.toggle('toggle-on', bloomPass.enabled);
});
document.getElementById('btn-wire').addEventListener('click', (e) => {
  wireOn = !wireOn;
  scene.traverse(o => { if (o.isMesh && o.material) { const ms = Array.isArray(o.material) ? o.material : [o.material]; ms.forEach(m => m.wireframe = wireOn); } });
  e.target.classList.toggle('toggle-on', wireOn);
});
document.getElementById('btn-spin').addEventListener('click', (e) => {
  spinOn = !spinOn;
  controls.autoRotate = spinOn;
  controls.autoRotateSpeed = 1.2;
  e.target.classList.toggle('toggle-on', spinOn);
});

let animCam = null;
function goCamera(pos, target) {
  animCam = { t: 0, p0: camera.position.clone(), p1: new THREE.Vector3(...pos), t0: controls.target.clone(), t1: new THREE.Vector3(...target) };
}

new GLTFLoader().parse(b64ToArrayBuffer(GLB_B64), '', (gltf) => {
  const root = gltf.scene;
  let meshes = 0, tris = 0;
  root.traverse((o) => {
    if (o.isMesh) {
      o.castShadow = true; o.receiveShadow = true; meshes++;
      tris += o.geometry.index ? o.geometry.index.count / 3 : o.geometry.attributes.position.count / 3;
    }
  });
  scene.add(root);

  const box = new THREE.Box3().setFromObject(root);
  const sphere = box.getBoundingSphere(new THREE.Sphere());
  sceneCenter.copy(sphere.center);
  sceneRadius = Math.max(0.25, sphere.radius);

  // Tightly fit shadow frustum & GTAO radius to actual model dimensions
  const sr = sceneRadius * 1.18;
  keyLight.shadow.camera.left = -sr; keyLight.shadow.camera.right = sr;
  keyLight.shadow.camera.top = sr; keyLight.shadow.camera.bottom = -sr;
  keyLight.shadow.camera.near = Math.max(0.05, sceneRadius * 0.4);
  keyLight.shadow.camera.far = sceneRadius * 7.5;
  keyLight.shadow.camera.updateProjectionMatrix();
  camera.near = Math.max(0.01, sceneRadius * 0.01);
  camera.far = Math.max(100, sceneRadius * 40);
  camera.updateProjectionMatrix();
  if (gtaoPass) gtaoPass.updateGtaoMaterial({ radius: Math.max(0.06, Math.min(0.65, sceneRadius * 0.08)) });

  applyMood(DEFAULT_MOOD);

  const presets = CUSTOM_PRESETS?.cameras || [
    { label: 'Hero 3/4',  pos: [sceneCenter.x + sceneRadius * 1.65, sceneCenter.y + sceneRadius * 0.72, sceneCenter.z + sceneRadius * 1.85], target: [sceneCenter.x, sceneCenter.y, sceneCenter.z] },
    { label: 'Mặt trước', pos: [sceneCenter.x, sceneCenter.y + sceneRadius * 0.20, sceneCenter.z + sceneRadius * 2.35], target: [sceneCenter.x, sceneCenter.y, sceneCenter.z] },
    { label: 'Mặt bên',   pos: [sceneCenter.x + sceneRadius * 2.35, sceneCenter.y + sceneRadius * 0.25, sceneCenter.z], target: [sceneCenter.x, sceneCenter.y, sceneCenter.z] },
    { label: 'Cận cảnh',  pos: [sceneCenter.x + sceneRadius * 0.65, sceneCenter.y + sceneRadius * 0.22, sceneCenter.z + sceneRadius * 0.90], target: [sceneCenter.x, sceneCenter.y, sceneCenter.z] }
  ];

  if (CUSTOM_PRESETS?.pointLights) {
    for (const pl of CUSTOM_PRESETS.pointLights) {
      const l = new THREE.PointLight(pl.color || 0xff9438, pl.intensity || 2.5, pl.distance || 6, 1.8);
      l.position.set(...pl.pos);
      scene.add(l);
      accentLights.push({ light: l, base: l.intensity, phase: Math.random() * 6.28 });
    }
  }

  const camBtns = document.getElementById('cam-btns');
  presets.forEach((p, idx) => {
    const btn = document.createElement('button');
    btn.textContent = p.label;
    if (idx === 0) btn.classList.add('active');
    btn.addEventListener('click', () => {
      goCamera(p.pos, p.target);
      camBtns.querySelectorAll('button').forEach(x => x.classList.remove('active'));
      btn.classList.add('active');
    });
    camBtns.appendChild(btn);
  });
  camera.position.set(...presets[0].pos);
  controls.target.set(...presets[0].target);
  controls.update();

  document.getElementById('status').textContent = \`Sẵn sàng · \${meshes} meshes · \${Math.round(tris).toLocaleString()} tam giác · Look-Dev PBR + GTAO\`;
}, (err) => {
  document.getElementById('status').textContent = 'Lỗi nạp GLB: ' + err.message;
});

const clock = new THREE.Clock();
function animate() {
  requestAnimationFrame(animate);
  const dt = Math.min(clock.getDelta(), 0.05);
  const t = clock.elapsedTime;
  if (animCam) {
    animCam.t = Math.min(1, animCam.t + dt * 2.2);
    const k = 1 - Math.pow(1 - animCam.t, 3);
    camera.position.lerpVectors(animCam.p0, animCam.p1, k);
    controls.target.lerpVectors(animCam.t0, animCam.t1, k);
    if (animCam.t >= 1) animCam = null;
  }
  for (const a of accentLights) {
    a.light.intensity = a.base * (0.90 + 0.12 * Math.sin(t * 7.3 + a.phase) + 0.06 * Math.sin(t * 17.1));
  }
  controls.update();
  if (composer) composer.render();
  else renderer.render(scene, camera);
}
animate();

window.addEventListener('resize', () => {
  const w = window.innerWidth, h = window.innerHeight;
  camera.aspect = w / h;
  camera.updateProjectionMatrix();
  renderer.setSize(w, h);
  if (composer) composer.setSize(w, h);
});
</script>
</body>
</html>`;

fs.writeFileSync(outPath, html, 'utf8');
console.log(`SUCCESS: Wrote ${outPath} (${(Buffer.byteLength(html) / 1048576).toFixed(2)} MB, GLB=${(glbBuf.length / 1048576).toFixed(2)} MB${hdriB64 ? ', HDRI embedded' : ''}, defaultMood=${defaultMood})`);
