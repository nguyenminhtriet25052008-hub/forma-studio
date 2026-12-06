import React, { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  DrawingConfig,
  DrawingOutput,
  DrawingTool,
  GdtSymbol,
  HdriEntry,
  OpenModelResponse,
  PaperSize,
  SectionAxis,
  SpecTable,
  TabDoc,
  TrackMode,
  UiLang,
  UserDimension,
} from "./types";
import { CadCameraPreset, CadDisplayStyle, CadViewport3D } from "./components/CadViewport3D";
import { TcvnDrawingLayout } from "./components/TcvnDrawingLayout";
import { GameViewportUE5 } from "./components/GameViewportUE5";
import { SimLabWorkspace } from "./components/SimLabWorkspace";

const TCVN_SCALES = ["auto", "2:1", "1:1", "1:2", "1:2.5", "1:5", "1:10", "1:20"];

const GDT_OPTIONS: { value: GdtSymbol; en: string; vi: string; allowsDia: boolean }[] = [
  { value: "runout", en: "↗ Circular Runout", vi: "↗ Do dao huong tam", allowsDia: false },
  { value: "total_runout", en: "↗↗ Total Runout", vi: "↗↗ Do dao toan phan", allowsDia: false },
  { value: "concentricity", en: "⌾ Concentricity", vi: "⌾ Do dong tam", allowsDia: true },
  { value: "perpendicularity", en: "⊥ Perpendicularity", vi: "⊥ Do vuong goc", allowsDia: true },
  { value: "parallelism", en: "∥ Parallelism", vi: "∥ Do song song", allowsDia: true },
  { value: "position", en: "⌖ True Position", vi: "⌖ Vi tri tam lo", allowsDia: true },
  { value: "roundness", en: "○ Circularity", vi: "○ Do tron", allowsDia: false },
  { value: "cylindricity", en: "⌭ Cylindricity", vi: "⌭ Do tru", allowsDia: false },
  { value: "flatness", en: "▱ Flatness", vi: "▱ Do phang", allowsDia: false },
  { value: "straightness", en: "— Straightness", vi: "— Do thang", allowsDia: true },
];

const FEATURE_PRESETS: { kind: string; en: string; vi: string; sample: string }[] = [
  { kind: "roughness", en: "Roughness Ra", vi: "Do nham Ra", sample: "Ra 0.4" },
  { kind: "chamfer", en: "Chamfer C", vi: "Vat mep C", sample: "C1.5x45°" },
  { kind: "fillet", en: "Fillet R", vi: "Goc luon R", sample: "R2.0" },
  { kind: "undercut", en: "Relief DIN 509", vi: "Ranh thoat da", sample: "DIN 509 E 0.6x0.2" },
  { kind: "thread", en: "Thread / Dowel", vi: "Lo ren / Chot", sample: "6xM10 depth 20" },
];

function getSpecPresets(lang: UiLang): Record<"gear" | "shaft" | "heat", SpecTable> {
  if (lang === "en") {
    return {
      gear: {
        title: "GEAR MANUFACTURING & QC DATA",
        rows: [
          ["Normal Module m", "3.5 mm"],
          ["Teeth Z / Pressure Angle", "20 / 20 deg"],
          ["Profile Shift Coeff x", "+0.25"],
          ["Span Measurement Wk / M", "W3 = 27.42 ±0.03 mm"],
          ["Accuracy Grade ISO 1328", "Grade 6 (Ground)"],
          ["Heat Treatment", "58-62 HRC, Case 0.8-1.1"],
        ],
      },
      shaft: {
        title: "SHAFT & KEYWAY MACHINING SPECS",
        rows: [
          ["Material / Hardness", "42CrMo4 / 28-32 HRC"],
          ["Keyway DIN 6885", "b=12 N9, t1=5.0 +0.2"],
          ["Grinding Relief", "DIN 509 E 0.6x0.2"],
          ["Assembly Chamfer", "C1.5x45° / C2x45°"],
        ],
      },
      heat: {
        title: "GENERAL TOLERANCE & HEAT TREATMENT",
        rows: [
          ["General Tolerance", "ISO 2768-mK"],
          ["Unmarked Chamfers", "C0.5x45°"],
          ["Surface Roughness", "Ra 3.2 (Ground Ra 0.4)"],
          ["NDT Inspection", "MT 100% Post-Grind"],
        ],
      },
    };
  }
  return {
    gear: {
      title: "THONG SO CHE TAO & KIEM TRA BANH RANG",
      rows: [
        ["Mo-dun phap tuyen m", "3.5 mm"],
        ["So rang Z / Goc ap luc alpha", "20 / 20 deg"],
        ["He so dich chinh x", "+0.25"],
        ["Phap tuyen chung Wk / Do bi M", "W3 = 27.42 ±0.03 mm"],
        ["Cap chinh xac ISO 1328", "Cap 6 (Mai rang)"],
        ["Nhiet luyen", "58-62 HRC, sau 0.8-1.1"],
      ],
    },
    shaft: {
      title: "THONG SO GIA CONG TRUC & RANH THEN",
      rows: [
        ["Vat lieu / Nhiet luyen", "42CrMo4 / 28-32 HRC"],
        ["Ranh then DIN 6885", "b=12 N9, t1=5.0 +0.2"],
        ["Ranh thoat da mai", "DIN 509 E 0.6x0.2"],
        ["Vat mep lap rap", "C1.5x45° / C2x45°"],
      ],
    },
    heat: {
      title: "YEU CAU KY THUAT & NHIET LUYEN",
      rows: [
        ["Dung sai tu do", "ISO 2768-mK"],
        ["Vat mep khong ghi", "C0.5x45°"],
        ["Do nham chung", "Ra 3.2 (mai Ra 0.4)"],
        ["Kiem tra khong pha huy", "MT 100% sau mai"],
      ],
    },
  };
}

