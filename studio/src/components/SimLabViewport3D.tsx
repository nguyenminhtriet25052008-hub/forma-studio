import React, { useEffect, useRef } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";

export interface NodePose {
  node: string;
  joint_id: string;
  translation_gltf_m: [number, number, number];
  pivot_gltf_m: [number, number, number];
  axis_gltf: [number, number, number];
  angle_rad: number;
}

export interface DynamicBodyPose {
  id: number;
  spec_id: string;
  phase: "in_chamber" | "crushing" | "in_bin";
  position_gltf_m: [number, number, number];
  quaternion_gltf: [number, number, number, number];
  diameter_mm: number;
  height_mm: number;
  crush_ratio: number;
}

export interface UltrasonicRaySample {
  sensor_id: string;
  distance_cm: number;
  origin_gltf_m: [number, number, number];
  hit_gltf_m: [number, number, number];
}

export interface SpawnableMeshBundle {
  intact_glb_b64?: string | null;
  crushed_glb_b64?: string | null;
}

interface Props {
  glbBase64: string;
  spawnableMeshes: Record<string, SpawnableMeshBundle>;
  nodePoses: NodePose[];
  dynamicBodies: DynamicBodyPose[];
  ultrasonicRays: UltrasonicRaySample[];
  xrayHousing: boolean;
  showRays: boolean;
}

function b64ToBuf(b64: string): ArrayBuffer {
  const s = atob(b64);
  const u = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) u[i] = s.charCodeAt(i);
  return u.buffer;
}

