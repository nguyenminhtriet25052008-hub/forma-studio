import React, { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { RGBELoader } from "three/examples/jsm/loaders/RGBELoader.js";
import { EffectComposer } from "three/examples/jsm/postprocessing/EffectComposer.js";
import { RenderPass } from "three/examples/jsm/postprocessing/RenderPass.js";
import { GTAOPass } from "three/examples/jsm/postprocessing/GTAOPass.js";
import { UnrealBloomPass } from "three/examples/jsm/postprocessing/UnrealBloomPass.js";
import { OutputPass } from "three/examples/jsm/postprocessing/OutputPass.js";
import { invoke } from "@tauri-apps/api/core";
import { GlbAssetStats, HdriEntry } from "../types";

export type UeViewMode = "lit" | "unlit" | "wireframe" | "normals" | "uv";
export type UeMood = "studio" | "mist" | "golden" | "night";

interface Props {
  glbBase64: string;
  stats: GlbAssetStats;
  hdris: HdriEntry[];
  lang: "en" | "vi";
  onNotify: (msg: string) => void;
}

function b64ToBuf(b64: string): ArrayBuffer {
  const s = atob(b64);
  const u = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
  return u.buffer;
}

function makeUvCheckerTexture(): THREE.CanvasTexture {
  const c = document.createElement("canvas");
  c.width = 512;
  c.height = 512;
  const ctx = c.getContext("2d")!;
  const n = 8;
  const step = 512 / n;
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      ctx.fillStyle = (x + y) % 2 === 0 ? "#e2e8f0" : "#334155";
      ctx.fillRect(x * step, y * step, step, step);
    }
  }
  ctx.strokeStyle = "#3b82f6";
  ctx.lineWidth = 3;
  ctx.strokeRect(2, 2, 508, 508);
  const tex = new THREE.CanvasTexture(c);
  tex.wrapS = THREE.RepeatWrapping;
  tex.wrapT = THREE.RepeatWrapping;
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