export default function App() {
  const [lang, setLang] = useState<UiLang>(() => {
    const saved = localStorage.getItem("forma_studio_lang");
    return saved === "vi" ? "vi" : "en";
  });
  const en = lang === "en";

  const [tabs, setTabs] = useState<TabDoc[]>([]);
  const [activeId, setActiveId] = useState<string>("start");
  const [simProjectPath, setSimProjectPath] = useState<string | null>(null);
  const [hdris, setHdris] = useState<HdriEntry[]>([]);
  const [toast, setToast] = useState<string | null>(null);
  const [drawingBusy, setDrawingBusy] = useState(false);
  const assembleDropRef = useRef<((paths: string[]) => void) | null>(null);
  const nextAsmTabSeqRef = useRef<number>(1);
  const registerAssembleDropHandler = useCallback((fn: ((paths: string[]) => void) | null) => {
    assembleDropRef.current = fn;
  }, []);

  // CAD viewport UI state
  const [cadStyle, setCadStyle] = useState<CadDisplayStyle>("shaded_edges");
  const [cadLightBg, setCadLightBg] = useState(false);
  const [cadGrid, setCadGrid] = useState(true);
  const [cadCam, setCadCam] = useState<{ preset: CadCameraPreset; seq: number }>({ preset: "iso", seq: 0 });
  const [cadCoords, setCadCoords] = useState<[number, number, number]>([0, 0, 0]);
  const [hiddenCadParts, setHiddenCadParts] = useState<Set<string>>(new Set());
  const [cadInspectMode, setCadInspectMode] = useState(false);
  const [hoveredCadPart, setHoveredCadPart] = useState<string | null>(null);
  const hoverSourceRef = useRef<"3d" | "tree">("3d");
  const outlinerRowRefs = useRef<Record<string, HTMLDivElement | null>>({});

  const toggleCadPart = useCallback((name: string) => {
    setHiddenCadParts((prev) => {
      const n = new Set(prev);
      if (n.has(name)) n.delete(name);
      else n.add(name);
      return n;
    });
  }, []);

  useEffect(() => {
    if (!cadInspectMode) setHoveredCadPart(null);
  }, [cadInspectMode]);

  useEffect(() => {
    setHoveredCadPart(null);
  }, [activeId]);

  useEffect(() => {
    if (!cadInspectMode || !hoveredCadPart || hoverSourceRef.current !== "3d") return;
    const rowEl = outlinerRowRefs.current[hoveredCadPart];
    rowEl?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [cadInspectMode, hoveredCadPart]);

  // 2D Interactive Annotation Tool State
  const [activeTool, setActiveTool] = useState<DrawingTool>("pan");
  const [datumLetter, setDatumLetter] = useState("A");
  const [gdtSym, setGdtSym] = useState<GdtSymbol>("runout");
  const [gdtTol, setGdtTol] = useState("0.012");
  const [gdtDia, setGdtDia] = useState(false);
  const [gdtDatums, setGdtDatums] = useState("A");
  const [featKind, setFeatKind] = useState("roughness");
  const [featText, setFeatText] = useState("Ra 0.4");
  const [balloonId, setBalloonId] = useState(1);

  const notify = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3600);
  }, []);

  const rebuildDrawing = useCallback(
    async (tabId: string, cfg: DrawingConfig) => {
      setDrawingBusy(true);
      try {
        const out = await invoke<DrawingOutput>("generate_drawing", { tabId, config: cfg });
        setTabs((prev) =>
          prev.map((t) => (t.id === tabId ? { ...t, drawingConfig: cfg, drawingOutput: out } : t))
        );
        if (out.qc.missing_bom_ids.length > 0) {
          setBalloonId(out.qc.missing_bom_ids[0]);
        }
      } catch (err) {
        notify(`${en ? "Drawing error" : "Loi tao ban ve"}: ${String(err)}`);
      } finally {
        setDrawingBusy(false);
      }
    },
    [en, notify]
  );

  const openPath = useCallback(
    async (path: string) => {
      if (path.toLowerCase().endsWith(".forma-sim.json")) {
        setSimProjectPath(path);
        setActiveId("simlab");
        return null;
      }
      try {
        const res = await invoke<OpenModelResponse>("open_model", { path });
        const curLang: UiLang = localStorage.getItem("forma_studio_lang") === "vi" ? "vi" : "en";
        const initCfg: DrawingConfig = {
          paper: "A3",
          scale: res.stamp.scale || "auto",
          show_hidden: true,
          show_iso: true,
          section_enabled: false,
          section_axis: "y",
          section_ratio: 0.5,
          show_bom: true,
          part_filter: null,
          sheet_label: "1/1",
          title: res.stamp.title || res.file_name,
          drawing_no: res.stamp.drawing_no || "FM-00-00",
          material: res.stamp.material || (curLang === "en" ? "Alloy Steel" : "Thep hop kim"),
          mass_text: res.stamp.mass_kg != null ? `${res.stamp.mass_kg.toFixed(1)} kg` : "-",
          designer: curLang === "en" ? "Engineer" : "Ky su TK",
          bom: res.stamp.bom || [],
          user_dims: [],
          datums: [],
          gdts: [],
          features: [],
          balloons: [],
          spec_tables: res.stamp.spec_tables || [],
          lang: curLang,
        };
        const newTab: TabDoc = {
          id: res.tab_id,
          fileName: res.file_name,
          filePath: res.file_path,
          ext: res.ext,
          mode: res.track,
          stampDetected: res.stamp_detected,
          stamp: res.stamp,
          stats: res.stats,
          glbBase64: res.glb_base64,
          cadSubView: "model",
          gameSubView: "inspect",
          drawingConfig: initCfg,
          drawingOutput: null,
          cadInterference: res.cad_interference,
        };
        setTabs((prev) => [...prev, newTab]);
        setActiveId(newTab.id);
        if (res.track === "cad" && res.cad_interference && !res.cad_interference.passed) {
          notify(
            curLang === "en"
              ? `CRITICAL CAD ERROR: ${res.cad_interference.violations.length} layer/solid overlap(s) detected — Manufacturing Export BLOCKED!`
              : `LOI NANG CAD: Phat hien ${res.cad_interference.violations.length} loi chong chat layer/giao cat khoi — DA CAM XUAT CHE TAO!`
          );
        } else {
          notify(
            curLang === "en"
              ? `Opened ${res.file_name} -> ${res.track === "cad" ? "CAD Mode (AutoCAD/TCVN)" : "Game Mode (UE5)"}${
                  res.stamp_detected ? " [forma_stamp detected]" : " [auto-detected]"
                }`
              : `Da mo ${res.file_name} -> ${res.track === "cad" ? "Che do CAD (AutoCAD/TCVN)" : "Che do Game (UE5)"}${
                  res.stamp_detected ? " [Phat hien dau an forma_stamp]" : " [Tu dong nhan dien]"
                }`
          );
        }
        return newTab;
      } catch (err) {
        notify(`${en ? "Open error" : "Loi mo tep"}: ${String(err)}`);
        return null;
      }
    },
    [en, notify]
  );

  // On mount: list local HDRIs, handle --snapshot automation OR normal launch files
  useEffect(() => {
    invoke<HdriEntry[]>("list_local_hdris").then(setHdris).catch(() => {});

    type SnapshotJob = { file_path: string; out_dir: string; views: string[]; light_bg: boolean };
    let cancelled = false;
    const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

    invoke<SnapshotJob | null>("get_snapshot_job")
      .then(async (job) => {
        if (!job) {
          const files = await invoke<string[]>("get_launch_files").catch(() => []);
          files.forEach((f) => openPath(f));
          return;
        }
        if (job.light_bg) setCadLightBg(true);
        (window as any).__formaModelReady = false;
        const tab = await openPath(job.file_path);
        if (!tab || cancelled) {
          await invoke("finish_snapshot", {
            outDir: job.out_dir,
            manifestJson: JSON.stringify({ status: "ERR", error: "Failed to open model" }, null, 2),
          });
          return;
        }
        // Wait for WebGL scene + GLB (+ HDRI for Game mode)
        for (let t = 0; t < 80 && !(window as any).__formaModelReady; t++) {
          await sleep(100);
        }
        await sleep(tab.mode === "game" ? 900 : 300);

        const defaultViews =
          tab.mode === "cad"
            ? ["iso", "front", "sec_y", "sec_x"]
            : ["iso", "front", "back", "closeup"];
        const views = job.views.length > 0 ? job.views : defaultViews;
        const saved: { view: string; path: string }[] = [];

        let seq = 1;
        for (const v of views) {
          if (tab.mode === "cad") {
            if (v.startsWith("sec_")) {
              const parts = v.slice(4).split(":");
              const axis = (parts[0] === "x" || parts[0] === "z" ? parts[0] : "y") as SectionAxis;
              const ratio = parts[1] ? Math.min(0.95, Math.max(0.05, parseFloat(parts[1]) || 0.5)) : 0.5;
              const cam: CadCameraPreset = axis === "y" ? "front" : axis === "x" ? "left" : "top";
              setTabs((prev) =>
                prev.map((td) =>
                  td.id === tab.id
                    ? {
                        ...td,
                        drawingConfig: {
                          ...td.drawingConfig,
                          section_enabled: true,
                          section_axis: axis,
                          section_ratio: ratio,
                        },
                      }
                    : td
                )
              );
              setCadCam({ preset: cam, seq: seq++ });
            } else {
              const preset = (["iso", "front", "back", "top", "left", "right"].includes(v) ? v : "iso") as CadCameraPreset;
              setTabs((prev) =>
                prev.map((td) =>
                  td.id === tab.id
                    ? { ...td, drawingConfig: { ...td.drawingConfig, section_enabled: false } }
                    : td
                )
              );
              setCadCam({ preset, seq: seq++ });
            }
            await sleep(260);
          } else {
            if (typeof (window as any).__formaSetGameCam === "function") {
              (window as any).__formaSetGameCam(v);
            }
            await sleep(360);
          }

          if (typeof (window as any).__formaCapture === "function") {
            const dataUrl: string = (window as any).__formaCapture();
            const safeName = v.replace(/[^a-z0-9_-]/gi, "_");
            const outPath = await invoke<string>("save_snapshot_png", {
              outDir: job.out_dir,
              filename: `snap_${safeName}.png`,
              dataUrl,
            });
            saved.push({ view: v, path: outPath });
          }
        }

        await invoke("finish_snapshot", {
          outDir: job.out_dir,
          manifestJson: JSON.stringify(
            {
              status: "OK",
              file: job.file_path,
              mode: tab.mode,
              stamp_detected: tab.stampDetected,
              snapshots: saved,
            },
            null,
            2
          ),
        });
      })
      .catch(() => {});

    const unlistenPromise = listen<{ paths?: string[] }>("tauri://drag-drop", (ev) => {
      const paths = ev.payload?.paths || [];
      if (paths.length === 0) return;
      const simPaths = paths.filter((p) => p.toLowerCase().endsWith(".forma-sim.json"));
      const otherPaths = paths.filter((p) => !p.toLowerCase().endsWith(".forma-sim.json"));
      simPaths.forEach((p) => openPath(p));
      if (otherPaths.length > 0) {
        if (assembleDropRef.current) {
          assembleDropRef.current(otherPaths);
        } else {
          otherPaths.forEach((p) => openPath(p));
        }
      }
    });
    return () => {
      cancelled = true;
      unlistenPromise.then((u) => u()).catch(() => {});
    };
  }, [openPath]);

  const activeTab = tabs.find((t) => t.id === activeId) || null;

  const toggleLanguage = (next: UiLang) => {
    setLang(next);
    localStorage.setItem("forma_studio_lang", next);
    setTabs((prev) =>
      prev.map((t) => ({
        ...t,
        drawingConfig: { ...t.drawingConfig, lang: next },
      }))
    );
    if (activeTab && activeTab.cadSubView === "layout") {
      rebuildDrawing(activeTab.id, { ...activeTab.drawingConfig, lang: next });
    }
  };

  const updateActiveTab = useCallback(
    (updater: (t: TabDoc) => TabDoc) => {
      setTabs((prev) => prev.map((t) => (t.id === activeId ? updater(t) : t)));
    },
    [activeId]
  );

  const handleOpenDialog = async () => {
    const selected = await open({
      multiple: true,
      filters: [{ name: "Forma / 3D Models", extensions: ["glb", "forma", "stl", "obj"] }],
    });
    if (!selected) return;
    const list = Array.isArray(selected) ? selected : [selected];
    for (const p of list) await openPath(p);
  };

  const handleNewGameAssembly = () => {
    const seq = nextAsmTabSeqRef.current++;
    const tabId = `game_asm_${seq}`;
    const curLang: UiLang = localStorage.getItem("forma_studio_lang") === "vi" ? "vi" : "en";
    const fileName = `Game_Assembly_${seq}.glb`;
    const newTab: TabDoc = {
      id: tabId,
      fileName,
      filePath: "",
      ext: "glb",
      mode: "game",
      stampDetected: true,
      stamp: {
        schema: 1,
        track: "game",
        units: "m",
        title: `GAME ASSEMBLY ${seq}`,
        drawing_no: `GM-ASM-${String(seq).padStart(2, "0")}`,
        material: "PBR Assembly",
        scale: "1:1",
        mass_kg: null,
        default_mood: "studio",
        bom: [],
      },
      stats: {
        stamp: null,
        total_triangles: 0,
        total_vertices: 0,
        mesh_count: 0,
        material_names: [],
        extensions_used: [],
        bbox_min: [0, 0, 0],
        bbox_max: [0, 0, 0],
        parts: [],
      },
      glbBase64: "",
      cadSubView: "model",
      gameSubView: "assemble",
      drawingConfig: {
        paper: "A3",
        scale: "auto",
        show_hidden: true,
        show_iso: true,
        section_enabled: false,
        section_axis: "y",
        section_ratio: 0.5,
        show_bom: false,
        part_filter: null,
        sheet_label: "1/1",
        title: `GAME ASSEMBLY ${seq}`,
        drawing_no: `GM-ASM-${String(seq).padStart(2, "0")}`,
        material: "PBR Assembly",
        mass_text: "-",
        designer: curLang === "en" ? "Designer" : "Thiet ke",
        bom: [],
        user_dims: [],
        datums: [],
        gdts: [],
        features: [],
        balloons: [],
        spec_tables: [],
        lang: curLang,
      },
      drawingOutput: null,
      cadInterference: { passed: true, total_pairs_checked: 0, violations: [], summary: "Game Mode" },
    };
    setTabs((prev) => [...prev, newTab]);
    setActiveId(tabId);
    notify(
      en
        ? "Created Game Assembly stage — drag & drop models to combine"
        : "Da tao san khau Ghep Model Game — keo-tha cac model vao de ghep"
    );
  };

  const handleCloseTab = (id: string, e: React.MouseEvent) => {
    e.stopPropagation();
    invoke("close_tab", { tabId: id }).catch(() => {});
    setTabs((prev) => {
      const next = prev.filter((t) => t.id !== id);
      if (activeId === id) {
        setActiveId(next.length > 0 ? next[next.length - 1].id : "start");
      }
      return next;
    });
  };

  const switchCadSubView = (sub: "model" | "layout") => {
    if (!activeTab) return;
    updateActiveTab((t) => ({ ...t, cadSubView: sub }));
    if (sub === "layout" && !activeTab.drawingOutput) {
      rebuildDrawing(activeTab.id, { ...activeTab.drawingConfig, lang });
    }
  };

  const updateDrawingCfg = (patch: Partial<DrawingConfig>) => {
    if (!activeTab) return;
    const nextCfg = { ...activeTab.drawingConfig, ...patch, lang };
    updateActiveTab((t) => ({ ...t, drawingConfig: nextCfg }));
    if (activeTab.cadSubView === "layout") {
      rebuildDrawing(activeTab.id, nextCfg);
    }
  };

  const handleSelectPartScope = (partName: string) => {
    if (!activeTab) return;
    const total = 1 + activeTab.stats.parts.length;
    if (!partName) {
      updateDrawingCfg({
        part_filter: null,
        show_bom: true,
        sheet_label: `1/${total}`,
        title: activeTab.stamp.title || activeTab.fileName,
      });
    } else {
      const idx = activeTab.stats.parts.findIndex((p) => p.name === partName);
      updateDrawingCfg({
        part_filter: partName,
        show_bom: false,
        sheet_label: `${idx >= 0 ? idx + 2 : 2}/${total}`,
        title: `${en ? "PART" : "CHI TIET"}: ${partName.toUpperCase()}`,
      });
    }
  };

  const handleAddDimension = (dim: UserDimension) => {
    if (!activeTab) return;
    const nextCfg = {
      ...activeTab.drawingConfig,
      lang,
      user_dims: [...activeTab.drawingConfig.user_dims, dim],
    };
    rebuildDrawing(activeTab.id, nextCfg);
    notify(en ? `Added dimension ${dim.text} mm` : `Da them kich thuoc ${dim.text} mm`);
  };

  const handlePlaceAnnotation = (tool: Exclude<DrawingTool, "pan" | "dim">, sx: number, sy: number) => {
    if (!activeTab) return;
    const cfg = activeTab.drawingConfig;
    if (tool === "datum") {
      const lbl = (datumLetter.trim() || "A").toUpperCase();
      const nextCfg: DrawingConfig = {
        ...cfg,
        lang,
        datums: [...cfg.datums, { label: lbl, tx: sx, ty: sy, bx: sx, by: sy + 14 }],
      };
      rebuildDrawing(activeTab.id, nextCfg);
      const nextCode = lbl.charCodeAt(0) < 90 ? String.fromCharCode(lbl.charCodeAt(0) + 1) : "A";
      setDatumLetter(nextCode);
      notify(en ? `Placed Datum [${lbl}] (ISO 1101)` : `Da gan chuan Datum [${lbl}] (ISO 1101)`);
    } else if (tool === "gdt") {
      const opt = GDT_OPTIONS.find((o) => o.value === gdtSym);
      const useDia = opt?.allowsDia ? gdtDia : false;
      const refs = gdtDatums
        .split(",")
        .map((s) => s.trim().toUpperCase())
        .filter(Boolean);
      const nextCfg: DrawingConfig = {
        ...cfg,
        lang,
        gdts: [
          ...cfg.gdts,
          {
            symbol: gdtSym,
            tolerance: gdtTol.trim() || "0.015",
            use_diameter: useDia,
            datums: refs,
            tx: sx,
            ty: sy,
            lx: sx + 18,
            ly: Math.max(18, sy - 14),
          },
        ],
      };
      rebuildDrawing(activeTab.id, nextCfg);
      notify(en ? `Placed GD&T (${opt?.en || gdtSym})` : `Da gan khung GD&T (${opt?.vi || gdtSym})`);
    } else if (tool === "feature") {
      const nextCfg: DrawingConfig = {
        ...cfg,
        lang,
        features: [
          ...cfg.features,
          {
            kind: featKind,
            text: featText.trim() || "Ra 0.4",
            tx: sx,
            ty: sy,
            lx: sx + 16,
            ly: Math.max(18, sy - 12),
          },
        ],
      };
      rebuildDrawing(activeTab.id, nextCfg);
      notify(en ? `Placed callout: ${featText}` : `Da gan ky hieu gia cong: ${featText}`);
    } else if (tool === "balloon") {
      const id = Math.max(1, balloonId);
      const nextCfg: DrawingConfig = {
        ...cfg,
        lang,
        balloons: [
          ...cfg.balloons,
          {
            item_id: id,
            tx: sx,
            ty: sy,
            lx: sx + 14,
            ly: Math.max(16, sy - 14),
          },
        ],
      };
      rebuildDrawing(activeTab.id, nextCfg);
      notify(en ? `Placed BOM Balloon #${id}` : `Da danh so BOM TT #${id}`);
    }
  };

  const handleUndoAnnotation = () => {
    if (!activeTab) return;
    const cfg = activeTab.drawingConfig;
    if (activeTool === "datum" && cfg.datums.length > 0) {
      updateDrawingCfg({ datums: cfg.datums.slice(0, -1) });
    } else if (activeTool === "gdt" && cfg.gdts.length > 0) {
      updateDrawingCfg({ gdts: cfg.gdts.slice(0, -1) });
    } else if (activeTool === "feature" && cfg.features.length > 0) {
      updateDrawingCfg({ features: cfg.features.slice(0, -1) });
    } else if (activeTool === "balloon" && cfg.balloons.length > 0) {
      updateDrawingCfg({ balloons: cfg.balloons.slice(0, -1) });
    } else if (cfg.user_dims.length > 0) {
      updateDrawingCfg({ user_dims: cfg.user_dims.slice(0, -1) });
    }
  };

  const handleAddSpecPreset = (key: "gear" | "shaft" | "heat") => {
    if (!activeTab) return;
    const preset = getSpecPresets(lang)[key];
    updateDrawingCfg({
      spec_tables: [
        ...activeTab.drawingConfig.spec_tables,
        { title: preset.title, rows: preset.rows.map(([k, v]) => [k, v]) },
      ],
    });
    notify(en ? `Added ${preset.title}` : `Da them ${preset.title}`);
  };

  const handleExportDrawing = async (format: "svg" | "pdf" | "dxf") => {
    if (!activeTab) return;
    const base = activeTab.fileName.replace(/\.[^.]+$/, "");
    const suffix = activeTab.drawingConfig.part_filter ? `_${activeTab.drawingConfig.part_filter}` : "_DRAWING";
    const savePath = await save({
      defaultPath: `${base}${suffix}.${format}`,
      filters: [{ name: format.toUpperCase(), extensions: [format] }],
    });
    if (!savePath) return;
    try {
      await invoke("export_drawing", {
        tabId: activeTab.id,
        config: { ...activeTab.drawingConfig, lang },
        format,
        savePath,
      });
      notify(`${en ? "Exported" : "Da xuat ban ve"} ${format.toUpperCase()}: ${savePath}`);
    } catch (err) {
      notify(`${en ? "Export failed" : "Loi xuat"} ${format.toUpperCase()}: ${String(err)}`);
    }
  };

  const handleBatchExport = async (format: "svg" | "pdf" | "dxf") => {
    if (!activeTab) return;
    const outDir = await open({ directory: true, multiple: false });
    if (!outDir || Array.isArray(outDir)) return;
    setDrawingBusy(true);
    try {
      const files = await invoke<string[]>("batch_export_parts", {
        tabId: activeTab.id,
        baseConfig: { ...activeTab.drawingConfig, lang },
        format,
        outDir,
      });
      notify(
        en
          ? `Batch exported ${files.length} drawing sheets (${format.toUpperCase()}) to ${outDir}`
          : `Da xuat tron bo ${files.length} to ban ve (${format.toUpperCase()}) vao ${outDir}`
      );
    } catch (err) {
      notify(`${en ? "Batch export failed" : "Loi xuat hang loat"}: ${String(err)}`);
    } finally {
      setDrawingBusy(false);
    }
  };

  const handleExportStep = async () => {
    if (!activeTab) return;
    const base = activeTab.fileName.replace(/\.[^.]+$/, "");
    const savePath = await save({
      defaultPath: `${base}.step`,
      filters: [{ name: "STEP AP214", extensions: ["step", "stp"] }],
    });
    if (!savePath) return;
    try {
      await invoke("export_step", { tabId: activeTab.id, savePath });
      notify(`${en ? "Exported STEP" : "Da xuat CAD STEP"}: ${savePath}`);
    } catch (err) {
      notify(`${en ? "STEP export failed" : "Loi xuat STEP"}: ${String(err)}`);
    }
  };

  const handleSaveStamp = async () => {
    if (!activeTab) return;
    if (!activeTab.glbBase64) {
      notify(
        en
          ? "Use 'Export Merged .glb' in Assemble toolbar (auto-embeds Game forma_stamp)"
          : "Dung nut 'Xuat .glb Gop' tren thanh Assemble (tu dong khac dau an Game)"
      );
      return;
    }
    const base = activeTab.fileName.replace(/\.[^.]+$/, "");
    const savePath = await save({
      defaultPath: `${base}_stamped.glb`,
      filters: [{ name: "glTF Binary", extensions: ["glb"] }],
    });
    if (!savePath) return;
    try {
      const updatedStamp = {
        ...activeTab.stamp,
        track: activeTab.mode,
        title: activeTab.drawingConfig.title,
        drawing_no: activeTab.drawingConfig.drawing_no,
        material: activeTab.drawingConfig.material,
        scale: activeTab.drawingConfig.scale,
        spec_tables: activeTab.drawingConfig.spec_tables,
      };
      await invoke("save_stamped_glb", { tabId: activeTab.id, stamp: updatedStamp, savePath });
      notify(
        en
          ? `Stamped (${activeTab.mode.toUpperCase()}) saved to ${savePath}`
          : `Da khac dau an (${activeTab.mode.toUpperCase()}) vao ${savePath}`
      );
    } catch (err) {
      notify(`${en ? "Save GLB failed" : "Loi luu GLB"}: ${String(err)}`);
    }
  };

  const setMode = (m: TrackMode) => {
    if (!activeTab) return;
    if (m === "cad" && !activeTab.glbBase64) {
      notify(
        en
          ? "Export the assembled .glb first to inspect in CAD mode"
          : "Hay xuat file .glb gop truoc khi mo o che do CAD"
      );
      return;
    }
    updateActiveTab((t) => ({ ...t, mode: m }));
  };

  const activeGdtMeta = GDT_OPTIONS.find((o) => o.value === gdtSym) || GDT_OPTIONS[0];
  const qc = activeTab?.drawingOutput?.qc;

  return (
    <div className="app-root">
      {/* Top Multi-Tab Bar */}
      <div className="topbar">
        <div className="brand">
          <span className="brand-badge">F</span>
          <span>Forma Studio</span>
        </div>

        <div className="doc-tabs">
          <div
            className={`doc-tab ${activeId === "start" ? "active" : ""}`}
            onClick={() => setActiveId("start")}
          >
            Start
          </div>
          <div
            className={`doc-tab ${activeId === "simlab" ? "active" : ""}`}
            onClick={() => setActiveId("simlab")}
          >
            <span className="tag" style={{ background: "#0369a1", color: "#e0f2fe" }}>sim</span>
            <span>Sim Lab</span>
          </div>
          {tabs.map((t) => (
            <div
              key={t.id}
              className={`doc-tab ${activeId === t.id ? "active" : ""}`}
              onClick={() => setActiveId(t.id)}
            >
              <span className={`tag ${t.mode === "cad" ? "tag-cad" : "tag-game"}`}>{t.mode}</span>
              <span>{t.fileName}</span>
              <span className="close-x" onClick={(e) => handleCloseTab(t.id, e)}>
                ×
              </span>
            </div>
          ))}
        </div>

        <div className="top-actions">
          <div className="mode-switch" title="Switch UI & Drawing Language (English / Vietnamese)">
            <button className={en ? "active-cad" : ""} onClick={() => toggleLanguage("en")}>
              EN
            </button>
            <button className={!en ? "active-cad" : ""} onClick={() => toggleLanguage("vi")}>
              VI
            </button>
          </div>
          <button className="btn btn-sm primary" onClick={handleOpenDialog}>
            {en ? "+ Open Model (.glb / .forma)" : "+ Mo Model (.glb / .forma)"}
          </button>
          <button
            className="btn btn-sm"
            onClick={handleNewGameAssembly}
            title={en ? "Create an empty Game View Assembly stage for drag & drop" : "Tao san khau Ghep Model Game keo-tha"}
          >
            {en ? "+ Game Assembly" : "+ Ghep Game"}
          </button>
          {activeTab && (
            <>
              <div
                className="mode-switch"
                title={
                  en
                    ? "Auto-detected from forma_stamp — click to switch manually"
                    : "Tu dong nhan dien tu forma_stamp — click de chuyen tay"
                }
              >
                <button
                  className={activeTab.mode === "cad" ? "active-cad" : ""}
                  onClick={() => setMode("cad")}
                >
                  CAD (TCVN/ISO)
                </button>
                <button
                  className={activeTab.mode === "game" ? "active-game" : ""}
                  onClick={() => setMode("game")}
                >
                  GAME (UE5)
                </button>
              </div>
              <button
                className="btn btn-sm"
                onClick={handleSaveStamp}
                title={en ? "Save GLB with embedded forma_stamp" : "Luu GLB kem dau an forma_stamp"}
              >
                {en ? "Save Stamp" : "Luu Dau An"}
              </button>
            </>
          )}
        </div>
      </div>

      {/* SIM LAB MODE (MECHATRONICS CO-SIMULATION) */}
      {activeId === "simlab" && (
        <SimLabWorkspace en={en} initialProjectPath={simProjectPath} onNotify={notify} />
      )}

      {/* START TAB */}
      {!activeTab && activeId !== "simlab" && (
        <div className="start-screen">
          <div className="start-card">
            <h1>Forma Studio — CAD, Game &amp; Mechatronics Sim Lab</h1>
            <p>
              {en ? (
                <>
                  Drag &amp; drop a <code>.glb</code>, <code>.forma</code>, <code>.stl</code>, or <code>.obj</code>{" "}
                  file here. Forma Studio reads embedded <code>forma_stamp</code> metadata to automatically launch in
                  the matching workspace.
                </>
              ) : (
                <>
                  Keo-tha tep <code>.glb</code>, <code>.forma</code>, <code>.stl</code>, hoac <code>.obj</code> vao
                  cua so nay. Ung dung tu dong doc dau an <code>forma_stamp</code> de chuyen giao dien phu hop.
                </>
              )}
            </p>
            <div className="start-modes">
              <div className="start-mode-box">
                <h3>{en ? "1. Engineering / CAD Mode (AutoCAD + ISO/TCVN)" : "1. Che do Ky thuat / CAD (AutoCAD + TCVN)"}</h3>
                <span>
                  {en
                    ? "Neutral monochrome 3D inspection, X/Y/Z dynamic cross-sections, 1st-angle 3-view drawings, ISO 1101 Datums & GD&T, Ra/chamfer callouts, inspection tables, BOM balloon audit, and batch SVG / PDF / DXF / STEP export."
                    : "Xem 3D don sac, tach rieng tung chi tiet che tao, chuan ISO 1101 Datum & GD&T, nham Ra / ranh thoat da, bang kiem tra thong so, kiem soat 100% BOM-Balloon, xuat hang loat SVG / PDF / DXF / STEP."}
                </span>
              </div>
              <div className="start-mode-box">
                <h3>{en ? "2. Game Art Mode (Unreal Engine 5 Look-Dev)" : "2. Che do Game Model (Unreal Engine 5)"}</h3>
                <span>
                  {en
                    ? "Full glTF 2.0 PBR inspection: Lit / Unlit / Wireframe / Normals / UV Checker, HDRI lighting moods, GTAO, Bloom, turntable spin, transparent PNG capture, Outliner & mesh stats."
                    : "Kiem dinh PBR glTF 2.0 day du: Lit / Unlit / Wireframe / Normals / UV Checker, doi HDRI, GTAO, Bloom, chup PNG nen trong suot, Outliner & thong so luoi."}
                </span>
              </div>
              <div
                className="start-mode-box"
                style={{ cursor: "pointer", borderColor: "#0284c7" }}
                onClick={() => setActiveId("simlab")}
              >
                <h3>{en ? "3. Mechatronics Sim Lab (MCU + Circuits + Physics)" : "3. Phong Mo Phong Co-Dien Tu (Sim Lab)"}</h3>
                <span>
                  {en
                    ? "Real ATmega328P (.ino/.hex) 16 MHz execution coupled with MNA/L298N/Shunt circuit solver, DC Motor/Gear/Leadscrew dynamics, 3D Rapier physics, ultrasonic rays & live Oscilloscope."
                    : "Chay code Arduino C++ (.ino/.hex) 16 MHz ket hop giai mach MNA/L298N/Shunt, dong co - banh rang - vit me, vat ly 3D Rapier, tia sieu am & Oscilloscope thoi gian thuc."}
                </span>
              </div>
            </div>
            <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
              <button className="btn primary" onClick={handleOpenDialog}>
                {en ? "Browse 3D Model / .forma File..." : "Chon Model 3D / .forma tren may..."}
              </button>
              <button className="btn" onClick={handleNewGameAssembly} style={{ borderColor: "#3b82f6", color: "#93c5fd" }}>
                {en ? "+ New Game Assembly (Drag & Drop)" : "+ Tao Canh Ghep Model Game"}
              </button>
              <button className="btn" onClick={() => setActiveId("simlab")}>
                {en ? "Open Mechatronics Sim Lab ->" : "Mo Phong Mo Phong Sim Lab ->"}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* MODE 1: AUTOCAD CAD & TCVN DRAWING MODE */}
      {activeTab && activeTab.mode === "cad" && (
        <>
          <div className="cad-ribbon">
            <div className="ribbon-group">
              <div className="ribbon-btns">
                <button
                  className={`btn btn-sm ${activeTab.cadSubView === "model" ? "active" : ""}`}
                  onClick={() => switchCadSubView("model")}
                >
                  {en ? "3D Model" : "Model 3D"}
                </button>
                <button
                  className={`btn btn-sm ${activeTab.cadSubView === "layout" ? "active" : ""}`}
                  onClick={() => switchCadSubView("layout")}
                >
                  {en ? "2D Drawing" : "Ban ve TCVN"}
                </button>
              </div>
              <div className="ribbon-label">{en ? "Workspace" : "Khong gian"}</div>
            </div>

            {activeTab.cadSubView === "model" ? (
              <>
                <div className="ribbon-group">
                  <div className="ribbon-btns">
                    <button
                      className={`btn btn-sm ${cadStyle === "shaded_edges" ? "active" : ""}`}
                      onClick={() => setCadStyle("shaded_edges")}
                    >
                      {en ? "Shaded + Edges" : "Shaded + Net"}
                    </button>
                    <button
                      className={`btn btn-sm ${cadStyle === "shaded" ? "active" : ""}`}
                      onClick={() => setCadStyle("shaded")}
                    >
                      {en ? "Monochrome" : "Don sac"}
                    </button>
                    <button
                      className={`btn btn-sm ${cadStyle === "wireframe" ? "active" : ""}`}
                      onClick={() => setCadStyle("wireframe")}
                    >
                      {en ? "Wireframe" : "Khung day"}
                    </button>
                    <button className="btn btn-sm" onClick={() => setCadLightBg(!cadLightBg)}>
                      {cadLightBg ? (en ? "Dark Bg" : "Nen toi") : en ? "Light Bg" : "Nen sang"}
                    </button>
                    <button
                      className={`btn btn-sm ${cadInspectMode ? "active" : ""}`}
                      onClick={() => setCadInspectMode((v) => !v)}
                      title={
                        en
                          ? "Hover 3D model to highlight part in tree; click part to hide/show"
                          : "Lia chuot len model de sang ten chi tiet trong bang; click de an/hien"
                      }
                    >
                      {en ? "Part Inspect" : "Nhan dien CT"}
                    </button>
                  </div>
                  <div className="ribbon-label">{en ? "CAD Display" : "Hien thi CAD"}</div>
                </div>

                <div className="ribbon-group">
                  <div className="ribbon-btns">
                    {(["front", "top", "left", "iso"] as CadCameraPreset[]).map((pr) => (
                      <button
                        key={pr}
                        className="btn btn-sm"
                        onClick={() => setCadCam({ preset: pr, seq: cadCam.seq + 1 })}
                      >
                        {en
                          ? pr === "front"
                            ? "Front"
                            : pr === "top"
                            ? "Top"
                            : pr === "left"
                            ? "Side"
                            : "Iso"
                          : pr === "front"
                          ? "Dung"
                          : pr === "top"
                          ? "Bang"
                          : pr === "left"
                          ? "Canh"
                          : "Truc do"}
                      </button>
                    ))}
                  </div>
                  <div className="ribbon-label">{en ? "Camera" : "Goc chieu"}</div>
                </div>

                <div className="ribbon-group">
                  <div className="ribbon-btns">
                    <button
                      className={`btn btn-sm ${activeTab.drawingConfig.section_enabled ? "active" : ""}`}
                      onClick={() =>
                        updateDrawingCfg({ section_enabled: !activeTab.drawingConfig.section_enabled })
                      }
                    >
                      {en ? "3D Section" : "Mat cat 3D"}
                    </button>
                    {(["x", "y", "z"] as SectionAxis[]).map((ax) => (
                      <button
                        key={ax}
                        className={`btn btn-sm ${
                          activeTab.drawingConfig.section_enabled && activeTab.drawingConfig.section_axis === ax
                            ? "active"
                            : ""
                        }`}
                        onClick={() => updateDrawingCfg({ section_enabled: true, section_axis: ax })}
                      >
                        {ax.toUpperCase()}
                      </button>
                    ))}
                    <input
                      type="range"
                      min={0.05}
                      max={0.95}
                      step={0.01}
                      value={activeTab.drawingConfig.section_ratio}
                      onChange={(e) =>
                        updateDrawingCfg({ section_ratio: parseFloat(e.target.value), section_enabled: true })
                      }
                      style={{ width: 84 }}
                    />
                  </div>
                  <div className="ribbon-label">{en ? "Section Plane" : "Cat mat phang"}</div>
                </div>
              </>
            ) : (
              <>
                <div className="ribbon-group">
                  <div className="ribbon-btns">
                    {(
                      [
                        ["pan", en ? "Pan" : "Di chuyen"],
                        ["dim", en ? "2-Pt Dim" : "Do 2 diem"],
                        ["datum", "Datum ▼"],
                        ["gdt", "GD&T"],
                        ["feature", en ? "DFM / Ra" : "Gia cong / Ra"],
                        ["balloon", en ? "BOM #" : "So BOM"],
                      ] as [DrawingTool, string][]
                    ).map(([tool, lbl]) => (
                      <button
                        key={tool}
                        className={`btn btn-sm ${activeTool === tool ? "active" : ""}`}
                        onClick={() => setActiveTool(tool)}
                      >
                        {lbl}
                      </button>
                    ))}
                    <button
                      className="btn btn-sm"
                      onClick={handleUndoAnnotation}
                      title={en ? "Undo last annotation" : "Hoan tac ghi chu cuoi"}
                    >
                      {en ? "Undo" : "Hoan tac"}
                    </button>
                  </div>
                  <div className="ribbon-label">{en ? "ISO 1101 / DFM Annotations" : "Cong cu ghi chu ISO 1101 / TCVN"}</div>
                </div>

                {activeTool === "datum" && (
                  <div className="ribbon-group">
                    <div className="ribbon-btns">
                      <span style={{ fontSize: 11 }}>{en ? "Datum:" : "Chuan:"}</span>
                      <input
                        className="ribbon-input"
                        style={{ width: 34, textAlign: "center" }}
                        value={datumLetter}
                        maxLength={2}
                        onChange={(e) => setDatumLetter(e.target.value.toUpperCase())}
                      />
                    </div>
                    <div className="ribbon-label">{en ? "Datum Label" : "Tham so Datum"}</div>
                  </div>
                )}

                {activeTool === "gdt" && (
                  <div className="ribbon-group">
                    <div className="ribbon-btns">
                      <select
                        className="ribbon-input"
                        value={gdtSym}
                        onChange={(e) => {
                          const s = e.target.value as GdtSymbol;
                          setGdtSym(s);
                          const m = GDT_OPTIONS.find((x) => x.value === s);
                          if (m && !m.allowsDia) setGdtDia(false);
                        }}
                      >
                        {GDT_OPTIONS.map((o) => (
                          <option key={o.value} value={o.value}>
                            {en ? o.en : o.vi}
                          </option>
                        ))}
                      </select>
                      <input
                        className="ribbon-input"
                        style={{ width: 52 }}
                        value={gdtTol}
                        onChange={(e) => setGdtTol(e.target.value)}
                        title={en ? "Tolerance value (mm)" : "Tri so dung sai (mm)"}
                      />
                      <label
                        style={{ fontSize: 11, opacity: activeGdtMeta.allowsDia ? 1 : 0.4 }}
                        title={
                          activeGdtMeta.allowsDia
                            ? en
                              ? "Cylindrical tolerance zone Ø"
                              : "Dung sai mien tru Ø"
                            : en
                            ? "ISO 1101: Ø is forbidden for runout, circularity, cylindricity, and flatness"
                            : "ISO 1101: Khong dung Ø cho do dao / do tron / do phang"
                        }
                      >
                        <input
                          type="checkbox"
                          disabled={!activeGdtMeta.allowsDia}
                          checked={activeGdtMeta.allowsDia && gdtDia}
                          onChange={(e) => setGdtDia(e.target.checked)}
                        />{" "}
                        Ø
                      </label>
                      <input
                        className="ribbon-input"
                        style={{ width: 44 }}
                        value={gdtDatums}
                        onChange={(e) => setGdtDatums(e.target.value)}
                        placeholder="A,B"
                        title={en ? "Referenced Datums (comma-separated)" : "Cac chuan Datum (cach nhau dau phay)"}
                      />
                    </div>
                    <div className="ribbon-label">{en ? "GD&T Frame (ISO 1101)" : "Khung GD&T ISO 1101"}</div>
                  </div>
                )}

                {activeTool === "feature" && (
                  <div className="ribbon-group">
                    <div className="ribbon-btns">
                      <select
                        className="ribbon-input"
                        value={featKind}
                        onChange={(e) => {
                          const k = e.target.value;
                          setFeatKind(k);
                          const p = FEATURE_PRESETS.find((x) => x.kind === k);
                          if (p) setFeatText(p.sample);
                        }}
                      >
                        {FEATURE_PRESETS.map((p) => (
                          <option key={p.kind} value={p.kind}>
                            {en ? p.en : p.vi}
                          </option>
                        ))}
                      </select>
                      <input
                        className="ribbon-input"
                        style={{ width: 120 }}
                        value={featText}
                        onChange={(e) => setFeatText(e.target.value)}
                      />
                    </div>
                    <div className="ribbon-label">{en ? "Machining / Ra" : "Gia cong / Ra"}</div>
                  </div>
                )}

                {activeTool === "balloon" && (
                  <div className="ribbon-group">
                    <div className="ribbon-btns">
                      <span style={{ fontSize: 11 }}>{en ? "BOM Item #:" : "TT BOM #:"}</span>
                      <input
                        type="number"
                        min={1}
                        className="ribbon-input"
                        style={{ width: 48 }}
                        value={balloonId}
                        onChange={(e) => setBalloonId(Math.max(1, parseInt(e.target.value || "1", 10)))}
                      />
                    </div>
                    <div className="ribbon-label">{en ? "BOM Balloon" : "Danh so BOM"}</div>
                  </div>
                )}
              </>
            )}

            <div className="ribbon-group">
              <div className="ribbon-btns">
                {(() => {
                  const cadOverlapBlocked =
                    activeTab.mode === "cad" &&
                    activeTab.cadInterference &&
                    !activeTab.cadInterference.passed;
                  const blockTip = cadOverlapBlocked
                    ? en
                      ? "BLOCKED: Fix CAD layer overlap / solid interference before exporting for manufacturing"
                      : "BI CAM: Phai sua het loi chong chat layer / giao cat khoi truoc khi xuat gui xuong"
                    : undefined;
                  return (
                    <>
                      <button
                        className="btn btn-sm primary"
                        disabled={cadOverlapBlocked}
                        title={blockTip}
                        onClick={() => handleExportDrawing("svg")}
                      >
                        {en ? "Export SVG" : "Xuat SVG"}
                      </button>
                      <button
                        className="btn btn-sm"
                        disabled={cadOverlapBlocked}
                        title={blockTip}
                        onClick={() => handleExportDrawing("pdf")}
                      >
                        {en ? "Export PDF" : "Xuat PDF"}
                      </button>
                      <button
                        className="btn btn-sm"
                        disabled={cadOverlapBlocked}
                        title={blockTip}
                        onClick={() => handleExportDrawing("dxf")}
                      >
                        {en ? "Export DXF" : "Xuat DXF"}
                      </button>
                      <button
                        className="btn btn-sm"
                        disabled={cadOverlapBlocked}
                        onClick={() => handleBatchExport("svg")}
                        title={
                          blockTip ||
                          (en
                            ? "Batch export Assembly + all isolated part sheets (SVG)"
                            : "Xuat tron bo to lap + toan bo to chi tiet rieng (SVG)")
                        }
                      >
                        {en ? "Batch SVG" : "Tron bo SVG"}
                      </button>
                      <button
                        className="btn btn-sm"
                        disabled={cadOverlapBlocked}
                        onClick={() => handleBatchExport("pdf")}
                        title={
                          blockTip ||
                          (en
                            ? "Batch export Assembly + all isolated part sheets (PDF)"
                            : "Xuat tron bo to lap + toan bo to chi tiet rieng (PDF)")
                        }
                      >
                        {en ? "Batch PDF" : "Tron bo PDF"}
                      </button>
                      <button
                        className="btn btn-sm"
                        disabled={cadOverlapBlocked}
                        title={blockTip}
                        onClick={handleExportStep}
                      >
                        STEP
                      </button>
                    </>
                  );
                })()}
              </div>
              <div
                className="ribbon-label"
                style={
                  activeTab.mode === "cad" && activeTab.cadInterference && !activeTab.cadInterference.passed
                    ? { color: "#f87171", fontWeight: 700 }
                    : undefined
                }
              >
                {activeTab.mode === "cad" && activeTab.cadInterference && !activeTab.cadInterference.passed
                  ? en
                    ? "EXPORT LOCKED (OVERLAP!)"
                    : "KHOA XUAT (CHONG LAYER!)"
                  : en
                    ? "Manufacturing Export"
                    : "Xuat ho so che tao"}
              </div>
            </div>
          </div>

          {activeTab.mode === "cad" && activeTab.cadInterference && !activeTab.cadInterference.passed && (
            <div
              style={{
                background: "#450a0a",
                borderBottom: "2px solid #ef4444",
                color: "#fecaca",
                padding: "8px 14px",
                fontSize: 12,
                display: "flex",
                flexDirection: "column",
                gap: 4,
              }}
            >
              <div style={{ fontWeight: 800, color: "#fca5a5", letterSpacing: 0.3 }}>
                {en
                  ? `CRITICAL CAD MANUFACTURING ERROR: ${activeTab.cadInterference.violations.length} LAYER OVERLAP / SOLID INTERFERENCE VIOLATION(S) — ALL CAD EXPORTS BLOCKED`
                  : `LOI NANG CHE TAO CAD: PHAT HIEN ${activeTab.cadInterference.violations.length} LOI CHONG CHAT LAYER / GIAO CAT KHOI — CAM XUAT RA XUONG`}
              </div>
              {activeTab.cadInterference.violations.slice(0, 6).map((v, idx) => (
                <div key={idx} style={{ fontFamily: "monospace", fontSize: 11, color: "#fee2e2" }}>
                  • [{v.kind.toUpperCase()}] <b>{v.part_a}</b> ↔ <b>{v.part_b}</b> @ (
                  {v.witness_point[0].toFixed(2)}, {v.witness_point[1].toFixed(2)}, {v.witness_point[2].toFixed(2)} mm) —
                  overlap ≈ {v.overlap_extent.toFixed(2)} mm
                </div>
              ))}
            </div>
          )}

          <div className="workspace">
            <div className="viewport-area">
              {activeTab.cadSubView === "model" ? (
                <CadViewport3D
                  glbBase64={activeTab.glbBase64}
                  displayStyle={cadStyle}
                  lightBg={cadLightBg}
                  showGrid={cadGrid}
                  cameraPreset={cadCam}
                  sectionEnabled={activeTab.drawingConfig.section_enabled}
                  sectionAxis={activeTab.drawingConfig.section_axis}
                  sectionRatio={activeTab.drawingConfig.section_ratio}
                  hiddenParts={hiddenCadParts}
                  partNames={activeTab.stats.parts.map((p) => p.name)}
                  inspectMode={cadInspectMode}
                  hoveredPart={hoveredCadPart}
                  inspectHint={
                    hoveredCadPart
                      ? en
                        ? "Click to hide"
                        : "Click de an"
                      : en
                      ? "Part Inspect: hover model to identify, click to hide"
                      : "Che do nhan dien: lia chuot de xem ten, click de an"
                  }
                  onCoords={setCadCoords}
                  onHoverPart={(name) => {
                    hoverSourceRef.current = "3d";
                    setHoveredCadPart(name);
                  }}
                  onTogglePart={toggleCadPart}
                />
              ) : (
                <TcvnDrawingLayout
                  drawing={activeTab.drawingOutput}
                  loading={drawingBusy}
                  lang={lang}
                  activeTool={activeTool}
                  toolHint={
                    activeTool === "datum"
                      ? en
                        ? `Click surface or snap point to anchor Datum [${datumLetter}]`
                        : `Click len be mat hoac diem bat dinh de gan chuan Datum [${datumLetter}]`
                      : activeTool === "gdt"
                      ? en
                        ? `Click controlled surface to anchor GD&T (${activeGdtMeta.en} ${gdtTol})`
                        : `Click len be mat can kiem soat de gan khung GD&T (${activeGdtMeta.vi} ${gdtTol})`
                      : activeTool === "feature"
                      ? en
                        ? `Click edge / surface to attach callout (${featText})`
                        : `Click len mep / be mat de gan ky hieu gia cong (${featText})`
                      : activeTool === "balloon"
                      ? en
                        ? `Click part on assembly to attach BOM Balloon #${balloonId}`
                        : `Click len chi tiet de danh so BOM TT #${balloonId}`
                      : undefined
                  }
                  onAddDimension={handleAddDimension}
                  onPlaceAnnotation={handlePlaceAnnotation}
                />
              )}
            </div>

            {/* CAD Right Inspector */}
            <div className="side-panel">
              {/* 1. Multi-Sheet Part Isolation */}
              <div className="panel-sec">
                <h4>
                  {en
                    ? `Sheet Scope (Sheet ${activeTab.drawingConfig.sheet_label})`
                    : `Pham vi to ve (To ${activeTab.drawingConfig.sheet_label})`}
                </h4>
                <div className="form-row">
                  <select
                    value={activeTab.drawingConfig.part_filter || ""}
                    onChange={(e) => handleSelectPartScope(e.target.value)}
                  >
                    <option value="">
                      {en
                        ? `Full Assembly (1/${1 + activeTab.stats.parts.length})`
                        : `Toan cum lap (Assembly — 1/${1 + activeTab.stats.parts.length})`}
                    </option>
                    {activeTab.stats.parts.map((p, i) => (
                      <option key={`${p.name}-${i}`} value={p.name}>
                        {en ? `Isolate Part: ${p.name}` : `Chi tiet rieng: ${p.name}`}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              {/* 2. Live ISO 1101 & BOM QC Audit */}
              {qc && (
                <div className="panel-sec">
                  <h4>
                    {en ? "ISO 1101 & BOM QC Audit" : "Kiem tra QC ISO 1101 & BOM"}{" "}
                    <span className={`qc-badge ${qc.warnings.length === 0 ? "qc-pass" : "qc-warn"}`}>
                      {qc.warnings.length === 0
                        ? en
                          ? "QC PASS"
                          : "DAT QC"
                        : `${qc.warnings.length} ${en ? "WARN" : "CANH BAO"}`}
                    </span>
                  </h4>
                  {qc.bom_total > 0 && (
                    <div className="form-row" style={{ fontSize: 11 }}>
                      <span>{en ? "BOM Balloon Coverage:" : "Do phu BOM-Balloon:"}</span>
                      <strong>
                        {qc.bom_covered} / {qc.bom_total}
                      </strong>
                    </div>
                  )}
                  {qc.warnings.length === 0 ? (
                    <div style={{ fontSize: 11, color: "#86efac" }}>
                      {en
                        ? "Zero ISO 1101 violations or missing BOM balloons detected."
                        : "Khong phat hien loi ISO 1101 hoac thieu danh so BOM."}
                    </div>
                  ) : (
                    <ul className="qc-list">
                      {qc.warnings.map((w, i) => (
                        <li key={i}>{w}</li>
                      ))}
                    </ul>
                  )}
                </div>
              )}

              {/* 3. Generalized Inspection Spec Tables */}
              <div className="panel-sec">
                <h4>
                  {en
                    ? `Inspection Spec Tables (${activeTab.drawingConfig.spec_tables.length})`
                    : `Bang thong so kiem tra (${activeTab.drawingConfig.spec_tables.length})`}
                </h4>
                <div className="ribbon-btns" style={{ flexWrap: "wrap", marginBottom: 6 }}>
                  <button className="btn btn-sm" onClick={() => handleAddSpecPreset("gear")}>
                    {en ? "+ Gear QC" : "+ Banh rang"}
                  </button>
                  <button className="btn btn-sm" onClick={() => handleAddSpecPreset("shaft")}>
                    {en ? "+ Shaft/Key" : "+ Truc/Then"}
                  </button>
                  <button className="btn btn-sm" onClick={() => handleAddSpecPreset("heat")}>
                    {en ? "+ Heat Treat" : "+ Nhiet luyen"}
                  </button>
                </div>
                {activeTab.drawingConfig.spec_tables.map((tb, idx) => (
                  <div key={idx} className="outliner-item" style={{ marginBottom: 3 }}>
                    <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                      {tb.title} ({tb.rows.length} {en ? "rows" : "dong"})
                    </span>
                    <span
                      style={{ color: "#f87171", paddingLeft: 6 }}
                      onClick={() =>
                        updateDrawingCfg({
                          spec_tables: activeTab.drawingConfig.spec_tables.filter((_, i) => i !== idx),
                        })
                      }
                    >
                      ×
                    </span>
                  </div>
                ))}
              </div>

              {/* 4. Sheet Settings */}
              <div className="panel-sec">
                <h4>{en ? "Drawing Sheet Settings" : "Thiet lap Ban ve TCVN"}</h4>
                <div className="form-row">
                  <label>{en ? "Paper" : "Kho giay"}</label>
                  <select
                    value={activeTab.drawingConfig.paper}
                    onChange={(e) => updateDrawingCfg({ paper: e.target.value as PaperSize })}
                  >
                    <option value="A4">A4 (297×210)</option>
                    <option value="A3">A3 (420×297)</option>
                    <option value="A2">A2 (594×420)</option>
                    <option value="A1">A1 (841×594)</option>
                  </select>
                </div>
                <div className="form-row">
                  <label>{en ? "Scale" : "Ti le TCVN"}</label>
                  <select
                    value={activeTab.drawingConfig.scale}
                    onChange={(e) => updateDrawingCfg({ scale: e.target.value })}
                  >
                    {TCVN_SCALES.map((s) => (
                      <option key={s} value={s}>
                        {s === "auto" ? (en ? "Auto (Standard)" : "Tu dong chuan TCVN") : s}
                      </option>
                    ))}
                  </select>
                </div>
                <div className="form-row">
                  <label>
                    <input
                      type="checkbox"
                      checked={activeTab.drawingConfig.show_hidden}
                      onChange={(e) => updateDrawingCfg({ show_hidden: e.target.checked })}
                    />{" "}
                    {en ? "Hidden Lines" : "Net khuat"}
                  </label>
                  <label>
                    <input
                      type="checkbox"
                      checked={activeTab.drawingConfig.show_bom}
                      onChange={(e) => updateDrawingCfg({ show_bom: e.target.checked })}
                    />{" "}
                    {en ? "BOM Table" : "Bang BOM"}
                  </label>
                </div>
                <div className="form-row">
                  <label>
                    <input
                      type="checkbox"
                      checked={activeTab.drawingConfig.section_enabled}
                      onChange={(e) => updateDrawingCfg({ section_enabled: e.target.checked })}
                    />{" "}
                    {en ? "Section Hatch" : "Mat cat 45°"}
                  </label>
                  <select
                    value={activeTab.drawingConfig.section_axis}
                    onChange={(e) => updateDrawingCfg({ section_axis: e.target.value as SectionAxis })}
                    style={{ maxWidth: 74 }}
                  >
                    <option value="x">{en ? "Sec X" : "Cat X"}</option>
                    <option value="y">{en ? "Sec Y" : "Cat Y"}</option>
                    <option value="z">{en ? "Sec Z" : "Cat Z"}</option>
                  </select>
                </div>
                {activeTab.drawingConfig.section_enabled && (
                  <div className="form-row">
                    <label>
                      {en ? "Offset" : "Vi tri"} ({Math.round(activeTab.drawingConfig.section_ratio * 100)}%)
                    </label>
                    <input
                      type="range"
                      min={0.05}
                      max={0.95}
                      step={0.02}
                      value={activeTab.drawingConfig.section_ratio}
                      onChange={(e) => updateDrawingCfg({ section_ratio: parseFloat(e.target.value) })}
                    />
                  </div>
                )}
              </div>

              {/* 5. Title Block */}
              <div className="panel-sec">
                <h4>{en ? "Title Block Metadata" : "Khung ten TCVN 7285"}</h4>
                <div className="form-row">
                  <label>{en ? "Title" : "Ten BV"}</label>
                  <input
                    type="text"
                    value={activeTab.drawingConfig.title}
                    onChange={(e) => updateDrawingCfg({ title: e.target.value })}
                  />
                </div>
                <div className="form-row">
                  <label>{en ? "Dwg No." : "Ky hieu"}</label>
                  <input
                    type="text"
                    value={activeTab.drawingConfig.drawing_no}
                    onChange={(e) => updateDrawingCfg({ drawing_no: e.target.value })}
                  />
                </div>
                <div className="form-row">
                  <label>{en ? "Material" : "Vat lieu"}</label>
                  <input
                    type="text"
                    value={activeTab.drawingConfig.material}
                    onChange={(e) => updateDrawingCfg({ material: e.target.value })}
                  />
                </div>
                <div className="form-row">
                  <label>{en ? "Mass" : "Khoi luong"}</label>
                  <input
                    type="text"
                    value={activeTab.drawingConfig.mass_text}
                    onChange={(e) => updateDrawingCfg({ mass_text: e.target.value })}
                  />
                </div>
                <div className="form-row">
                  <label>{en ? "Drawn By" : "Nguoi ve"}</label>
                  <input
                    type="text"
                    value={activeTab.drawingConfig.designer}
                    onChange={(e) => updateDrawingCfg({ designer: e.target.value })}
                  />
                </div>
              </div>

              {/* 6. Parts Outliner */}
              <div className="panel-sec">
                <div className="panel-sec-hdr">
                  <h4>
                    {en ? `Parts Tree (${activeTab.stats.parts.length})` : `Cay chi tiet (${activeTab.stats.parts.length})`}
                  </h4>
                  <div style={{ display: "flex", gap: 4 }}>
                    <button
                      className={`panel-mini-btn ${cadInspectMode ? "active" : ""}`}
                      onClick={() => setCadInspectMode((v) => !v)}
                      title={
                        en
                          ? "Hover 3D model to highlight part; click part to hide/show"
                          : "Bat/tat che do nhan dien chi tiết (lia chuot sang bang, click an/hien)"
                      }
                    >
                      {en ? "Inspect" : "Nhan dien"}
                    </button>
                    {hiddenCadParts.size > 0 && (
                      <button
                        className="panel-mini-btn"
                        onClick={() => setHiddenCadParts(new Set())}
                        title={en ? "Show all hidden parts" : "Hien lai tat ca chi tiet da an"}
                      >
                        {en ? "Show all" : "Hien het"}
                      </button>
                    )}
                  </div>
                </div>
                <div className="outliner-list">
                  {activeTab.stats.parts.map((p, idx) => {
                    const hid = hiddenCadParts.has(p.name);
                    const isHovered = cadInspectMode && hoveredCadPart === p.name;
                    return (
                      <div
                        key={`${p.name}-${idx}`}
                        ref={(el) => {
                          outlinerRowRefs.current[p.name] = el;
                        }}
                        className={`outliner-item ${hid ? "hidden-node" : ""} ${isHovered ? "hovered-part" : ""}`}
                        onMouseEnter={() => {
                          if (!cadInspectMode) return;
                          hoverSourceRef.current = "tree";
                          setHoveredCadPart(p.name);
                        }}
                        onMouseLeave={() => {
                          if (!cadInspectMode) return;
                          hoverSourceRef.current = "tree";
                          setHoveredCadPart((cur) => (cur === p.name ? null : cur));
                        }}
                        onClick={() => toggleCadPart(p.name)}
                      >
                        <span style={{ overflow: "hidden", textOverflow: "ellipsis" }}>{p.name}</span>
                        <span>{hid ? (en ? "HIDE" : "AN") : en ? "SHOW" : "HIEN"}</span>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>

          {/* AutoCAD Bottom Model | Layout & Status Bar */}
          <div className="cad-statusbar">
            <div className="layout-tabs">
              <button
                className={`layout-tab ${activeTab.cadSubView === "model" ? "active" : ""}`}
                onClick={() => switchCadSubView("model")}
              >
                Model
              </button>
              <button
                className={`layout-tab ${activeTab.cadSubView === "layout" ? "active" : ""}`}
                onClick={() => switchCadSubView("layout")}
              >
                {en ? "Layout1 (2D Sheet)" : "Layout1 (TCVN)"}
              </button>
            </div>
            <div className="status-right">
              <span>
                {cadCoords[0].toFixed(1)}, {cadCoords[1].toFixed(1)}, {cadCoords[2].toFixed(1)} mm
              </span>
              <span>
                {en ? "Scale" : "Ti le"}: {activeTab.drawingOutput?.scale_label || activeTab.drawingConfig.scale}
              </span>
              <span>
                {en ? "Paper" : "Kho"}: {activeTab.drawingConfig.paper}
              </span>
              <span>
                {en ? "Sheet" : "To"}: {activeTab.drawingConfig.sheet_label}
              </span>
              <span style={{ cursor: "pointer" }} onClick={() => setCadGrid(!cadGrid)}>
                GRID: {cadGrid ? "ON" : "OFF"}
              </span>
            </div>
          </div>
        </>
      )}

      {/* MODE 2: UNREAL ENGINE 5 GAME MODEL INSPECTOR & ASSEMBLE COMPOSER */}
      {activeTab && activeTab.mode === "game" && (
        <div className="workspace">
          <GameViewportUE5
            key={activeTab.id}
            glbBase64={activeTab.glbBase64}
            stats={activeTab.stats}
            hdris={hdris}
            lang={lang}
            subView={activeTab.gameSubView}
            defaultTitle={activeTab.fileName}
            onChangeSubView={(v) => updateActiveTab((t) => ({ ...t, gameSubView: v }))}
            onRegisterDropHandler={registerAssembleDropHandler}
            onNotify={notify}
          />
        </div>
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
