import React, { useEffect, useRef } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { SectionAxis } from "../types";

export type CadDisplayStyle = "shaded_edges" | "shaded" | "wireframe";
export type CadCameraPreset = "iso" | "front" | "top" | "left";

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
  onCoords?: (xyz: [number, number, number]) => void;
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
  onCoords,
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
    edgeLines: THREE.LineSegments[];
  }>({
    clipPlane: new THREE.Plane(new THREE.Vector3(0, -1, 0), 100),
    bounds: new THREE.Box3(),
    center: new THREE.Vector3(),
    radius: 1,
    edgeLines: [],
  });

  // Init WebGL & load monochrome CAD mesh
  useEffect(() => {
    const el = mountRef.current;
    if (!el) return;

    const renderer = new THREE.WebGLRenderer({ antialias: true });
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
    st.edgeLines = [];

    const edgeMat = new THREE.LineBasicMaterial({
      color: 0x16191e,
      transparent: true,
      opacity: 0.55,
      clippingPlanes: [],
    });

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
          m.material = new THREE.MeshStandardMaterial({
            color: new THREE.Color(g, g, g),
            roughness: 0.72,
            metalness: 0.1,
            side: THREE.DoubleSide,
            clippingPlanes: [],
          });
          const edges = new THREE.LineSegments(new THREE.EdgesGeometry(m.geometry, 24), edgeMat);
          edges.name = "__cad_edges";
          m.add(edges);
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
    });

    // Track cursor 3D coordinates on ground plane for AutoCAD status bar
    const raycaster = new THREE.Raycaster();
    const mouse = new THREE.Vector2();
    const hitPt = new THREE.Vector3();
    const plane = new THREE.Plane(new THREE.Vector3(0, 1, 0), 0);
    const onMove = (e: MouseEvent) => {
      if (!onCoords) return;
      const rect = renderer.domElement.getBoundingClientRect();
      mouse.x = ((e.clientX - rect.left) / rect.width) * 2 - 1;
      mouse.y = -((e.clientY - rect.top) / rect.height) * 2 + 1;
      raycaster.setFromCamera(mouse, camera);
      if (raycaster.ray.intersectPlane(plane, hitPt)) {
        // Convert glTF Y-up meters back to CAD Z-up mm
        onCoords([hitPt.x * 1000, -hitPt.z * 1000, hitPt.y * 1000]);
      }
    };
    renderer.domElement.addEventListener("mousemove", onMove);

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
          mat.wireframe = displayStyle === "wireframe";
          mat.clippingPlanes = planes;
          mat.needsUpdate = true;
        }
      });
    }
    for (const el of st.edgeLines) {
      el.visible = displayStyle === "shaded_edges";
      const em = el.material as THREE.LineBasicMaterial;
      em.clippingPlanes = planes;
      em.color.setHex(lightBg ? 0x16191e : 0x0d0f12);
    }
  }, [displayStyle, lightBg, showGrid, sectionEnabled, sectionAxis, sectionRatio, hiddenParts]);

  // Camera preset transitions
  useEffect(() => {
    const st = stateRef.current;
    if (!st.camera || !st.controls) return;
    const c = st.center;
    const d = st.radius * 2.55;
    if (cameraPreset.preset === "front") {
      st.camera.position.set(c.x, c.y, c.z + d);
    } else if (cameraPreset.preset === "top") {
      st.camera.position.set(c.x, c.y + d, c.z + 0.001);
    } else if (cameraPreset.preset === "left") {
      st.camera.position.set(c.x - d, c.y, c.z);
    } else {
      st.camera.position.set(c.x + d * 0.72, c.y + d * 0.55, c.z + d * 0.8);
    }
    st.controls.target.copy(c);
    st.controls.update();
  }, [cameraPreset]);

  return <div ref={mountRef} style={{ width: "100%", height: "100%" }} />;
};
