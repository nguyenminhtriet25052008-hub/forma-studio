import React, { useCallback, useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { TransformControls } from "three/examples/jsm/controls/TransformControls.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { GLTFExporter } from "three/examples/jsm/exporters/GLTFExporter.js";
import { RGBELoader } from "three/examples/jsm/loaders/RGBELoader.js";
import { EffectComposer } from "three/examples/jsm/postprocessing/EffectComposer.js";
import { RenderPass } from "three/examples/jsm/postprocessing/RenderPass.js";
import { GTAOPass } from "three/examples/jsm/postprocessing/GTAOPass.js";
import { UnrealBloomPass } from "three/examples/jsm/postprocessing/UnrealBloomPass.js";
import { OutputPass } from "three/examples/jsm/postprocessing/OutputPass.js";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { FormaStamp, GlbAssetStats, HdriEntry, LoadedAssetResponse } from "../types";

export type UeViewMode = "lit" | "unlit" | "wireframe" | "normals" | "uv";
export type UeMood = "studio" | "mist" | "golden" | "night";
export type GameSubView = "inspect" | "assemble";
export type GizmoMode = "translate" | "rotate" | "scale";

interface AssemblyItemMeta {
  id: string;
  name: string;
  sourcePath: string;
  triangles: number;
  vertices: number;
  meshes: number;
  visible: boolean;
}

interface TransformFields {
  pos: [number, number, number];
  rotDeg: [number, number, number];
  scale: [number, number, number];
}

interface CombinedStats {
  triangles: number;
  vertices: number;
  meshes: number;
  size: [number, number, number];
}

interface Props {
  glbBase64: string;
  stats: GlbAssetStats;
  hdris: HdriEntry[];
  lang: "en" | "vi";
  subView: GameSubView;
  defaultTitle?: string;
  onChangeSubView: (v: GameSubView) => void;
  onRegisterDropHandler?: (fn: ((paths: string[]) => void) | null) => void;
  onNotify: (msg: string) => void;
}

function b64ToBuf(b64: string): ArrayBuffer {
  const s = atob(b64);
  const u = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
  return u.buffer;
}

function bufToBase64(buf: ArrayBuffer): string {
  const bytes = new Uint8Array(buf);
  const chunk = 0x8000;
  let binary = "";
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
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

function stripExt(name: string): string {
  return name.replace(/\.(glb|forma|stl|obj)$/i, "") || "Asset";
}

function countObjectStats(obj: THREE.Object3D): { triangles: number; vertices: number; meshes: number } {
  let triangles = 0;
  let vertices = 0;
  let meshes = 0;
  obj.traverse((o) => {
    if ((o as THREE.Mesh).isMesh) {
      meshes++;
      const g = (o as THREE.Mesh).geometry;
      const pos = g.getAttribute("position");
      if (pos) vertices += pos.count;
      if (g.index) triangles += Math.floor(g.index.count / 3);
      else if (pos) triangles += Math.floor(pos.count / 3);
    }
  });
  return { triangles, vertices, meshes };
}

function disposeObject3D(obj: THREE.Object3D, origMats: Map<string, THREE.Material | THREE.Material[]>) {
  obj.traverse((o) => {
    if ((o as THREE.Mesh).isMesh) {
      const m = o as THREE.Mesh;
      const orig = origMats.get(m.uuid);
      origMats.delete(m.uuid);
      if (m.geometry) m.geometry.dispose();
      const disposeMat = (mat: THREE.Material) => {
        for (const val of Object.values(mat)) {
          if (val && typeof val === "object" && (val as THREE.Texture).isTexture) {
            (val as THREE.Texture).dispose();
          }
        }
        mat.dispose();
      };
      if (orig) {
        (Array.isArray(orig) ? orig : [orig]).forEach(disposeMat);
      }
      if (m.material && m.material !== orig) {
        (Array.isArray(m.material) ? m.material : [m.material]).forEach((x) => x.dispose());
      }
    }
  });
}

function readTransform(obj: THREE.Object3D): TransformFields {
  const radToDeg = 180 / Math.PI;
  return {
    pos: [+obj.position.x.toFixed(4), +obj.position.y.toFixed(4), +obj.position.z.toFixed(4)],
    rotDeg: [
      +(obj.rotation.x * radToDeg).toFixed(1),
      +(obj.rotation.y * radToDeg).toFixed(1),
      +(obj.rotation.z * radToDeg).toFixed(1),
    ],
    scale: [+obj.scale.x.toFixed(4), +obj.scale.y.toFixed(4), +obj.scale.z.toFixed(4)],
  };
}

let NEXT_ITEM_SEQ = 1;

export const GameViewportUE5: React.FC<Props> = ({
  glbBase64,
  stats,
  hdris,
  lang,
  subView,
  defaultTitle,
  onChangeSubView,
  onRegisterDropHandler,
  onNotify,
}) => {
  const en = lang === "en";
  const mountRef = useRef<HTMLDivElement>(null);

  const [viewMode, setViewMode] = useState<UeViewMode>("lit");
  const [mood, setMood] = useState<UeMood>("studio");
  const [gtaoOn, setGtaoOn] = useState(true);
  const [bloomOn, setBloomOn] = useState(false);
  const [spinOn, setSpinOn] = useState(false);
  const [hiddenNodes, setHiddenNodes] = useState<Set<string>>(new Set());

  // Assemble mode state
  const [items, setItems] = useState<AssemblyItemMeta[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [gizmoMode, setGizmoMode] = useState<GizmoMode>("translate");
  const [gizmoSpace, setGizmoSpace] = useState<"world" | "local">("world");
  const [snapOn, setSnapOn] = useState(false);
  const [uniformScale, setUniformScale] = useState(true);
  const [exportBusy, setExportBusy] = useState(false);
  const [selTransform, setSelTransform] = useState<TransformFields>({
    pos: [0, 0, 0],
    rotDeg: [0, 0, 0],
    scale: [1, 1, 1],
  });
  const [combinedStats, setCombinedStats] = useState<CombinedStats>({
    triangles: stats.total_triangles,
    vertices: stats.total_vertices,
    meshes: stats.mesh_count,
    size: [
      stats.bbox_max[0] - stats.bbox_min[0],
      stats.bbox_max[1] - stats.bbox_min[1],
      stats.bbox_max[2] - stats.bbox_min[2],
    ],
  });

  const subViewRef = useRef<GameSubView>(subView);
  subViewRef.current = subView;
  const viewModeRef = useRef<UeViewMode>(viewMode);
  viewModeRef.current = viewMode;
  const selectedIdRef = useRef<string | null>(selectedId);
  selectedIdRef.current = selectedId;

  const ref = useRef<{
    renderer?: THREE.WebGLRenderer;
    scene?: THREE.Scene;
    camera?: THREE.PerspectiveCamera;
    controls?: OrbitControls;
    tc?: TransformControls;
    tcHelper?: THREE.Object3D;
    boxHelper?: THREE.BoxHelper;
    grid?: THREE.GridHelper;
    composer?: EffectComposer;
    gtao?: GTAOPass;
    bloom?: UnrealBloomPass;
    assemblyRoot?: THREE.Group;
    itemObjects: Map<string, THREE.Group>;
    keyLight?: THREE.DirectionalLight;
    hemiLight?: THREE.HemisphereLight;
    origMats: Map<string, THREE.Material | THREE.Material[]>;
    tempMats: THREE.Material[];
    uvTex?: THREE.CanvasTexture;
    pmrem?: THREE.PMREMGenerator;
    sceneGroundY: number;
  }>({
    itemObjects: new Map(),
    origMats: new Map(),
    tempMats: [],
    sceneGroundY: 0,
  });

  const recomputeCombinedStats = useCallback(() => {
    const st = ref.current;
    if (!st.assemblyRoot) return;
    const c = countObjectStats(st.assemblyRoot);
    const box = new THREE.Box3();
    if (st.assemblyRoot.children.length > 0) {
      box.setFromObject(st.assemblyRoot);
    }
    const sz: [number, number, number] = box.isEmpty()
      ? [0, 0, 0]
      : [box.max.x - box.min.x, box.max.y - box.min.y, box.max.z - box.min.z];
    setCombinedStats({ triangles: c.triangles, vertices: c.vertices, meshes: c.meshes, size: sz });
  }, []);

  const applyViewModeToScene = useCallback((mode: UeViewMode, hiddenInspectNodes: Set<string>) => {
    const st = ref.current;
    if (!st.assemblyRoot) return;

    // Dispose prior temporary override materials before creating fresh ones
    st.tempMats.forEach((m) => m.dispose());
    st.tempMats = [];

    const normalMat = mode === "normals" ? new THREE.MeshNormalMaterial() : null;
    const uvMat = mode === "uv" ? new THREE.MeshBasicMaterial({ map: st.uvTex }) : null;
    if (normalMat) st.tempMats.push(normalMat);
    if (uvMat) st.tempMats.push(uvMat);

    st.assemblyRoot.traverse((o) => {
      if (subViewRef.current === "inspect" && o.name && !st.itemObjects.has(o.userData?.formaItemId)) {
        o.visible = !hiddenInspectNodes.has(o.name);
      }
      if ((o as THREE.Mesh).isMesh) {
        const m = o as THREE.Mesh;
        const orig = st.origMats.get(m.uuid);
        if (mode === "lit" && orig) {
          m.material = orig;
          (Array.isArray(orig) ? orig : [orig]).forEach((x) => {
            if ("wireframe" in x) (x as THREE.MeshStandardMaterial).wireframe = false;
          });
        } else if (mode === "wireframe" && orig) {
          m.material = orig;
          (Array.isArray(orig) ? orig : [orig]).forEach((x) => {
            if ("wireframe" in x) (x as THREE.MeshStandardMaterial).wireframe = true;
          });
        } else if (mode === "normals" && normalMat) {
          m.material = normalMat;
        } else if (mode === "uv" && uvMat) {
          m.material = uvMat;
        } else if (mode === "unlit" && orig) {
          const base = (Array.isArray(orig) ? orig[0] : orig) as THREE.MeshStandardMaterial;
          const unlit = new THREE.MeshBasicMaterial({
            color: base.color ? base.color.clone() : new THREE.Color(0xcccccc),
            map: base.map || null,
          });
          st.tempMats.push(unlit);
          m.material = unlit;
        }
      }
    });
  }, []);

  const frameObject = useCallback((targetObj?: THREE.Object3D | null) => {
    const st = ref.current;
    if (!st.camera || !st.controls || !st.assemblyRoot) return;
    const tgt = targetObj || st.assemblyRoot;
    const box = new THREE.Box3().setFromObject(tgt);
    if (box.isEmpty()) return;
    const sp = box.getBoundingSphere(new THREE.Sphere());
    const r = Math.max(0.08, sp.radius);
    st.camera.far = Math.max(200, r * 25);
    st.camera.near = Math.max(0.002, r * 0.005);
    st.camera.updateProjectionMatrix();
    st.camera.position.set(sp.center.x + r * 1.85, sp.center.y + r * 0.85, sp.center.z + r * 2.0);
    st.controls.target.copy(sp.center);
    st.controls.update();
    if (st.grid && (!targetObj || targetObj === st.assemblyRoot)) {
      st.grid.position.set(sp.center.x, st.sceneGroundY, sp.center.z);
      st.grid.scale.setScalar(Math.max(0.2, r * 1.4));
    }
  }, []);

  const syncSelectionVisuals = useCallback((selId: string | null, isAssemble: boolean) => {
    const st = ref.current;
    if (!st.tc || !st.tcHelper || !st.boxHelper) return;
    const obj = isAssemble && selId ? st.itemObjects.get(selId) : undefined;
    if (obj) {
      st.tc.attach(obj);
      st.tcHelper.visible = true;
      st.boxHelper.setFromObject(obj);
      st.boxHelper.visible = true;
      setSelTransform(readTransform(obj));
    } else {
      st.tc.detach();
      st.tcHelper.visible = false;
      st.boxHelper.visible = false;
    }
  }, []);

  const addParsedGltfAsItem = useCallback(
    (
      gltfScene: THREE.Group,
      displayName: string,
      sourcePath: string,
      isInitialSingleModel: boolean
    ): AssemblyItemMeta => {
      const st = ref.current;
      const wrapper = new THREE.Group();
      const id = `item_${NEXT_ITEM_SEQ++}`;

      // Deduplicate display name cleanly
      const existingNames = new Set(Array.from(st.itemObjects.values()).map((g) => g.name));
      let uniqueName = displayName;
      let suffix = 2;
      while (existingNames.has(uniqueName)) {
        uniqueName = `${displayName}_${suffix++}`;
      }
      wrapper.name = uniqueName;
      wrapper.userData.formaItemId = id;

      gltfScene.traverse((o) => {
        if ((o as THREE.Mesh).isMesh) {
          const m = o as THREE.Mesh;
          m.castShadow = true;
          m.receiveShadow = true;
          st.origMats.set(m.uuid, m.material);
        }
      });
      wrapper.add(gltfScene);

      const wasEmpty = st.assemblyRoot!.children.length === 0;
      const prevBox = !wasEmpty ? new THREE.Box3().setFromObject(st.assemblyRoot!) : null;
      const newBox = new THREE.Box3().setFromObject(wrapper);

      if (!isInitialSingleModel && !newBox.isEmpty()) {
        if (wasEmpty) {
          // Center on XZ and place flush on ground Y = 0
          const cx = 0.5 * (newBox.min.x + newBox.max.x);
          const cz = 0.5 * (newBox.min.z + newBox.max.z);
          wrapper.position.set(-cx, st.sceneGroundY - newBox.min.y, -cz);
        } else if (prevBox && !prevBox.isEmpty()) {
          // Place neatly beside existing assembly along +X, flush on sceneGroundY
          const sizeX = newBox.max.x - newBox.min.x;
          const prevSizeX = prevBox.max.x - prevBox.min.x;
          const gap = Math.max(0.015, Math.min(sizeX, prevSizeX) * 0.25);
          const prevCz = 0.5 * (prevBox.min.z + prevBox.max.z);
          const newCz = 0.5 * (newBox.min.z + newBox.max.z);
          wrapper.position.set(
            prevBox.max.x + gap - newBox.min.x,
            st.sceneGroundY - newBox.min.y,
            prevCz - newCz
          );
        }
      } else if (isInitialSingleModel && !newBox.isEmpty()) {
        st.sceneGroundY = newBox.min.y;
      }

      st.assemblyRoot!.add(wrapper);
      st.itemObjects.set(id, wrapper);

      // Update grid & camera if needed
      const allBox = new THREE.Box3().setFromObject(st.assemblyRoot!);
      if (!allBox.isEmpty() && st.grid && st.camera) {
        const sp = allBox.getBoundingSphere(new THREE.Sphere());
        const r = Math.max(0.15, sp.radius);
        st.grid.position.set(sp.center.x, st.sceneGroundY, sp.center.z);
        st.grid.scale.setScalar(Math.max(0.2, r * 1.4));
        st.camera.far = Math.max(200, r * 25);
        st.camera.updateProjectionMatrix();
        if (wasEmpty) {
          frameObject(st.assemblyRoot);
        }
      }

      const c = countObjectStats(wrapper);
      const meta: AssemblyItemMeta = {
        id,
        name: uniqueName,
        sourcePath,
        triangles: c.triangles,
        vertices: c.vertices,
        meshes: c.meshes,
        visible: true,
      };
      return meta;
    },
    [frameObject]
  );

  const appendAssetPaths = useCallback(
    async (paths: string[]) => {
      const st = ref.current;
      if (!st.assemblyRoot) return;
      const supported = paths.filter((p) => /\.(glb|forma|stl|obj)$/i.test(p));
      if (supported.length === 0) return;

      const loader = new GLTFLoader();
      const addedMetas: AssemblyItemMeta[] = [];

      for (const p of supported) {
        try {
          const res = await invoke<LoadedAssetResponse>("load_asset_glb", { path: p });
          const gltf = await new Promise<any>((resolve, reject) => {
            loader.parse(b64ToBuf(res.glb_base64), "", resolve, reject);
          });
          const meta = addParsedGltfAsItem(gltf.scene, stripExt(res.file_name), res.file_path, false);
          addedMetas.push(meta);
        } catch (err) {
          onNotify(`${en ? "Failed to add" : "Khong them duoc"} ${p}: ${String(err)}`);
        }
      }

      if (addedMetas.length > 0) {
        setItems((prev) => [...prev, ...addedMetas]);
        const lastId = addedMetas[addedMetas.length - 1].id;
        setSelectedId(lastId);
        applyViewModeToScene(viewModeRef.current, hiddenNodes);
        recomputeCombinedStats();
        onNotify(
          en
            ? `Added ${addedMetas.length} model(s) to Game Assembly`
            : `Da them ${addedMetas.length} model vao canh ghep Game`
        );
      }
    },
    [addParsedGltfAsItem, applyViewModeToScene, en, hiddenNodes, onNotify, recomputeCombinedStats]
  );

  // Register drag-and-drop append handler only while Assemble Mode is active
  useEffect(() => {
    if (!onRegisterDropHandler) return;
    if (subView === "assemble") {
      onRegisterDropHandler((paths) => {
        void appendAssetPaths(paths);
      });
    } else {
      onRegisterDropHandler(null);
    }
    return () => {
      onRegisterDropHandler(null);
    };
  }, [subView, appendAssetPaths, onRegisterDropHandler]);

  // Main Three.js scene lifecycle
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
    const camera = new THREE.PerspectiveCamera(40, el.clientWidth / Math.max(1, el.clientHeight), 0.005, 200);
    camera.position.set(1.2, 0.75, 1.4);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.target.set(0, 0.15, 0);
    controls.update();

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

    const assemblyRoot = new THREE.Group();
    assemblyRoot.name = "FormaGameAssembly";
    scene.add(assemblyRoot);

    // TransformControls (Three.js r170: add tc.getHelper() to scene, outside assemblyRoot)
    const tc = new TransformControls(camera, renderer.domElement);
    const tcHelper = tc.getHelper();
    tcHelper.visible = false;
    scene.add(tcHelper);

    const boxHelper = new THREE.BoxHelper(new THREE.Object3D(), 0x60a5fa);
    boxHelper.visible = false;
    scene.add(boxHelper);

    tc.addEventListener("dragging-changed", (ev: any) => {
      controls.enabled = !ev.value;
    });
    tc.addEventListener("objectChange", () => {
      const sel = selectedIdRef.current ? ref.current.itemObjects.get(selectedIdRef.current) : undefined;
      if (sel) {
        boxHelper.setFromObject(sel);
        setSelTransform(readTransform(sel));
      }
    });
    tc.addEventListener("mouseUp", () => {
      recomputeCombinedStats();
    });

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
    st.tc = tc;
    st.tcHelper = tcHelper;
    st.boxHelper = boxHelper;
    st.grid = grid;
    st.composer = composer;
    st.gtao = gtao;
    st.bloom = bloom;
    st.assemblyRoot = assemblyRoot;
    st.itemObjects.clear();
    st.keyLight = key;
    st.hemiLight = hemi;
    st.origMats.clear();
    st.tempMats = [];
    st.uvTex = makeUvCheckerTexture();
    st.pmrem = new THREE.PMREMGenerator(renderer);
    st.sceneGroundY = 0;

    setItems([]);
    setSelectedId(null);

    const bindSnapshotGlobals = () => {
      const box = new THREE.Box3().setFromObject(assemblyRoot);
      const sp = box.isEmpty() ? new THREE.Sphere(new THREE.Vector3(), 0.5) : box.getBoundingSphere(new THREE.Sphere());
      const r = Math.max(0.15, sp.radius);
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
    };

    if (glbBase64) {
      new GLTFLoader().parse(b64ToBuf(glbBase64), "", (gltf) => {
        const initName = stripExt(defaultTitle || "Base_Model");
        const meta = addParsedGltfAsItem(gltf.scene, initName, "", true);
        setItems([meta]);
        frameObject(assemblyRoot);
        recomputeCombinedStats();
        bindSnapshotGlobals();
      });
    } else {
      bindSnapshotGlobals();
    }

    // Viewport click-to-select raycaster in Assemble Mode
    const raycaster = new THREE.Raycaster();
    const ptrDown = { x: 0, y: 0, active: false };
    const onPointerDown = (e: PointerEvent) => {
      if (e.button !== 0 || subViewRef.current !== "assemble") return;
      ptrDown.x = e.clientX;
      ptrDown.y = e.clientY;
      ptrDown.active = true;
    };
    const onPointerUp = (e: PointerEvent) => {
      if (!ptrDown.active || e.button !== 0 || subViewRef.current !== "assemble") return;
      ptrDown.active = false;
      if (tc.dragging) return;
      if (Math.hypot(e.clientX - ptrDown.x, e.clientY - ptrDown.y) >= 5) return;

      const rect = renderer.domElement.getBoundingClientRect();
      const ndc = new THREE.Vector2(
        ((e.clientX - rect.left) / rect.width) * 2 - 1,
        -((e.clientY - rect.top) / rect.height) * 2 + 1
      );
      raycaster.setFromCamera(ndc, camera);
      const hits = raycaster.intersectObjects(assemblyRoot.children, true).filter((h) => {
        let cur: THREE.Object3D | null = h.object;
        while (cur) {
          if (!cur.visible) return false;
          cur = cur.parent;
        }
        return true;
      });
      if (hits.length === 0) {
        setSelectedId(null);
        return;
      }
      let cur: THREE.Object3D | null = hits[0].object;
      while (cur && cur.parent !== assemblyRoot) {
        cur = cur.parent;
      }
      const hitId = cur?.userData?.formaItemId as string | undefined;
      setSelectedId(hitId || null);
    };
    renderer.domElement.addEventListener("pointerdown", onPointerDown);
    renderer.domElement.addEventListener("pointerup", onPointerUp);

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
      renderer.domElement.removeEventListener("pointerdown", onPointerDown);
      renderer.domElement.removeEventListener("pointerup", onPointerUp);
      tc.detach();
      tc.dispose();
      boxHelper.dispose();
      st.tempMats.forEach((m) => m.dispose());
      st.tempMats = [];
      for (const obj of st.itemObjects.values()) {
        disposeObject3D(obj, st.origMats);
      }
      st.itemObjects.clear();
      st.uvTex?.dispose();
      st.pmrem?.dispose();
      controls.dispose();
      renderer.dispose();
    };
  }, [glbBase64]);

  // Sync TransformControls mode, space, snap & selection visibility
  useEffect(() => {
    const st = ref.current;
    if (st.tc) {
      st.tc.setMode(gizmoMode);
      st.tc.setSpace(gizmoSpace);
      st.tc.setTranslationSnap(snapOn ? 0.01 : null);
      st.tc.setRotationSnap(snapOn ? THREE.MathUtils.degToRad(15) : null);
      st.tc.setScaleSnap(snapOn ? 0.1 : null);
    }
    syncSelectionVisuals(selectedId, subView === "assemble");
  }, [gizmoMode, gizmoSpace, snapOn, selectedId, subView, syncSelectionVisuals]);

  // Apply UE5 View Mode, Lighting Mood, GTAO, Bloom, Spin & Inspect Outliner visibility
  useEffect(() => {
    const st = ref.current;
    if (st.gtao) st.gtao.enabled = gtaoOn;
    if (st.bloom) st.bloom.enabled = bloomOn;
    if (st.controls) {
      st.controls.autoRotate = spinOn && subView === "inspect";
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

    applyViewModeToScene(viewMode, hiddenNodes);
  }, [viewMode, mood, gtaoOn, bloomOn, spinOn, hiddenNodes, subView, applyViewModeToScene]);

  // Assembly item actions
  const groundSelected = useCallback(() => {
    const st = ref.current;
    const obj = selectedIdRef.current ? st.itemObjects.get(selectedIdRef.current) : undefined;
    if (!obj) return;
    obj.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(obj);
    if (box.isEmpty()) return;
    obj.position.y += st.sceneGroundY - box.min.y;
    obj.updateMatrixWorld(true);
    st.boxHelper?.setFromObject(obj);
    setSelTransform(readTransform(obj));
    recomputeCombinedStats();
  }, [recomputeCombinedStats]);

  const centerSelectedXZ = useCallback(() => {
    const st = ref.current;
    const obj = selectedIdRef.current ? st.itemObjects.get(selectedIdRef.current) : undefined;
    if (!obj) return;
    obj.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(obj);
    if (box.isEmpty()) return;
    const cx = 0.5 * (box.min.x + box.max.x);
    const cz = 0.5 * (box.min.z + box.max.z);
    obj.position.x -= cx;
    obj.position.z -= cz;
    obj.updateMatrixWorld(true);
    st.boxHelper?.setFromObject(obj);
    setSelTransform(readTransform(obj));
    recomputeCombinedStats();
  }, [recomputeCombinedStats]);

  const resetSelectedTransform = useCallback(() => {
    const st = ref.current;
    const obj = selectedIdRef.current ? st.itemObjects.get(selectedIdRef.current) : undefined;
    if (!obj) return;
    obj.position.set(0, 0, 0);
    obj.rotation.set(0, 0, 0);
    obj.scale.set(1, 1, 1);
    obj.updateMatrixWorld(true);
    st.boxHelper?.setFromObject(obj);
    setSelTransform(readTransform(obj));
    recomputeCombinedStats();
  }, [recomputeCombinedStats]);

  const deleteItem = useCallback(
    (id: string) => {
      const st = ref.current;
      const obj = st.itemObjects.get(id);
      if (!obj || !st.assemblyRoot) return;
      if (selectedIdRef.current === id) {
        st.tc?.detach();
        if (st.tcHelper) st.tcHelper.visible = false;
        if (st.boxHelper) st.boxHelper.visible = false;
        setSelectedId(null);
      }
      st.assemblyRoot.remove(obj);
      st.itemObjects.delete(id);
      disposeObject3D(obj, st.origMats);
      setItems((prev) => prev.filter((it) => it.id !== id));
      recomputeCombinedStats();
    },
    [recomputeCombinedStats]
  );

  const duplicateItem = useCallback(
    (id: string) => {
      const st = ref.current;
      const src = st.itemObjects.get(id);
      const srcMeta = items.find((it) => it.id === id);
      if (!src || !srcMeta || !st.assemblyRoot) return;

      // Clone hierarchy with independent geometries & original PBR materials so deletion stays 100% safe
      const cloneGroup = src.clone(true);
      const srcMeshes: THREE.Mesh[] = [];
      src.traverse((o) => {
        if ((o as THREE.Mesh).isMesh) srcMeshes.push(o as THREE.Mesh);
      });
      let mIdx = 0;
      cloneGroup.traverse((o) => {
        if ((o as THREE.Mesh).isMesh) {
          const m = o as THREE.Mesh;
          const srcM = srcMeshes[mIdx++];
          const origSrcMat = srcM ? st.origMats.get(srcM.uuid) || srcM.material : m.material;
          m.geometry = m.geometry.clone();
          const clonedOrig = Array.isArray(origSrcMat)
            ? origSrcMat.map((x) => x.clone())
            : origSrcMat.clone();
          m.material = clonedOrig;
          m.castShadow = true;
          m.receiveShadow = true;
          st.origMats.set(m.uuid, clonedOrig);
        }
      });

      const newId = `item_${NEXT_ITEM_SEQ++}`;
      const existingNames = new Set(Array.from(st.itemObjects.values()).map((g) => g.name));
      const baseName = srcMeta.name.replace(/_copy\d*$/, "");
      let uniqueName = `${baseName}_copy`;
      let suffix = 2;
      while (existingNames.has(uniqueName)) {
        uniqueName = `${baseName}_copy${suffix++}`;
      }
      cloneGroup.name = uniqueName;
      cloneGroup.userData.formaItemId = newId;

      const box = new THREE.Box3().setFromObject(src);
      const dx = box.isEmpty() ? 0.05 : Math.max(0.02, (box.max.x - box.min.x) * 0.35);
      cloneGroup.position.x += dx;

      st.assemblyRoot.add(cloneGroup);
      st.itemObjects.set(newId, cloneGroup);
      const c = countObjectStats(cloneGroup);
      const newMeta: AssemblyItemMeta = {
        id: newId,
        name: uniqueName,
        sourcePath: srcMeta.sourcePath,
        triangles: c.triangles,
        vertices: c.vertices,
        meshes: c.meshes,
        visible: true,
      };
      setItems((prev) => [...prev, newMeta]);
      setSelectedId(newId);
      applyViewModeToScene(viewModeRef.current, hiddenNodes);
      recomputeCombinedStats();
    },
    [applyViewModeToScene, hiddenNodes, items, recomputeCombinedStats]
  );

  // Keyboard shortcuts in Assemble Mode (strictly ignored when typing inside inputs)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (subViewRef.current !== "assemble") return;
      const tag = (document.activeElement?.tagName || "").toLowerCase();
      if (tag === "input" || tag === "textarea" || tag === "select") return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;

      const k = e.key.toLowerCase();
      if (k === "w") setGizmoMode("translate");
      else if (k === "e") setGizmoMode("rotate");
      else if (k === "r") setGizmoMode("scale");
      else if (k === "q") setGizmoSpace((s) => (s === "world" ? "local" : "world"));
      else if (k === "g") groundSelected();
      else if (k === "f") {
        const sel = selectedIdRef.current ? ref.current.itemObjects.get(selectedIdRef.current) : null;
        frameObject(sel || ref.current.assemblyRoot);
      } else if (e.key === "Delete" && selectedIdRef.current) {
        deleteItem(selectedIdRef.current);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [deleteItem, frameObject, groundSelected]);

  const handleAddModelsDialog = async () => {
    const selected = await open({
      multiple: true,
      filters: [{ name: "3D Models / Forma", extensions: ["glb", "forma", "stl", "obj"] }],
    });
    if (!selected) return;
    const list = Array.isArray(selected) ? selected : [selected];
    await appendAssetPaths(list);
  };

  const toggleItemVisible = (id: string) => {
    const obj = ref.current.itemObjects.get(id);
    if (!obj) return;
    const nextVis = !obj.visible;
    obj.visible = nextVis;
    setItems((prev) => prev.map((it) => (it.id === id ? { ...it, visible: nextVis } : it)));
    if (!nextVis && selectedIdRef.current === id) {
      setSelectedId(null);
    }
  };

  const renameSelected = (nextName: string) => {
    if (!selectedId) return;
    const obj = ref.current.itemObjects.get(selectedId);
    if (obj) obj.name = nextName;
    setItems((prev) => prev.map((it) => (it.id === selectedId ? { ...it, name: nextName } : it)));
  };

  const applyNumericTransform = (kind: "pos" | "rotDeg" | "scale", axis: 0 | 1 | 2, rawVal: string) => {
    const num = parseFloat(rawVal);
    if (!Number.isFinite(num) || !selectedId) return;
    const st = ref.current;
    const obj = st.itemObjects.get(selectedId);
    if (!obj) return;

    if (kind === "pos") {
      if (axis === 0) obj.position.x = num;
      else if (axis === 1) obj.position.y = num;
      else obj.position.z = num;
    } else if (kind === "rotDeg") {
      const r = THREE.MathUtils.degToRad(num);
      if (axis === 0) obj.rotation.x = r;
      else if (axis === 1) obj.rotation.y = r;
      else obj.rotation.z = r;
    } else if (kind === "scale") {
      const clamped = Math.abs(num) < 1e-5 ? 1e-5 : num;
      if (uniformScale) {
        obj.scale.set(clamped, clamped, clamped);
      } else {
        if (axis === 0) obj.scale.x = clamped;
        else if (axis === 1) obj.scale.y = clamped;
        else obj.scale.z = clamped;
      }
    }
    obj.updateMatrixWorld(true);
    st.boxHelper?.setFromObject(obj);
    setSelTransform(readTransform(obj));
    recomputeCombinedStats();
  };

  const multiplySelectedScale = (factor: number) => {
    if (!selectedId) return;
    const st = ref.current;
    const obj = st.itemObjects.get(selectedId);
    if (!obj) return;
    obj.scale.multiplyScalar(factor);
    obj.updateMatrixWorld(true);
    st.boxHelper?.setFromObject(obj);
    setSelTransform(readTransform(obj));
    recomputeCombinedStats();
  };

  const exportMergedGlb = async () => {
    const st = ref.current;
    if (!st.assemblyRoot || st.assemblyRoot.children.length === 0) {
      onNotify(en ? "Add at least one model before exporting" : "Hay them it nhat 1 model truoc khi xuat");
      return;
    }
    const baseName = stripExt(defaultTitle || "assembled_game_model");
    const savePath = await save({
      defaultPath: `${baseName}_merged.glb`,
      filters: [{ name: "glTF Binary (.glb)", extensions: ["glb"] }],
    });
    if (!savePath) return;

    setExportBusy(true);
    const prevMode = viewModeRef.current;
    try {
      // Safety Standard #5: restore pure PBR materials before exporting
      if (prevMode !== "lit") {
        applyViewModeToScene("lit", new Set());
      }
      st.assemblyRoot.updateMatrixWorld(true);

      const exporter = new GLTFExporter();
      const exported = await exporter.parseAsync(st.assemblyRoot, {
        binary: true,
        onlyVisible: true,
      });
      if (!(exported instanceof ArrayBuffer)) {
        throw new Error("GLTFExporter did not return binary ArrayBuffer");
      }

      const glbBase64Out = bufToBase64(exported);
      const stemTitle = savePath
        .split(/[\\/]/)
        .pop()
        ?.replace(/\.glb$/i, "")
        .toUpperCase() || "GAME_ASSEMBLY";

      const stamp: FormaStamp = {
        schema: 1,
        track: "game",
        units: "m",
        title: stemTitle,
        drawing_no: "GM-ASM-01",
        material: "PBR Assembly",
        scale: "1:1",
        mass_kg: null,
        default_mood: mood,
        bom: [],
      };

      const saved = await invoke<string>("save_assembled_glb", {
        glbBase64: glbBase64Out,
        stamp,
        savePath,
      });
      onNotify(
        en
          ? `Exported merged Game GLB (${(exported.byteLength / 1048576).toFixed(2)} MB): ${saved}`
          : `Da xuat GLB ghep thanh cong (${(exported.byteLength / 1048576).toFixed(2)} MB): ${saved}`
      );
    } catch (err) {
      onNotify(`${en ? "Export error" : "Loi xuat GLB"}: ${String(err)}`);
    } finally {
      if (prevMode !== "lit") {
        applyViewModeToScene(prevMode, hiddenNodes);
      }
      setExportBusy(false);
    }
  };

  const capturePng = (transparent: boolean) => {
    const st = ref.current;
    if (!st.renderer || !st.scene || !st.camera) return;
    const prevBg = st.scene.background;
    const prevTcVis = st.tcHelper?.visible ?? false;
    const prevBoxVis = st.boxHelper?.visible ?? false;
    if (st.tcHelper) st.tcHelper.visible = false;
    if (st.boxHelper) st.boxHelper.visible = false;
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
    if (st.tcHelper) st.tcHelper.visible = prevTcVis;
    if (st.boxHelper) st.boxHelper.visible = prevBoxVis;
    const a = document.createElement("a");
    a.href = dataUrl;
    a.download = transparent ? "forma_capture_alpha.png" : "forma_capture.png";
    a.click();
    onNotify(
      transparent
        ? en
          ? "Captured transparent PNG"
          : "Da chup PNG nen trong suot"
        : en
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

  const selectedItemMeta = items.find((it) => it.id === selectedId) || null;
  const isAssemble = subView === "assemble";

  return (
    <div style={{ display: "flex", flexDirection: "column", width: "100%", height: "100%" }}>
      {/* UE5 Viewport Top Toolbar */}
      <div className="ue-bar" style={{ flexWrap: "wrap", rowGap: 4 }}>
        {/* Game Sub-Mode Switch: Inspect | Assemble */}
        <div className="ue-group">
          <button
            className={`ue-pill ${!isAssemble ? "on" : ""}`}
            onClick={() => onChangeSubView("inspect")}
            title={en ? "Look-Dev inspection mode" : "Che do soi PBR Look-Dev"}
          >
            {en ? "Inspect" : "Soi PBR"}
          </button>
          <button
            className={`ue-pill ${isAssemble ? "accent" : ""}`}
            onClick={() => onChangeSubView("assemble")}
            title={en ? "Drag & drop multiple models to assemble into 1 Game GLB" : "Keo-tha nhieu model de ghep thanh 1 model game"}
          >
            {en ? "Assemble" : "Ghep Model"}
          </button>
        </div>

        {/* Assemble Mode Controls */}
        {isAssemble && (
          <>
            <div className="ue-group">
              <button className="ue-pill accent" onClick={handleAddModelsDialog}>
                {en ? "+ Add Model" : "+ Them Model"}
              </button>
              <button
                className={`ue-pill ${gizmoMode === "translate" ? "on" : ""}`}
                onClick={() => setGizmoMode("translate")}
                title="Move (W)"
              >
                {en ? "Move (W)" : "Keo (W)"}
              </button>
              <button
                className={`ue-pill ${gizmoMode === "rotate" ? "on" : ""}`}
                onClick={() => setGizmoMode("rotate")}
                title="Rotate (E)"
              >
                {en ? "Rotate (E)" : "Xoay (E)"}
              </button>
              <button
                className={`ue-pill ${gizmoMode === "scale" ? "on" : ""}`}
                onClick={() => setGizmoMode("scale")}
                title="Scale (R)"
              >
                {en ? "Scale (R)" : "Ti le (R)"}
              </button>
              <button
                className={`ue-pill ${gizmoSpace === "local" ? "on" : ""}`}
                onClick={() => setGizmoSpace((s) => (s === "world" ? "local" : "world"))}
                title="Toggle World / Local Space (Q)"
              >
                {gizmoSpace === "world" ? "World (Q)" : "Local (Q)"}
              </button>
              <button
                className={`ue-pill ${snapOn ? "on" : ""}`}
                onClick={() => setSnapOn((s) => !s)}
                title={en ? "Snap 10 mm / 15 deg / 0.1 scale" : "Bat dinh 10 mm / 15 do / 0.1 ti le"}
              >
                Snap
              </button>
            </div>
            <div className="ue-group">
              <button
                className="ue-pill success"
                disabled={exportBusy || items.length === 0}
                onClick={exportMergedGlb}
                title={en ? "Export all visible assembled models as 1 PBR .glb" : "Xuat tat ca model dang hien thanh 1 file .glb PBR"}
              >
                {exportBusy
                  ? en
                    ? "Exporting..."
                    : "Dang xuat..."
                  : en
                  ? "Export Merged .glb"
                  : "Xuat .glb Gop"}
              </button>
            </div>
          </>
        )}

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
          <button className={`ue-pill ${gtaoOn ? "on" : ""}`} onClick={() => setGtaoOn(!gtaoOn)}>
            GTAO
          </button>
          <button className={`ue-pill ${bloomOn ? "on" : ""}`} onClick={() => setBloomOn(!bloomOn)}>
            Bloom
          </button>
          {!isAssemble && (
            <button className={`ue-pill ${spinOn ? "on" : ""}`} onClick={() => setSpinOn(!spinOn)}>
              Spin
            </button>
          )}
          <button className="ue-pill" onClick={() => capturePng(false)}>
            PNG
          </button>
          <button className="ue-pill" onClick={() => capturePng(true)}>
            PNG Alpha
          </button>
        </div>
      </div>

      {/* Main UE5 Viewport + Outliner/Details Dock */}
      <div className="workspace">
        <div style={{ position: "relative", flex: 1, minWidth: 0, height: "100%" }}>
          <div ref={mountRef} className="viewport-area" style={{ width: "100%", height: "100%" }} />
          {isAssemble && (
            <div className="assemble-viewport-hud">
              {en
                ? "ASSEMBLE MODE · Drop .glb/.forma/.stl/.obj to add · Click to select · W/E/R gizmo · G ground · F focus"
                : "CHE DO GHEP · Tha .glb/.forma/.stl/.obj de them · Click de chon · W/E/R gizmo · G cham dat · F lay net"}
            </div>
          )}
          {isAssemble && items.length === 0 && (
            <div className="assemble-empty-overlay">
              <div className="assemble-empty-card">
                <strong>{en ? "Game Assembly Stage Ready" : "San khau Ghep Model Game da san sang"}</strong>
                {en
                  ? "Drag & drop multiple .glb, .forma, .stl, or .obj files here, or click '+ Add Model' above to start assembling."
                  : "Keo-tha nhieu tep .glb, .forma, .stl hoac .obj vao day, hoac bam '+ Them Model' phia tren de bat dau ghep."}
              </div>
            </div>
          )}
        </div>

        <div className="side-panel">
          {isAssemble ? (
            <>
              <div className="panel-sec">
                <div className="panel-sec-hdr">
                  <h4>{en ? `Scene Objects (${items.length})` : `Model trong canh (${items.length})`}</h4>
                  <button
                    className="panel-mini-btn"
                    onClick={() => frameObject(ref.current.assemblyRoot)}
                    title={en ? "Frame entire assembly (F)" : "Can camera toan canh (F)"}
                  >
                    {en ? "Fit All" : "Can het"}
                  </button>
                </div>
                <div className="assemble-drop-banner">
                  {en
                    ? "Drag & drop files into window to append here"
                    : "Keo-tha file vao cua so de nap them vao canh nay"}
                </div>
                <div className="outliner-list">
                  {items.map((it) => {
                    const isSel = selectedId === it.id;
                    return (
                      <div
                        key={it.id}
                        className={`outliner-item ${isSel ? "selected" : ""} ${!it.visible ? "hidden-node" : ""}`}
                        onClick={() => setSelectedId(it.id)}
                      >
                        <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                          {it.name}
                        </span>
                        <div className="outliner-actions" onClick={(e) => e.stopPropagation()}>
                          <button
                            className="outliner-act-btn"
                            onClick={() => toggleItemVisible(it.id)}
                            title={en ? "Show / Hide" : "An / Hien"}
                          >
                            {it.visible ? (en ? "V" : "H") : "—"}
                          </button>
                          <button
                            className="outliner-act-btn"
                            onClick={() => duplicateItem(it.id)}
                            title={en ? "Duplicate" : "Nhan ban"}
                          >
                            +
                          </button>
                          <button
                            className="outliner-act-btn danger"
                            onClick={() => deleteItem(it.id)}
                            title={en ? "Delete" : "Xoa"}
                          >
                            ×
                          </button>
                        </div>
                      </div>
                    );
                  })}
                  {items.length === 0 && (
                    <div style={{ fontSize: 11, color: "#64748b", padding: "4px 2px" }}>
                      {en ? "No models yet." : "Chua co model nao."}
                    </div>
                  )}
                </div>
              </div>

              {selectedItemMeta && (
                <div className="panel-sec">
                  <div className="panel-sec-hdr">
                    <h4>{en ? "Selected Transform" : "Toa do & Bien doi"}</h4>
                    <button
                      className={`panel-mini-btn ${uniformScale ? "active" : ""}`}
                      onClick={() => setUniformScale((u) => !u)}
                      title={en ? "Lock uniform X/Y/Z scale" : "Khoa ti le dong deu X/Y/Z"}
                    >
                      {en ? "Uniform" : "Dong deu"}
                    </button>
                  </div>

                  <input
                    className="name-input"
                    value={selectedItemMeta.name}
                    onChange={(e) => renameSelected(e.target.value)}
                    placeholder={en ? "Object name" : "Ten doi tuong"}
                  />

                  <div className="transform-row">
                    <span className="transform-label">Pos</span>
                    {([0, 1, 2] as const).map((ax) => (
                      <input
                        key={`p${ax}`}
                        className="num-input"
                        type="number"
                        step={0.01}
                        value={selTransform.pos[ax]}
                        onChange={(e) => applyNumericTransform("pos", ax, e.target.value)}
                      />
                    ))}
                  </div>
                  <div className="transform-row">
                    <span className="transform-label">Rot°</span>
                    {([0, 1, 2] as const).map((ax) => (
                      <input
                        key={`r${ax}`}
                        className="num-input"
                        type="number"
                        step={5}
                        value={selTransform.rotDeg[ax]}
                        onChange={(e) => applyNumericTransform("rotDeg", ax, e.target.value)}
                      />
                    ))}
                  </div>
                  <div className="transform-row">
                    <span className="transform-label">Scale</span>
                    {([0, 1, 2] as const).map((ax) => (
                      <input
                        key={`s${ax}`}
                        className="num-input"
                        type="number"
                        step={0.1}
                        value={selTransform.scale[ax]}
                        onChange={(e) => applyNumericTransform("scale", ax, e.target.value)}
                      />
                    ))}
                  </div>

                  <div style={{ display: "flex", flexWrap: "wrap", gap: 4, marginTop: 6 }}>
                    <button className="panel-mini-btn" onClick={groundSelected}>
                      {en ? "Ground (G)" : "Cham dat (G)"}
                    </button>
                    <button className="panel-mini-btn" onClick={centerSelectedXZ}>
                      Center XZ
                    </button>
                    <button className="panel-mini-btn" onClick={resetSelectedTransform}>
                      Reset
                    </button>
                    <button className="panel-mini-btn" onClick={() => multiplySelectedScale(0.1)}>
                      ×0.1
                    </button>
                    <button className="panel-mini-btn" onClick={() => multiplySelectedScale(10)}>
                      ×10
                    </button>
                    <button
                      className="panel-mini-btn"
                      onClick={() => multiplySelectedScale(0.001)}
                      title={en ? "Convert mm scale to meters" : "Chuyen ti le mm sang met"}
                    >
                      ×0.001
                    </button>
                  </div>
                </div>
              )}

              <div className="panel-sec">
                <h4>{en ? "Combined Assembly Stats" : "Thong so mo hinh gop"}</h4>
                <div className="stat-grid">
                  <span className="stat-k">Objects</span>
                  <span className="stat-v">{items.length}</span>
                  <span className="stat-k">Triangles</span>
                  <span className="stat-v">{combinedStats.triangles.toLocaleString()}</span>
                  <span className="stat-k">Vertices</span>
                  <span className="stat-v">{combinedStats.vertices.toLocaleString()}</span>
                  <span className="stat-k">Meshes</span>
                  <span className="stat-v">{combinedStats.meshes}</span>
                  <span className="stat-k">Bounds (m)</span>
                  <span className="stat-v">
                    {combinedStats.size[0].toFixed(3)} × {combinedStats.size[1].toFixed(3)} ×{" "}
                    {combinedStats.size[2].toFixed(3)}
                  </span>
                </div>
              </div>
            </>
          ) : (
            <>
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
                        title={en ? "Click to show / hide mesh" : "Click de an / hien mesh"}
                      >
                        <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{p.name}</span>
                        <span>{hid ? (en ? "HIDE" : "AN") : en ? "SHOW" : "HIEN"}</span>
                      </div>
                    );
                  })}
                </div>
              </div>

              <div className="panel-sec">
                <h4>Details &amp; Asset Stats</h4>
                <div className="stat-grid">
                  <span className="stat-k">Triangles</span>
                  <span className="stat-v">{combinedStats.triangles.toLocaleString()}</span>
                  <span className="stat-k">Vertices</span>
                  <span className="stat-v">{combinedStats.vertices.toLocaleString()}</span>
                  <span className="stat-k">Meshes</span>
                  <span className="stat-v">{combinedStats.meshes}</span>
                  <span className="stat-k">Materials</span>
                  <span className="stat-v">{stats.material_names.length}</span>
                  <span className="stat-k">Bounds (m)</span>
                  <span className="stat-v">
                    {combinedStats.size[0].toFixed(3)} × {combinedStats.size[1].toFixed(3)} ×{" "}
                    {combinedStats.size[2].toFixed(3)}
                  </span>
                </div>
              </div>

              <div className="panel-sec">
                <h4>glTF 2.0 Extensions</h4>
                <div style={{ fontSize: 11, color: "#94a3b8", lineHeight: 1.5 }}>
                  {stats.extensions_used.length > 0
                    ? stats.extensions_used.join(", ")
                    : en
                    ? "None (Standard PBR)"
                    : "Khong co extension (Standard PBR)"}
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