export const SimLabViewport3D: React.FC<Props> = ({
  glbBase64,
  spawnableMeshes,
  nodePoses,
  dynamicBodies,
  ultrasonicRays,
  xrayHousing,
  showRays,
}) => {
  const mountRef = useRef<HTMLDivElement>(null);
  const stRef = useRef<{
    scene?: THREE.Scene;
    camera?: THREE.PerspectiveCamera;
    controls?: OrbitControls;
    renderer?: THREE.WebGLRenderer;
    root?: THREE.Object3D;
    nodeMap: Map<string, THREE.Object3D>;
    housingMeshes: THREE.Mesh[];
    dynamicGroup?: THREE.Group;
    rayGroup?: THREE.Group;
    bodyMeshes: Map<number, THREE.Group>;
    prototypeCache: Map<string, THREE.Object3D>;
  }>({
    nodeMap: new Map(),
    housingMeshes: [],
    bodyMeshes: new Map(),
    prototypeCache: new Map(),
  });

  // Init scene & load base GLB + spawnable mesh prototypes
  useEffect(() => {
    const el = mountRef.current;
    if (!el || !glbBase64) return;

    const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setSize(el.clientWidth || 800, el.clientHeight || 500);
    el.innerHTML = "";
    el.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    scene.background = new THREE.Color(0x141820);

    const camera = new THREE.PerspectiveCamera(
      35,
      (el.clientWidth || 800) / Math.max(1, el.clientHeight || 500),
      0.002,
      100
    );
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;

    scene.add(new THREE.HemisphereLight(0xf8fafc, 0x475569, 1.35));
    const key = new THREE.DirectionalLight(0xffffff, 1.15);
    key.position.set(1.8, 2.5, 2.2);
    scene.add(key);
    const fill = new THREE.DirectionalLight(0x93c5fd, 0.55);
    fill.position.set(-2.0, 1.2, -1.5);
    scene.add(fill);

    const grid = new THREE.GridHelper(1.5, 30, 0x334155, 0x1e293b);
    scene.add(grid);

    const dynamicGroup = new THREE.Group();
    const rayGroup = new THREE.Group();
    scene.add(dynamicGroup);
    scene.add(rayGroup);

    const st = stRef.current;
    st.scene = scene;
    st.camera = camera;
    st.controls = controls;
    st.renderer = renderer;
    st.nodeMap.clear();
    st.housingMeshes = [];
    st.dynamicGroup = dynamicGroup;
    st.rayGroup = rayGroup;
    st.bodyMeshes.clear();
    st.prototypeCache.clear();

    const loader = new GLTFLoader();

    // Load optional intact/crushed can prototypes
    for (const [specId, bundle] of Object.entries(spawnableMeshes)) {
      if (bundle.intact_glb_b64) {
        loader.parse(b64ToBuf(bundle.intact_glb_b64), "", (g) => {
          st.prototypeCache.set(`${specId}:intact`, g.scene);
        });
      }
      if (bundle.crushed_glb_b64) {
        loader.parse(b64ToBuf(bundle.crushed_glb_b64), "", (g) => {
          st.prototypeCache.set(`${specId}:crushed`, g.scene);
        });
      }
    }

    loader.parse(b64ToBuf(glbBase64), "", (gltf) => {
      const root = gltf.scene;
      const edgeMat = new THREE.LineBasicMaterial({
        color: 0x0f172a,
        transparent: true,
        opacity: 0.4,
      });

      root.traverse((obj) => {
        if (obj.name && obj !== root) {
          st.nodeMap.set(obj.name, obj);
        }
        if ((obj as THREE.Mesh).isMesh) {
          const m = obj as THREE.Mesh;
          const orig = m.material as THREE.MeshStandardMaterial | undefined;
          const isHousing =
            (obj.name || m.parent?.name || "").includes("lower_bin") ||
            (obj.name || m.parent?.name || "").includes("upper_housing") ||
            (obj.name || m.parent?.name || "").includes("compaction_chamber");

          const col = orig?.color ? orig.color.clone() : new THREE.Color(0x9ca3af);
          m.material = new THREE.MeshStandardMaterial({
            color: col,
            roughness: 0.55,
            metalness: 0.25,
            side: THREE.DoubleSide,
            transparent: isHousing && xrayHousing,
            opacity: isHousing && xrayHousing ? 0.22 : 1.0,
            depthWrite: !(isHousing && xrayHousing),
          });
          if (isHousing) st.housingMeshes.push(m);
          const edges = new THREE.LineSegments(new THREE.EdgesGeometry(m.geometry, 28), edgeMat);
          edges.name = "__sim_edges";
          m.add(edges);
        }
      });

      scene.add(root);
      st.root = root;

      const box = new THREE.Box3().setFromObject(root);
      const sp = box.getBoundingSphere(new THREE.Sphere());
      grid.position.set(sp.center.x, box.min.y, sp.center.z);
      camera.position.set(
        sp.center.x + sp.radius * 1.9,
        sp.center.y + sp.radius * 0.9,
        sp.center.z + sp.radius * 2.0
      );
      controls.target.copy(sp.center);
      controls.update();
    });

    let raf = 0;
    const tick = () => {
      raf = requestAnimationFrame(tick);
      controls.update();
      renderer.render(scene, camera);
    };
    tick();

    const ro = new ResizeObserver(() => {
      if (!el) return;
      const w = Math.max(1, el.clientWidth);
      const h = Math.max(1, el.clientHeight);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      renderer.setSize(w, h);
    });
    ro.observe(el);

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      controls.dispose();
      renderer.dispose();
    };
  }, [glbBase64]);

  // Toggle X-Ray transparency on outer housing & compaction chamber
  useEffect(() => {
    for (const m of stRef.current.housingMeshes) {
      const mat = m.material as THREE.MeshStandardMaterial;
      mat.transparent = xrayHousing;
      mat.opacity = xrayHousing ? 0.2 : 1.0;
      mat.depthWrite = !xrayHousing;
      mat.needsUpdate = true;
    }
  }, [xrayHousing]);

  // Apply real-time CAD joint transforms using exact affine pivot matrix T(P + delta) * R(axis, angle) * T(-P)
  useEffect(() => {
    const st = stRef.current;
    const tPos = new THREE.Matrix4();
    const tNeg = new THREE.Matrix4();
    const rMat = new THREE.Matrix4();
    const outM = new THREE.Matrix4();
    const axisV = new THREE.Vector3();

    for (const np of nodePoses) {
      const obj = st.nodeMap.get(np.node);
      if (!obj) continue;
      obj.matrixAutoUpdate = false;
      const [dx, dy, dz] = np.translation_gltf_m;
      const [px, py, pz] = np.pivot_gltf_m;
      axisV.set(np.axis_gltf[0], np.axis_gltf[1], np.axis_gltf[2]);
      if (axisV.lengthSq() < 1e-6) axisV.set(0, 1, 0);
      axisV.normalize();

      tNeg.makeTranslation(-px, -py, -pz);
      rMat.makeRotationAxis(axisV, np.angle_rad);
      tPos.makeTranslation(px + dx, py + dy, pz + dz);
      outM.copy(tPos).multiply(rMat).multiply(tNeg);
      obj.matrix.copy(outM);
      obj.matrixWorldNeedsUpdate = true;
    }
  }, [nodePoses]);

  // Sync dynamic 3D aluminum cans (with continuous crush morphing + intact/crushed color coding)
  useEffect(() => {
    const st = stRef.current;
    const grp = st.dynamicGroup;
    if (!grp) return;

    const seen = new Set<number>();
    for (const b of dynamicBodies) {
      seen.add(b.id);
      let meshGrp = st.bodyMeshes.get(b.id);
      const isIntactSpec = b.spec_id.includes("intact");

      if (!meshGrp) {
        meshGrp = new THREE.Group();
        const protoIntact = st.prototypeCache.get(`${b.spec_id}:intact`);
        const protoCrushed = st.prototypeCache.get(`${b.spec_id}:crushed`);
        if (protoIntact && protoCrushed) {
          const intactClone = protoIntact.clone(true);
          intactClone.name = "mesh_intact";
          intactClone.traverse((o) => {
            if ((o as THREE.Mesh).isMesh) {
              (o as THREE.Mesh).material = new THREE.MeshStandardMaterial({
                color: isIntactSpec ? 0xe11d48 : 0x38bdf8,
                metalness: 0.72,
                roughness: 0.25,
              });
            }
          });
          const crushedClone = protoCrushed.clone(true);
          crushedClone.name = "mesh_crushed";
          crushedClone.visible = false;
          crushedClone.traverse((o) => {
            if ((o as THREE.Mesh).isMesh) {
              (o as THREE.Mesh).material = new THREE.MeshStandardMaterial({
                color: isIntactSpec ? 0xbe123c : 0x0ea5e9,
                metalness: 0.65,
                roughness: 0.42,
              });
            }
          });
          meshGrp.userData.__realCanMeshes = true;
          meshGrp.add(intactClone, crushedClone);
        } else {
          const mat = new THREE.MeshStandardMaterial({
            color: isIntactSpec ? 0xe11d48 : 0x38bdf8,
            metalness: 0.72,
            roughness: 0.28,
          });
          const rimMat = new THREE.MeshStandardMaterial({
            color: 0xe2e8f0,
            metalness: 0.85,
            roughness: 0.2,
          });
          const body = new THREE.Mesh(new THREE.CylinderGeometry(0.5, 0.5, 1.0, 28, 6), mat);
          body.name = "can_body";
          const topCap = new THREE.Mesh(new THREE.CylinderGeometry(0.44, 0.49, 0.08, 28), rimMat);
          topCap.position.y = 0.48;
          const botCap = new THREE.Mesh(new THREE.CylinderGeometry(0.49, 0.44, 0.06, 28), rimMat);
          botCap.position.y = -0.48;
          meshGrp.add(body, topCap, botCap);
        }
        grp.add(meshGrp);
        st.bodyMeshes.set(b.id, meshGrp);
      }

      meshGrp.position.set(b.position_gltf_m[0], b.position_gltf_m[1], b.position_gltf_m[2]);
      meshGrp.quaternion.set(
        b.quaternion_gltf[0],
        b.quaternion_gltf[1],
        b.quaternion_gltf[2],
        b.quaternion_gltf[3]
      );

      if (meshGrp.userData.__realCanMeshes) {
        const useCrushed = b.crush_ratio >= 0.45;
        const intactObj = meshGrp.getObjectByName("mesh_intact");
        const crushedObj = meshGrp.getObjectByName("mesh_crushed");
        if (intactObj) intactObj.visible = !useCrushed;
        if (crushedObj) crushedObj.visible = useCrushed;
        if (useCrushed) {
          // Crushed mesh nominal is D=72mm, H=35mm
          meshGrp.scale.set(b.diameter_mm / 72.0, b.height_mm / 35.0, b.diameter_mm / 72.0);
        } else {
          // Intact mesh nominal is D=66mm, H=115mm
          meshGrp.scale.set(b.diameter_mm / 66.0, b.height_mm / 115.0, b.diameter_mm / 66.0);
        }
      } else {
        const dM = b.diameter_mm * 0.001;
        const hM = b.height_mm * 0.001;
        meshGrp.scale.set(dM, hM, dM);
      }
    }

    // Remove cleared cans
    for (const [id, meshGrp] of st.bodyMeshes.entries()) {
      if (!seen.has(id)) {
        grp.remove(meshGrp);
        st.bodyMeshes.delete(id);
      }
    }
  }, [dynamicBodies]);

  // Render live 3D Ultrasonic HC-SR04 ray beam
  useEffect(() => {
    const grp = stRef.current.rayGroup;
    if (!grp) return;
    grp.clear();
    if (!showRays) return;

    for (const r of ultrasonicRays) {
      const alert = r.distance_cm < 10.0;
      const col = alert ? 0xef4444 : 0x22d3ee;
      const pts = [
        new THREE.Vector3(r.origin_gltf_m[0], r.origin_gltf_m[1], r.origin_gltf_m[2]),
        new THREE.Vector3(r.hit_gltf_m[0], r.hit_gltf_m[1], r.hit_gltf_m[2]),
      ];
      const geo = new THREE.BufferGeometry().setFromPoints(pts);
      const line = new THREE.Line(geo, new THREE.LineBasicMaterial({ color: col }));
      grp.add(line);

      const dot = new THREE.Mesh(
        new THREE.SphereGeometry(0.008, 12, 12),
        new THREE.MeshBasicMaterial({ color: col })
      );
      dot.position.copy(pts[1]);
      grp.add(dot);
    }
  }, [ultrasonicRays, showRays]);

  return <div ref={mountRef} style={{ width: "100%", height: "100%", position: "relative" }} />;
};
