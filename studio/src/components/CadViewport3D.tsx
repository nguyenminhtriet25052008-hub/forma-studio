import React, { useEffect, useRef } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { SectionAxis } from "../types";

export type CadDisplayStyle = "shaded_edges" | "shaded" | "wireframe";
export type CadCameraPreset = "iso" | "front" | "back" | "top" | "left" | "right";

interface Props {
  glbBase64: string;
  displayStyle: CadDisplayStyle;
  lightBg: boolean;
  showGrid: boolean;
  cameraPreset: { preset: CadCameraPreset; seq: number };
  sectionEnabled: boolean;
  sectionAxis: SectionAxis;
  sectionRatio: number;
  hiddenParts: Set<string>;
  partNames?: string[];
  inspectMode?: boolean;
  hoveredPart?: string | null;
  inspectHint?: string;
  onCoords?: (xyz: [number, number, number]) => void;
  onHoverPart?: (name: string | null) => void;
  onTogglePart?: (name: string) => void;
}

function b64ToBuf(b64: string): ArrayBuffer {
  const s = atob(b64);
  const u = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
  return u.buffer;
}

export const CadViewport3D: React.FC<Props> = ({
  glbBase64,
  displayStyle,
  lightBg,
  showGrid,
  cameraPreset,
  sectionEnabled,
  sectionAxis,
  sectionRatio,
  hiddenParts,
  partNames = [],
  inspectMode = false,
  hoveredPart = null,
  inspectHint,
  onCoords,
  onHoverPart,
  onTogglePart,
}) => {
  const mountRef = useRef<HTMLDivElement>(null);
  const stateRef = useRef<{
    renderer?: THREE.WebGLRenderer;
    scene?: THREE.Scene;
    camera?: THREE.PerspectiveCamera;
    controls?: OrbitControls;
    root?: THREE.Object3D;
    grid?: THREE.GridHelper;
    clipPlane: THREE.Plane;
    bounds: THREE.Box3;
    center: THREE.Vector3;
    radius: number;
    meshes: THREE.Mesh[];
    edgeLines: THREE.LineSegments[];
    inspectMode: boolean;
    sectionEnabled: boolean;
    lastHoveredPart: string | null;
    downPos: { x: number; y: number } | null;
    partNameSet: Set<string>;
    onCoords?: (xyz: [number, number, number]) => void;
    onHoverPart?: (name: string | null) => void;
    onTogglePart?: (name: string) => void;
  }>({
    clipPlane: new THREE.Plane(new THREE.Vector3(0, -1, 0), 100),
    bounds: new THREE.Box3(),
    center: new THREE.Vector3(),
    radius: 1,
    meshes: [],
    edgeLines: [],
    inspectMode: false,
    sectionEnabled: false,
    lastHoveredPart: null,
    downPos: null,
    partNameSet: new Set(partNames),
  });

  stateRef.current.inspectMode = inspectMode;
  stateRef.current.sectionEnabled = sectionEnabled;
  stateRef.current.partNameSet = new Set(partNames);
  stateRef.current.onCoords = onCoords;
  stateRef.current.onHoverPart = onHoverPart;
  stateRef.current.onTogglePart = onTogglePart;

  // Init WebGL & load monochrome CAD mesh
  useEffect(() => {
    const el = mountRef.current;
    if (!el) return;

    const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setSize(el.clientWidth, el.clientHeight);
    renderer.localClippingEnabled = true;
    el.innerHTML = "";
    el.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(32, el.clientWidth / Math.max(1, el.clientHeight), 0.001, 500);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;

    // Pure neutral CAD studio lighting (zero colors, zero HDRI, zero bloom)
    scene.add(new THREE.HemisphereLight(0xffffff, 0x9aa3af, 1.35));
    const d1 = new THREE.DirectionalLight(0xffffff, 1.05);
    d1.position.set(2.5, 3.2, 2.8);
    scene.add(d1);
    const d2 = new THREE.DirectionalLight(0xffffff, 0.5);
    d2.position.set(-2.5, -1.8, -2.0);
    scene.add(d2);

    const grid = new THREE.GridHelper(2, 20, 0x4b5563, 0x2f3640);
    scene.add(grid);

    const st = stateRef.current;
    st.renderer = renderer;
    st.scene = scene;
    st.camera = camera;
    st.controls = controls;
    st.grid = grid;
    st.meshes = [];
    st.edgeLines = [];
    st.lastHoveredPart = null;

    const edgeMat = new THREE.LineBasicMaterial({
      color: 0x16191e,
      transparent: true,
      opacity: 0.55,
      clippingPlanes: [],
    });

    const resolvePartName = (obj: THREE.Object3D, root: THREE.Object3D): string | null => {
      let cur: THREE.Object3D | null = obj;
      let fallback: string | null = null;
      while (cur && cur !== root) {
        if (cur.name && cur.name !== "__cad_edges") {
          if (st.partNameSet.has(cur.name)) return cur.name;
          if (!fallback) fallback = cur.name;
        }
        cur = cur.parent;
      }
      return fallback;
    };

    new GLTFLoader().parse(b64ToBuf(glbBase64), "", (gltf) => {
      const root = gltf.scene;
      root.traverse((o) => {
        if ((o as THREE.Mesh).isMesh) {
          const m = o as THREE.Mesh;
          const orig = m.material as THREE.MeshStandardMaterial | undefined;
          const lum = orig?.color
            ? orig.color.r * 0.299 + orig.color.g * 0.587 + orig.color.b * 0.114
            : 0.72;
          const g = Math.max(0.36, Math.min(0.86, lum));
          const partName = resolvePartName(m, root);
          m.userData.__cadGray = g;
          m.userData.__partName = partName;
          m.material = new THREE.MeshStandardMaterial({
            color: new THREE.Color(g, g, g),
            roughness: 0.72,
            metalness: 0.1,
            side: THREE.DoubleSide,
            clippingPlanes: [],
          });
          const edges = new THREE.LineSegments(new THREE.EdgesGeometry(m.geometry, 24), edgeMat.clone());
          edges.name = "__cad_edges";
          edges.userData.__partName = partName;
          m.add(edges);
          st.meshes.push(m);
          st.edgeLines.push(edges);
        }
      });
      scene.add(root);
      st.root = root;

      const box = new THREE.Box3().setFromObject(root);
      const sp = box.getBoundingSphere(new THREE.Sphere());
      st.bounds.copy(box);
      st.center.copy(sp.center);
      st.radius = Math.max(0.05, sp.radius);

      grid.position.set(sp.center.x, box.min.y, sp.center.z);
      grid.scale.setScalar(Math.max(0.2, st.radius * 1.6));

      camera.near = Math.max(0.0005, st.radius * 0.005);
      camera.far = Math.max(50, st.radius * 50);
      camera.position.set(sp.center.x + st.radius * 1.9, sp.center.y + st.radius * 1.2, sp.center.z + st.radius * 2.1);
      camera.updateProjectionMatrix();
      controls.target.copy(sp.center);
      controls.update();
      (window as any).__formaCapture = () => {
        controls.update();
        renderer.render(scene, camera);
        return renderer.domElement.toDataURL("image/png");
      };
      (window as any).__formaModelReady = true;
    });

    // Track cursor 3D coordinates + raycast part inspect
    const raycaster = new THREE.Raycaster();
    const mouse = new THREE.Vector2();
    const hitPt = new THREE.Vector3();
    const plane = new THREE.Plane(new THREE.Vector3(0, 1, 0), 0);

    const isObjVisible = (obj: THREE.Object3D): boolean => {
      let cur: THREE.Object3D | null = obj;
      while (cur) {
        if (!cur.visible) return false;
        cur = cur.parent;
      }
      return true;
    };

    const pickPartAt = (clientX: number, clientY: number): string | null => {
      if (!st.meshes.length) return null;
      const rect = renderer.domElement.getBoundingClientRect();
      mouse.x = ((clientX - rect.left) / rect.width) * 2 - 1;
      mouse.y = -((clientY - rect.top) / rect.height) * 2 + 1;
      raycaster.setFromCamera(mouse, camera);
      const hits = raycaster.intersectObjects(st.meshes, false);
      for (const h of hits) {
        if (!isObjVisible(h.object)) continue;
        if (st.sectionEnabled && st.clipPlane.distanceToPoint(h.point) < 0) continue;
        const pName = (h.object.userData.__partName as string | null) ?? null;
        if (pName) return pName;
      }
      return null;
    };

    const onMove = (e: MouseEvent) => {
      const rect = renderer.domElement.getBoundingClientRect();
      mouse.x = ((e.clientX - rect.left) / rect.width) * 2 - 1;
      mouse.y = -((e.clientY - rect.top) / rect.height) * 2 + 1;
      raycaster.setFromCamera(mouse, camera);
      if (st.onCoords && raycaster.ray.intersectPlane(plane, hitPt)) {
        // Convert glTF Y-up meters back to CAD Z-up mm
        st.onCoords([hitPt.x * 1000, -hitPt.z * 1000, hitPt.y * 1000]);
      }
      if (st.inspectMode) {
        const hitPart = pickPartAt(e.clientX, e.clientY);
        if (hitPart !== st.lastHoveredPart) {
          st.lastHoveredPart = hitPart;
          st.onHoverPart?.(hitPart);
        }
      }
    };

    const onPointerDown = (e: PointerEvent) => {
      if (e.button === 0) st.downPos = { x: e.clientX, y: e.clientY };
    };

    const onPointerUp = (e: PointerEvent) => {
      if (e.button === 0 && st.inspectMode && st.downPos) {
        const dist = Math.hypot(e.clientX - st.downPos.x, e.clientY - st.downPos.y);
        if (dist < 5) {
          const hitPart = pickPartAt(e.clientX, e.clientY);
          if (hitPart) {
            st.onTogglePart?.(hitPart);
            st.lastHoveredPart = null;
            st.onHoverPart?.(null);
          }
        }
      }
      st.downPos = null;
    };

    const onLeave = () => {
      if (st.lastHoveredPart !== null) {
        st.lastHoveredPart = null;
        st.onHoverPart?.(null);
      }
    };

    renderer.domElement.addEventListener("mousemove", onMove);
    renderer.domElement.addEventListener("pointerdown", onPointerDown);
    renderer.domElement.addEventListener("pointerup", onPointerUp);
    renderer.domElement.addEventListener("mouseleave", onLeave);

    let raf = 0;
    const animate = () => {
      raf = requestAnimationFrame(animate);
      controls.update();
      renderer.render(scene, camera);
    };
    animate();

    const ro = new ResizeObserver(() => {
      if (!el.clientWidth || !el.clientHeight) return;
      camera.aspect = el.clientWidth / el.clientHeight;
      camera.updateProjectionMatrix();
      renderer.setSize(el.clientWidth, el.clientHeight);
    });
    ro.observe(el);

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      renderer.domElement.removeEventListener("mousemove", onMove);
      renderer.domElement.removeEventListener("pointerdown", onPointerDown);
      renderer.domElement.removeEventListener("pointerup", onPointerUp);
      renderer.domElement.removeEventListener("mouseleave", onLeave);
      controls.dispose();
      renderer.dispose();
    };
  }, [glbBase64]);

  // Apply background, grid, display style, section plane & hidden parts live
  useEffect(() => {
    const st = stateRef.current;
    if (st.renderer) {
      st.renderer.setClearColor(lightBg ? 0xf3f4f6 : 0x1e2228, 1);
    }
    if (st.grid) st.grid.visible = showGrid;

    // Update 3D clipping plane matching CAD Z-up axis -> glTF Y-up mapping:
    // CAD X -> glTF X, CAD Y -> glTF -Z, CAD Z -> glTF Y
    const b = st.bounds;
    const planes: THREE.Plane[] = [];
    if (sectionEnabled && b.min.x < Infinity) {
      const r = Math.min(0.99, Math.max(0.01, sectionRatio));
      if (sectionAxis === "x") {
        const pos = b.min.x + (b.max.x - b.min.x) * r;
        st.clipPlane.set(new THREE.Vector3(-1, 0, 0), pos);
      } else if (sectionAxis === "y") {
        // CAD Y = -glTF Z
        const posZ = b.max.z - (b.max.z - b.min.z) * r;
        st.clipPlane.set(new THREE.Vector3(0, 0, -1), posZ);
      } else {
        // CAD Z = glTF Y
        const posY = b.min.y + (b.max.y - b.min.y) * r;
        st.clipPlane.set(new THREE.Vector3(0, -1, 0), posY);
      }
      planes.push(st.clipPlane);
    }

    if (st.root) {
      st.root.traverse((o) => {
        if (o.name && o.name !== "__cad_edges") {
          o.visible = !hiddenParts.has(o.name);
        }
        if ((o as THREE.Mesh).isMesh) {
          const m = o as THREE.Mesh;
          const mat = m.material as THREE.MeshStandardMaterial;
          const g = (m.userData.__cadGray as number) ?? 0.72;
          const isHov = inspectMode && hoveredPart != null && m.userData.__partName === hoveredPart;
          if (isHov) {
            mat.color.setHex(0x60a5fa);
            mat.emissive.setHex(0x1d4ed8);
            mat.emissiveIntensity = 0.45;
          } else {
            mat.color.setRGB(g, g, g);
            mat.emissive.setHex(0x000000);
            mat.emissiveIntensity = 0;
          }
          mat.wireframe = displayStyle === "wireframe";
          mat.clippingPlanes = planes;
          mat.needsUpdate = true;
        }
      });
    }
    for (const el of st.edgeLines) {
      el.visible = displayStyle === "shaded_edges";
      const em = el.material as THREE.LineBasicMaterial;
      const isHov = inspectMode && hoveredPart != null && el.userData.__partName === hoveredPart;
      em.clippingPlanes = planes;
      em.color.setHex(isHov ? 0x93c5fd : lightBg ? 0x16191e : 0x0d0f12);
      em.opacity = isHov ? 0.95 : 0.55;
    }
  }, [displayStyle, lightBg, showGrid, sectionEnabled, sectionAxis, sectionRatio, hiddenParts, inspectMode, hoveredPart]);

  // Camera preset transitions
  useEffect(() => {
    const st = stateRef.current;
    if (!st.camera || !st.controls) return;
    const c = st.center;
    const d = st.radius * 2.55;
    if (cameraPreset.preset === "front") {
      st.camera.position.set(c.x, c.y, c.z + d);
    } else if (cameraPreset.preset === "back") {
      st.camera.position.set(c.x, c.y, c.z - d);
    } else if (cameraPreset.preset === "top") {
      st.camera.position.set(c.x, c.y + d, c.z + 0.001);
    } else if (cameraPreset.preset === "left") {
      st.camera.position.set(c.x - d, c.y, c.z);
    } else if (cameraPreset.preset === "right") {
      st.camera.position.set(c.x + d, c.y, c.z);
    } else {
      st.camera.position.set(c.x + d * 0.72, c.y + d * 0.55, c.z + d * 0.8);
    }
    st.controls.target.copy(c);
    st.controls.update();
  }, [cameraPreset]);

  return (
    <div style={{ position: "relative", width: "100%", height: "100%" }}>
      {inspectMode && (
        <div className="cad-inspect-hud">
          {hoveredPart
            ? `${hoveredPart} — ${inspectHint || "Click to hide"}`
            : inspectHint || "Inspect Mode"}
        </div>
      )}
      <div
        ref={mountRef}
        style={{
          width: "100%",
          height: "100%",
          cursor: inspectMode ? (hoveredPart ? "pointer" : "crosshair") : "default",
        }}
      />
    </div>
  );
};