export const GameViewportUE5: React.FC<Props> = ({ glbBase64, stats, hdris, lang, onNotify }) => {
  const mountRef = useRef<HTMLDivElement>(null);
  const [viewMode, setViewMode] = useState<UeViewMode>("lit");
  const [mood, setMood] = useState<UeMood>("studio");
  const [gtaoOn, setGtaoOn] = useState(true);
  const [bloomOn, setBloomOn] = useState(false);
  const [spinOn, setSpinOn] = useState(false);
  const [hiddenNodes, setHiddenNodes] = useState<Set<string>>(new Set());

  const ref = useRef<{
    renderer?: THREE.WebGLRenderer;
    scene?: THREE.Scene;
    camera?: THREE.PerspectiveCamera;
    controls?: OrbitControls;
    composer?: EffectComposer;
    gtao?: GTAOPass;
    bloom?: UnrealBloomPass;
    root?: THREE.Object3D;
    keyLight?: THREE.DirectionalLight;
    hemiLight?: THREE.HemisphereLight;
    origMats: Map<string, THREE.Material | THREE.Material[]>;
    uvTex?: THREE.CanvasTexture;
    pmrem?: THREE.PMREMGenerator;
  }>({ origMats: new Map() });

  useEffect(() => {
    const el = mountRef.current;
    if (!el) return;

    const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true, alpha: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setSize(el.clientWidth, el.clientHeight);
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.05;
    renderer.shadowMap.enabled = true;
    renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    el.innerHTML = "";
    el.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    scene.background = new THREE.Color(0x16191f);
    const camera = new THREE.PerspectiveCamera(40, el.clientWidth / Math.max(1, el.clientHeight), 0.01, 200);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;

    const hemi = new THREE.HemisphereLight(0xdce8ff, 0x262930, 0.55);
    scene.add(hemi);
    const key = new THREE.DirectionalLight(0xfff6ea, 2.8);
    key.position.set(3.2, 4.5, 3.0);
    key.castShadow = true;
    scene.add(key);
    const rim = new THREE.DirectionalLight(0x93c5fd, 0.9);
    rim.position.set(-3.0, 2.0, -3.5);
    scene.add(rim);

    const grid = new THREE.GridHelper(4, 24, 0x3b4252, 0x232730);
    scene.add(grid);

    const composer = new EffectComposer(renderer);
    composer.addPass(new RenderPass(scene, camera));
    const gtao = new GTAOPass(scene, camera, el.clientWidth, el.clientHeight);
    composer.addPass(gtao);
    const bloom = new UnrealBloomPass(new THREE.Vector2(el.clientWidth, el.clientHeight), 0.25, 0.35, 0.9);
    bloom.enabled = false;
    composer.addPass(bloom);
    composer.addPass(new OutputPass());

    const st = ref.current;
    st.renderer = renderer;
    st.scene = scene;
    st.camera = camera;
    st.controls = controls;
    st.composer = composer;
    st.gtao = gtao;
    st.bloom = bloom;
    st.keyLight = key;
    st.hemiLight = hemi;
    st.origMats.clear();
    st.uvTex = makeUvCheckerTexture();
    st.pmrem = new THREE.PMREMGenerator(renderer);

    new GLTFLoader().parse(b64ToBuf(glbBase64), "", (gltf) => {
      const root = gltf.scene;
      root.traverse((o) => {
        if ((o as THREE.Mesh).isMesh) {
          const m = o as THREE.Mesh;
          m.castShadow = true;
          m.receiveShadow = true;
          st.origMats.set(m.uuid, m.material);
        }
      });
      scene.add(root);
      st.root = root;

      const box = new THREE.Box3().setFromObject(root);
      const sp = box.getBoundingSphere(new THREE.Sphere());
      const r = Math.max(0.15, sp.radius);
      grid.position.set(sp.center.x, box.min.y, sp.center.z);
      grid.scale.setScalar(Math.max(0.2, r * 1.4));
      camera.position.set(sp.center.x + r * 1.85, sp.center.y + r * 0.85, sp.center.z + r * 2.0);
      controls.target.copy(sp.center);
      controls.update();
      (window as any).__formaSetGameCam = (preset: string) => {
        const d = r * 2.4;
        const c = sp.center;
        if (preset === "front") {
          camera.position.set(c.x, c.y, c.z - d);
          controls.target.copy(c);
        } else if (preset === "back") {
          camera.position.set(c.x, c.y, c.z + d);
          controls.target.copy(c);
        } else if (preset === "left") {
          camera.position.set(c.x - d, c.y, c.z);
          controls.target.copy(c);
        } else if (preset === "right") {
          camera.position.set(c.x + d, c.y, c.z);
          controls.target.copy(c);
        } else if (preset === "top") {
          camera.position.set(c.x, c.y + d, c.z + 0.001);
          controls.target.copy(c);
        } else if (preset === "closeup") {
          const targetY = c.y + (box.max.y - box.min.y) * 0.22;
          camera.position.set(c.x, targetY, c.z - d * 0.42);
          controls.target.set(c.x, targetY, c.z);
        } else {
          camera.position.set(c.x + r * 1.85, c.y + r * 0.85, c.z + r * 2.0);
          controls.target.copy(c);
        }
        controls.update();
      };
      (window as any).__formaCapture = () => {
        controls.update();
        composer.render();
        return renderer.domElement.toDataURL("image/png");
      };
      (window as any).__formaModelReady = true;
    });

    // Auto-load local Studio HDRI if present
    const studioHdri = hdris.find((h) => h.name.toLowerCase().includes("studio")) || hdris[0];
    if (studioHdri) {
      invoke<string>("read_hdri_b64", { path: studioHdri.path })
        .then((b64) => {
          const loader = new RGBELoader();
          const tex = loader.parse(b64ToBuf(b64));
          const dataTex = new THREE.DataTexture(
            tex.data as unknown as ArrayBufferView<ArrayBuffer>,
            tex.width,
            tex.height,
            THREE.RGBAFormat,
            tex.type
          );
          dataTex.mapping = THREE.EquirectangularReflectionMapping;
          dataTex.needsUpdate = true;
          const env = st.pmrem!.fromEquirectangular(dataTex).texture;
          scene.environment = env;
          dataTex.dispose();
        })
        .catch(() => {});
    }

    let raf = 0;
    const tick = () => {
      raf = requestAnimationFrame(tick);
      controls.update();
      composer.render();
    };
    tick();

    const ro = new ResizeObserver(() => {
      if (!el.clientWidth || !el.clientHeight) return;
      camera.aspect = el.clientWidth / el.clientHeight;
      camera.updateProjectionMatrix();
      renderer.setSize(el.clientWidth, el.clientHeight);
      composer.setSize(el.clientWidth, el.clientHeight);
    });
    ro.observe(el);

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      st.uvTex?.dispose();
      st.pmrem?.dispose();
      controls.dispose();
      renderer.dispose();
    };
  }, [glbBase64]);

  // Apply UE5 View Mode, Lighting Mood, GTAO, Bloom, Spin & Outliner visibility
  useEffect(() => {
    const st = ref.current;
    if (st.gtao) st.gtao.enabled = gtaoOn;
    if (st.bloom) st.bloom.enabled = bloomOn;
    if (st.controls) {
      st.controls.autoRotate = spinOn;
      st.controls.autoRotateSpeed = 1.4;
    }

    if (st.scene && st.keyLight && st.hemiLight) {
      const cfg = {
        studio: { bg: 0x16191f, key: 0xfff8f0, ki: 2.8, hi: 0.6 },
        mist: { bg: 0x262f3a, key: 0xdbeafe, ki: 1.9, hi: 0.9 },
        golden: { bg: 0x221a16, key: 0xffb36b, ki: 3.1, hi: 0.45 },
        night: { bg: 0x0b0e14, key: 0x7dd3fc, ki: 2.2, hi: 0.25 },
      }[mood];
      st.scene.background = new THREE.Color(cfg.bg);
      st.keyLight.color.setHex(cfg.key);
      st.keyLight.intensity = cfg.ki;
      st.hemiLight.intensity = cfg.hi;
    }

    if (st.root) {
      st.root.traverse((o) => {
        if (o.name) o.visible = !hiddenNodes.has(o.name);
        if ((o as THREE.Mesh).isMesh) {
          const m = o as THREE.Mesh;
          const orig = st.origMats.get(m.uuid);
          if (viewMode === "lit" && orig) {
            m.material = orig;
            const arr = Array.isArray(orig) ? orig : [orig];
            arr.forEach((x) => {
              if ("wireframe" in x) (x as THREE.MeshStandardMaterial).wireframe = false;
            });
          } else if (viewMode === "wireframe" && orig) {
            m.material = orig;
            const arr = Array.isArray(orig) ? orig : [orig];
            arr.forEach((x) => {
              if ("wireframe" in x) (x as THREE.MeshStandardMaterial).wireframe = true;
            });
          } else if (viewMode === "normals") {
            m.material = new THREE.MeshNormalMaterial();
          } else if (viewMode === "uv") {
            m.material = new THREE.MeshBasicMaterial({ map: st.uvTex });
          } else if (viewMode === "unlit" && orig) {
            const base = (Array.isArray(orig) ? orig[0] : orig) as THREE.MeshStandardMaterial;
            m.material = new THREE.MeshBasicMaterial({
              color: base.color ? base.color.clone() : new THREE.Color(0xcccccc),
              map: base.map || null,
            });
          }
        }
      });
    }
  }, [viewMode, mood, gtaoOn, bloomOn, spinOn, hiddenNodes]);

  const capturePng = (transparent: boolean) => {
    const st = ref.current;
    if (!st.renderer || !st.scene || !st.camera) return;
    const prevBg = st.scene.background;
    if (transparent) {
      st.scene.background = null;
      st.renderer.setClearAlpha(0);
    }
    st.renderer.render(st.scene, st.camera);
    const dataUrl = st.renderer.domElement.toDataURL("image/png");
    if (transparent) {
      st.scene.background = prevBg;
      st.renderer.setClearAlpha(1);
    }
    const a = document.createElement("a");
    a.href = dataUrl;
    a.download = transparent ? "forma_capture_alpha.png" : "forma_capture.png";
    a.click();
    onNotify(
      transparent
        ? lang === "en"
          ? "Captured transparent PNG"
          : "Da chup PNG nen trong suot"
        : lang === "en"
        ? "Captured Look-Dev PNG"
        : "Da chup PNG Look-Dev"
    );
  };

  const toggleNode = (name: string) => {
    setHiddenNodes((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  };

  const size = [
    stats.bbox_max[0] - stats.bbox_min[0],
    stats.bbox_max[1] - stats.bbox_min[1],
    stats.bbox_max[2] - stats.bbox_min[2],
  ];

  return (
    <div style={{ display: "flex", flexDirection: "column", width: "100%", height: "100%" }}>
      {/* UE5 Viewport Top Toolbar */}
      <div className="ue-bar">
        <div className="ue-group">
          {(["lit", "unlit", "wireframe", "normals", "uv"] as UeViewMode[]).map((vm) => (
            <button
              key={vm}
              className={`ue-pill ${viewMode === vm ? "on" : ""}`}
              onClick={() => setViewMode(vm)}
            >
              {vm.toUpperCase()}
            </button>
          ))}
        </div>
        <div className="ue-group">
          {(["studio", "mist", "golden", "night"] as UeMood[]).map((m) => (
            <button
              key={m}
              className={`ue-pill ${mood === m ? "on" : ""}`}
              onClick={() => setMood(m)}
            >
              {m === "studio" ? "Studio" : m === "mist" ? "Overcast" : m === "golden" ? "Golden" : "Night"}
            </button>
          ))}
        </div>
        <div className="ue-group">
          <button className={`ue-pill ${gtaoOn ? "on" : ""}`} onClick={() => setGtaoOn(!gtaoOn)}>GTAO</button>
          <button className={`ue-pill ${bloomOn ? "on" : ""}`} onClick={() => setBloomOn(!bloomOn)}>Bloom</button>
          <button className={`ue-pill ${spinOn ? "on" : ""}`} onClick={() => setSpinOn(!spinOn)}>Spin</button>
          <button className="ue-pill" onClick={() => capturePng(false)}>PNG</button>
          <button className="ue-pill" onClick={() => capturePng(true)}>PNG Alpha</button>
        </div>
      </div>

      {/* Main UE5 Viewport + Outliner/Details Dock */}
      <div className="workspace">
        <div ref={mountRef} className="viewport-area" />
        <div className="side-panel">
          <div className="panel-sec">
            <h4>Outliner ({stats.parts.length} meshes)</h4>
            <div className="outliner-list">
              {stats.parts.map((p) => {
                const hid = hiddenNodes.has(p.name);
                return (
                  <div
                    key={p.name}
                    className={`outliner-item ${hid ? "hidden-node" : ""}`}
                    onClick={() => toggleNode(p.name)}
                    title={lang === "en" ? "Click to show / hide mesh" : "Click de an / hien mesh"}
                  >
                    <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{p.name}</span>
                    <span>{hid ? (lang === "en" ? "HIDE" : "AN") : (lang === "en" ? "SHOW" : "HIEN")}</span>
                  </div>
                );
              })}
            </div>
          </div>

          <div className="panel-sec">
            <h4>Details &amp; Asset Stats</h4>
            <div className="stat-grid">
              <span className="stat-k">Triangles</span>
              <span className="stat-v">{stats.total_triangles.toLocaleString()}</span>
              <span className="stat-k">Vertices</span>
              <span className="stat-v">{stats.total_vertices.toLocaleString()}</span>
              <span className="stat-k">Meshes</span>
              <span className="stat-v">{stats.mesh_count}</span>
              <span className="stat-k">Materials</span>
              <span className="stat-v">{stats.material_names.length}</span>
              <span className="stat-k">Bounds</span>
              <span className="stat-v">
                {size[0].toFixed(1)} × {size[1].toFixed(1)} × {size[2].toFixed(1)}
              </span>
            </div>
          </div>

          <div className="panel-sec">
            <h4>glTF 2.0 Extensions</h4>
            <div style={{ fontSize: 11, color: "#94a3b8", lineHeight: 1.5 }}>
              {stats.extensions_used.length > 0
                ? stats.extensions_used.join(", ")
                : lang === "en"
                ? "None (Standard PBR)"
                : "Khong co extension (Standard PBR)"}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
