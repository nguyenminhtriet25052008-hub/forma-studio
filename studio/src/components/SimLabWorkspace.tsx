import React, { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import {
  DynamicBodyPose,
  NodePose,
  SimLabViewport3D,
  SpawnableMeshBundle,
  UltrasonicRaySample,
} from "./SimLabViewport3D";
import { SimOscilloscope, TelemetryPoint } from "./SimOscilloscope";
import type { CadInterferenceReport } from "../types";
import type { McuPeripheralConfig, McuStepResult, PinBusIn, PinBusOut } from "../sim/mcuAdapter";
import { parseWokwiDiagram, WokwiPinSummary } from "../sim/wokwiImporter";

interface SimExampleEntry {
  name: string;
  path: string;
  description: string;
}

interface SimStepOutput {
  sim_time_s: number;
  pin_in: PinBusIn;
  node_poses: NodePose[];
  dynamic_bodies: DynamicBodyPose[];
  ultrasonic_rays: UltrasonicRaySample[];
  electrical: {
    rail_voltages: Record<string, number>;
    rail_currents_a: Record<string, number>;
    rail_overcurrent: Record<string, boolean>;
    driver_power_loss_w: Record<string, number>;
    driver_modes: Record<string, string>;
    solenoid_locked: Record<string, boolean>;
    adc_volts: Record<string, number>;
    adc_10bit: Record<string, number>;
    led_states: Record<string, boolean>;
  };
  mechanics: {
    motor_current_a: Record<string, number>;
    motor_rpm: Record<string, number>;
    motor_torque_nm: Record<string, number>;
    motor_stalled: Record<string, boolean>;
    leadscrews: Record<
      string,
      {
        id: string;
        lead_angle_deg: number;
        efficiency: number;
        self_locking: boolean;
        axial_force_n: number;
        linear_vel_mms: number;
        locked_by_solenoid: boolean;
      }
    >;
  };
  telemetry: TelemetryPoint;
  cad_interference?: CadInterferenceReport;
}

interface SimLoadedProject {
  session_id: string;
  project_path: string;
  project: any;
  model_glb_base64: string;
  spawnable_meshes: Record<string, SpawnableMeshBundle>;
  sketch_source: string;
  hex_text: string | null;
  wokwi_diagram_text: string | null;
  initial_step: SimStepOutput;
  cad_interference: CadInterferenceReport;
}

interface CompileResult {
  ok: boolean;
  hex: string | null;
  stdout: string;
  stderr: string;
}

interface Props {
  en: boolean;
  initialProjectPath?: string | null;
  onNotify: (msg: string) => void;
}

export const SimLabWorkspace: React.FC<Props> = ({ en, initialProjectPath, onNotify }) => {
  const [examples, setExamples] = useState<SimExampleEntry[]>([]);
  const [loaded, setLoaded] = useState<SimLoadedProject | null>(null);
  const [stepOut, setStepOut] = useState<SimStepOutput | null>(null);
  const [pinOut, setPinOut] = useState<PinBusOut>({
    digital: {},
    pwm_duty: {},
    pwm_freq_hz: {},
    buzzer_hz: 0,
    lcd_lines: ["FORMA SIM LAB   ", "Ready to run... "],
  });
  const [running, setRunning] = useState(false);
  const [speedMul, setSpeedMul] = useState<number>(1);
  const [xrayHousing, setXrayHousing] = useState(true);
  const [showRays, setShowRays] = useState(true);
  const [doorOpen, setDoorOpen] = useState(false);
  const [screwEff, setScrewEff] = useState(0.45);
  const [samples, setSamples] = useState<TelemetryPoint[]>([]);
  const [cadOverlap, setCadOverlap] = useState<CadInterferenceReport | null>(null);

  // Right inspector tabs: code | serial | pins
  const [rightTab, setRightTab] = useState<"code" | "serial" | "pins">("serial");
  const [sketchCode, setSketchCode] = useState("");
  const [compiling, setCompiling] = useState(false);
  const [compileLog, setCompileLog] = useState("");
  const [serialLog, setSerialLog] = useState("");
  const [mcuReady, setMcuReady] = useState(false);
  const [wokwiPins, setWokwiPins] = useState<WokwiPinSummary[]>([]);

  // Web Worker RPC bridge for 16 MHz avr8js
  const workerRef = useRef<Worker | null>(null);
  const reqIdRef = useRef(1);
  const pendingRef = useRef<Map<number, { resolve: (v: any) => void; reject: (e: any) => void }>>(
    new Map()
  );
  const runningRef = useRef(false);
  const speedRef = useRef(1);
  const lastPinInRef = useRef<PinBusIn>({
    digital: {},
    analog_v: {},
    adc_10bit: {},
    ultrasonic_cm: {},
  });
  const sessionIdRef = useRef<string | null>(null);
  const steppingRef = useRef(false);

  runningRef.current = running;
  speedRef.current = speedMul;

  const callWorker = useCallback((payload: any): Promise<any> => {
    return new Promise((resolve, reject) => {
      const w = workerRef.current;
      if (!w) {
        reject(new Error("MCU Worker not initialized"));
        return;
      }
      const id = reqIdRef.current++;
      pendingRef.current.set(id, { resolve, reject });
      w.postMessage({ id, ...payload });
    });
  }, []);

  // Spawn avr8js Web Worker once
  useEffect(() => {
    const w = new Worker(new URL("../sim/avrWorker.ts", import.meta.url), { type: "module" });
    w.onmessage = (ev: MessageEvent) => {
      const { id, ok, result, error } = ev.data;
      const p = pendingRef.current.get(id);
      if (!p) return;
      pendingRef.current.delete(id);
      if (ok) p.resolve(result);
      else p.reject(new Error(error));
    };
    workerRef.current = w;
    return () => {
      w.terminate();
      workerRef.current = null;
    };
  }, []);

  // List bundled examples from C:\FormaStudio\examples
  useEffect(() => {
    invoke<SimExampleEntry[]>("sim_list_examples")
      .then(setExamples)
      .catch(() => {});
  }, []);

  const buildPeripheralConfig = (proj: any): McuPeripheralConfig => {
    const ultrasonic: { id: string; pinTrig: string; pinEcho: string }[] = [];
    for (const s of proj?.sensors ?? []) {
      if (s.kind === "ultrasonic_cone") {
        ultrasonic.push({ id: s.id, pinTrig: s.pin_trig, pinEcho: s.pin_echo });
      }
    }
    let buzzerPin: string | undefined;
    let lcdI2cAddr = 0x27;
    for (const c of proj?.circuit?.components ?? []) {
      if (c.kind === "buzzer") buzzerPin = c.pin;
      if (c.kind === "lcd1602_i2c" && c.address) lcdI2cAddr = c.address;
    }
    return { ultrasonic, buzzerPin, lcdI2cAddr };
  };

  const flashHexToWorker = useCallback(
    async (hex: string, proj: any) => {
      const periph = buildPeripheralConfig(proj);
      await callWorker({ cmd: "load", hex, peripherals: periph });
      setMcuReady(true);
    },
    [callWorker]
  );

  const loadProjectPath = useCallback(
    async (path: string) => {
      setRunning(false);
      setMcuReady(false);
      try {
        const res = await invoke<SimLoadedProject>("sim_load_project", { path });
        setLoaded(res);
        setStepOut(res.initial_step);
        lastPinInRef.current = res.initial_step.pin_in;
        sessionIdRef.current = res.session_id;
        setSketchCode(res.sketch_source);
        setSerialLog("");
        setCompileLog("");
        setDoorOpen(false);
        setSamples([res.initial_step.telemetry]);
        setCadOverlap(res.cad_interference ?? res.initial_step.cad_interference ?? null);
        if (res.cad_interference && !res.cad_interference.passed) {
          onNotify(
            en
              ? `CRITICAL CAD OVERLAP: ${res.cad_interference.violations.length} violation(s) at rest — Sim blocked!`
              : `LOI NANG CAD: Phat hien ${res.cad_interference.violations.length} loi chong chat layer o tu the tinh — Cam chay mo phong!`
          );
        }

        const firstLs = res.project?.mechanics?.leadscrews?.[0];
        if (firstLs?.efficiency_override) setScrewEff(firstLs.efficiency_override);

        if (res.wokwi_diagram_text) {
          try {
            setWokwiPins(parseWokwiDiagram(res.wokwi_diagram_text));
          } catch {
            setWokwiPins([]);
          }
        } else {
          setWokwiPins([]);
        }

        if (res.hex_text) {
          await flashHexToWorker(res.hex_text, res.project);
          onNotify(
            en
              ? `Loaded ${res.project.name} (ATmega328P HEX ready)`
              : `Da nap ${res.project.name} (san sang chay AVR .hex that)`
          );
        } else if (res.sketch_source.trim().length > 0) {
          // Auto-compile .ino on first load if no precompiled .hex
          setCompiling(true);
          const comp = await invoke<CompileResult>("sim_compile_ino", {
            source: res.sketch_source,
            board: res.project?.mcu?.board || "arduino:avr:uno",
          });
          setCompiling(false);
          setCompileLog([comp.stdout, comp.stderr].filter(Boolean).join("\n"));
          if (comp.ok && comp.hex) {
            await flashHexToWorker(comp.hex, res.project);
            onNotify(en ? "Compiled & flashed Arduino sketch" : "Da bien dich & nap code Arduino thanh cong");
          } else {
            onNotify(en ? "Arduino compile failed — see Code tab" : "Bien dich Arduino loi — xem tab Code");
          }
        }
      } catch (err) {
        onNotify(`${en ? "Load Sim failed" : "Loi nap du an mo phong"}: ${String(err)}`);
      }
    },
    [en, flashHexToWorker, onNotify]
  );

  useEffect(() => {
    if (initialProjectPath) {
      loadProjectPath(initialProjectPath);
    }
  }, [initialProjectPath, loadProjectPath]);

  const handleOpenSimDialog = async () => {
    const sel = await open({
      multiple: false,
      filters: [{ name: "Forma Simulation Project", extensions: ["json"] }],
    });
    if (typeof sel === "string") {
      await loadProjectPath(sel);
    }
  };

  const handleCompileAndFlash = async () => {
    if (!loaded) return;
    setRunning(false);
    setCompiling(true);
    try {
      const comp = await invoke<CompileResult>("sim_compile_ino", {
        source: sketchCode,
        board: loaded.project?.mcu?.board || "arduino:avr:uno",
      });
      setCompileLog([comp.stdout, comp.stderr].filter(Boolean).join("\n"));
      if (comp.ok && comp.hex) {
        await flashHexToWorker(comp.hex, loaded.project);
        const resetOut = await invoke<SimStepOutput>("sim_reset", {
          sessionId: loaded.session_id,
        });
        setStepOut(resetOut);
        lastPinInRef.current = resetOut.pin_in;
        setSamples([resetOut.telemetry]);
        setSerialLog("");
        onNotify(en ? "Compiled & Flashed HEX to ATmega328P!" : "Da bien dich & nap .hex moi vao ATmega328P!");
      } else {
        onNotify(en ? "Compile error — check log" : "Loi bien dich — xem chi tiet trong tab Code");
      }
    } catch (err) {
      setCompileLog(String(err));
    } finally {
      setCompiling(false);
    }
  };

  const stepOnce = useCallback(
    async (dtMs: number) => {
      const sid = sessionIdRef.current;
      if (!sid || !mcuReady || steppingRef.current) return;
      steppingRef.current = true;
      try {
        const mcuRes = (await callWorker({
          cmd: "step",
          dtMs,
          input: lastPinInRef.current,
        })) as McuStepResult;

        if (mcuRes.serialChunk) {
          setSerialLog((prev) => (prev + mcuRes.serialChunk).slice(-12000));
        }
        setPinOut(mcuRes.pinOut);

        const nextOut = await invoke<SimStepOutput>("sim_step", {
          sessionId: sid,
          dtS: dtMs / 1000,
          pinOut: mcuRes.pinOut,
        });
        lastPinInRef.current = nextOut.pin_in;
        setStepOut(nextOut);
        if (nextOut.cad_interference) {
          setCadOverlap(nextOut.cad_interference);
          if (!nextOut.cad_interference.passed) {
            setRunning(false);
            const first = nextOut.cad_interference.violations[0];
            onNotify(
              en
                ? `CRITICAL CAD COLLISION E-STOP: ${first?.part_a} overlaps ${first?.part_b}!`
                : `DUNG KHAN CAP DO CHONG CHAT CAD: ${first?.part_a} dam xuyen ${first?.part_b}!`
            );
          }
        }
        setSamples((prev) => {
          const next = [...prev, nextOut.telemetry];
          return next.length > 360 ? next.slice(next.length - 360) : next;
        });
      } catch (err) {
        setRunning(false);
        onNotify(`Sim error: ${String(err)}`);
      } finally {
        steppingRef.current = false;
      }
    },
    [callWorker, mcuReady, onNotify]
  );

  // Main real-time co-simulation timer (30 Hz ticks x 33 ms simulated time -> smooth 1x real time!)
  useEffect(() => {
    if (!running || !mcuReady) return;
    let cancelled = false;
    const loop = async () => {
      while (!cancelled && runningRef.current) {
        const t0 = performance.now();
        const dtMs = 25 * speedRef.current;
        await stepOnce(dtMs);
        const elapsed = performance.now() - t0;
        const wait = Math.max(4, 25 - elapsed);
        await new Promise((r) => setTimeout(r, wait));
      }
    };
    loop();
    return () => {
      cancelled = true;
    };
  }, [running, mcuReady, stepOnce]);

  const sendInteraction = async (action: any, toastMsg?: string) => {
    if (!loaded) return;
    try {
      const nextOut = await invoke<SimStepOutput>("sim_interact", {
        sessionId: loaded.session_id,
        action,
      });
      lastPinInRef.current = nextOut.pin_in;
      setStepOut(nextOut);
      if (toastMsg) onNotify(toastMsg);
    } catch (err) {
      onNotify(String(err));
    }
  };

  const handleReset = async () => {
    if (!loaded) return;
    setRunning(false);
    await callWorker({ cmd: "reset" });
    const resetOut = await invoke<SimStepOutput>("sim_reset", { sessionId: loaded.session_id });
    lastPinInRef.current = resetOut.pin_in;
    setStepOut(resetOut);
    setCadOverlap(resetOut.cad_interference ?? null);
    setSamples([resetOut.telemetry]);
    setSerialLog("");
    setDoorOpen(false);
  };

  const hasCompactor = Boolean(loaded?.project?.physics3d?.compactor_bin);
  const firstLsKey = loaded?.project?.mechanics?.leadscrews?.[0]?.id;
  const firstLs = firstLsKey ? stepOut?.mechanics?.leadscrews?.[firstLsKey] : undefined;
  const ledStates = stepOut?.electrical?.led_states ?? {};

  return (
    <div style={{ display: "flex", flexDirection: "column", flex: 1, minHeight: 0 }}>
      {/* Sim Lab Toolbar */}
      <div
        style={{
          display: "flex",
          alignItems: "center",
          gap: 8,
          padding: "6px 10px",
          background: "#1c212b",
          borderBottom: "1px solid #2d333d",
          flexWrap: "wrap",
        }}
      >
        <button className="btn btn-sm primary" onClick={handleOpenSimDialog}>
          {en ? "Open .forma-sim.json" : "Mo .forma-sim.json"}
        </button>

        {examples.length > 0 && (
          <select
            className="btn btn-sm"
            style={{ background: "#232a36", color: "#e2e8f0" }}
            value={loaded?.project_path ?? ""}
            onChange={(e) => e.target.value && loadProjectPath(e.target.value)}
          >
            <option value="">
              {en ? "-- Quick Load Benchmark --" : "-- Nap nhanh Bai Mau --"}
            </option>
            {examples.map((ex) => (
              <option key={ex.path} value={ex.path}>
                {ex.name}
              </option>
            ))}
          </select>
        )}

        <div style={{ width: 1, height: 18, background: "#334155" }} />

        <button
          className={`btn btn-sm ${running ? "active-cad" : "primary"}`}
          disabled={!loaded || !mcuReady || (cadOverlap !== null && !cadOverlap.passed)}
          title={
            cadOverlap !== null && !cadOverlap.passed
              ? en
                ? "BLOCKED: Fix CAD overlap/collision or Reset before running"
                : "BI KHOA: Phat hien chong chat / va cham CAD — sua model hoac Reset"
              : undefined
          }
          onClick={() => setRunning((r) => !r)}
        >
          {running ? (en ? "⏸ Pause" : "⏸ Tam dung") : en ? "▶ Run Sim" : "▶ Chay Mo Phong"}
        </button>
        <button
          className="btn btn-sm"
          disabled={!loaded || !mcuReady || running}
          onClick={() => stepOnce(25)}
        >
          {en ? "⏭ Step 25ms" : "⏭ Buoc 25ms"}
        </button>
        <button className="btn btn-sm" disabled={!loaded} onClick={handleReset}>
          {en ? "↺ Reset" : "↺ Dat lai"}
        </button>

        <div className="mode-switch">
          {[0.5, 1, 2].map((sp) => (
            <button
              key={sp}
              className={speedMul === sp ? "active-cad" : ""}
              onClick={() => setSpeedMul(sp)}
            >
              {sp}x
            </button>
          ))}
        </div>

        <button
          className={`btn btn-sm ${xrayHousing ? "active-cad" : ""}`}
          onClick={() => setXrayHousing((v) => !v)}
        >
          {en ? "X-Ray Housing" : "Vo Trong Suot"}
        </button>
        <button
          className={`btn btn-sm ${showRays ? "active-cad" : ""}`}
          onClick={() => setShowRays((v) => !v)}
        >
          {en ? "Ultrasonic Ray" : "Tia Sieu Am"}
        </button>

        <div style={{ marginLeft: "auto", fontSize: 11, color: "#94a3b8" }}>
          {loaded
            ? `MCU: ${loaded.project.mcu.family} (${mcuReady ? "HEX Ready" : "Not Flashed"}) | t = ${(stepOut?.sim_time_s ?? 0).toFixed(2)}s`
            : en
              ? "Select a benchmark or open a .forma-sim.json project"
              : "Chon bai mau hoac mo tep .forma-sim.json"}
        </div>
      </div>

      {/* Main 3-column Sim Lab body */}
      {cadOverlap && !cadOverlap.passed && (
        <div
          style={{
            background: "#450a0a",
            borderBottom: "2px solid #ef4444",
            color: "#fecaca",
            padding: "8px 14px",
            fontSize: 12,
            display: "flex",
            flexDirection: "column",
            gap: 3,
          }}
        >
          <div style={{ fontWeight: 800, color: "#fca5a5" }}>
            {en
              ? `CRITICAL CAD INTERFERENCE / LAYER OVERLAP (E-STOP): ${cadOverlap.violations.length} violation(s) at t = ${(stepOut?.sim_time_s ?? 0).toFixed(2)}s`
              : `LOI NANG CHONG CHAT LAYER / VA CHAM KHOI CAD (DUNG KHAN CAP): ${cadOverlap.violations.length} vi pham tai t = ${(stepOut?.sim_time_s ?? 0).toFixed(2)}s`}
          </div>
          {cadOverlap.violations.slice(0, 5).map((v, i) => (
            <div key={i} style={{ fontFamily: "monospace", fontSize: 11, color: "#fee2e2" }}>
              • [{v.kind.toUpperCase()}] <b>{v.part_a}</b> ↔ <b>{v.part_b}</b> @ (
              {v.witness_point[0].toFixed(2)}, {v.witness_point[1].toFixed(2)}, {v.witness_point[2].toFixed(2)} mm) —
              overlap ≈ {v.overlap_extent.toFixed(2)} mm
            </div>
          ))}
        </div>
      )}
      {!loaded ? (
        <div
          style={{
            flex: 1,
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            justifyContent: "center",
            gap: 14,
            padding: 24,
          }}
        >
          <h2 style={{ fontSize: 18, color: "#f8fafc" }}>
            {en ? "Forma Studio — Mechatronics Sim Lab" : "Forma Studio — Phong Mo Phong Co-Dien Tu (Sim Lab)"}
          </h2>
          <p style={{ color: "#94a3b8", maxWidth: 560, textAlign: "center", lineHeight: 1.5 }}>
            {en
              ? "Run real ATmega328P Arduino C++ (.hex) coupled with Modified Nodal Analysis circuits, DC Motor/Gear/Leadscrew dynamics, and 3D Rapier physics."
              : "Chay code Arduino C++ (.hex) that 16 MHz ket hop bo giai mach MNA/L298N/Shunt, dong luc hoc dong co - banh rang - vit me va vat ly 3D Rapier."}
          </p>
          <div style={{ display: "flex", gap: 12, flexWrap: "wrap", justifyContent: "center" }}>
            {examples.map((ex) => (
              <div
                key={ex.path}
                onClick={() => loadProjectPath(ex.path)}
                style={{
                  width: 290,
                  padding: 14,
                  background: "#212733",
                  border: "1px solid #334155",
                  borderRadius: 6,
                  cursor: "pointer",
                }}
              >
                <div style={{ fontWeight: 700, color: "#38bdf8", marginBottom: 4 }}>{ex.name}</div>
                <div style={{ fontSize: 11, color: "#94a3b8", lineHeight: 1.4 }}>{ex.description}</div>
              </div>
            ))}
          </div>
        </div>
      ) : (
        <div style={{ display: "flex", flex: 1, minHeight: 0 }}>
          {/* LEFT PANEL: Live LCD, LEDs, Interactions, Mechanics Telemetry */}
          <div
            style={{
              width: 280,
              background: "#181c24",
              borderRight: "1px solid #2d333d",
              padding: 10,
              overflowY: "auto",
              display: "flex",
              flexDirection: "column",
              gap: 10,
            }}
          >
            {/* Live LCD 16x2 I2C */}
            <div>
              <div style={{ fontSize: 10, color: "#94a3b8", marginBottom: 4, fontWeight: 700 }}>
                LCD 16x2 I2C (0x27)
              </div>
              <div
                style={{
                  background: "#1d4d2f",
                  border: "2px solid #0f2918",
                  borderRadius: 4,
                  padding: "6px 8px",
                  fontFamily: "Consolas, monospace",
                  fontSize: 13,
                  lineHeight: 1.35,
                  color: "#bbf7d0",
                  letterSpacing: 1.1,
                  whiteSpace: "pre",
                }}
              >
                {(pinOut.lcd_lines[0] || "                ").slice(0, 16)}
                {"\n"}
                {(pinOut.lcd_lines[1] || "                ").slice(0, 16)}
              </div>
            </div>

            {/* Status LEDs & Buzzer */}
            <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
              {Object.entries(ledStates).map(([id, on]) => (
                <span
                  key={id}
                  style={{
                    padding: "2px 6px",
                    borderRadius: 3,
                    fontSize: 10,
                    background: on ? "#166534" : "#1e293b",
                    color: on ? "#dcfce7" : "#64748b",
                    border: `1px solid ${on ? "#22c55e" : "#334155"}`,
                  }}
                >
                  ● {id}
                </span>
              ))}
              <span
                style={{
                  padding: "2px 6px",
                  borderRadius: 3,
                  fontSize: 10,
                  background: pinOut.buzzer_hz > 50 ? "#7f1d1d" : "#1e293b",
                  color: pinOut.buzzer_hz > 50 ? "#fecaca" : "#64748b",
                  border: "1px solid #334155",
                }}
              >
                🔔 {pinOut.buzzer_hz > 50 ? `${Math.round(pinOut.buzzer_hz)} Hz` : "OFF"}
              </span>
            </div>

            {/* Physical Interactions */}
            <div style={{ borderTop: "1px solid #2d333d", paddingTop: 8 }}>
              <div style={{ fontSize: 10, color: "#94a3b8", marginBottom: 6, fontWeight: 700 }}>
                {en ? "PHYSICAL INTERACTIONS" : "TUONG TAC VAT LY 3D"}
              </div>
              <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                {(loaded.project.spawnables ?? []).map((sp: any) => (
                  <button
                    key={sp.id}
                    className={`btn btn-sm ${sp.id.includes("intact") ? "" : "primary"}`}
                    style={
                      sp.id.includes("intact")
                        ? { borderColor: "#e11d48", color: "#fda4af" }
                        : undefined
                    }
                    onClick={() =>
                      sendInteraction(
                        { action: "spawn_can", spec_id: sp.id },
                        `Spawned: ${sp.label}`
                      )
                    }
                  >
                    + {sp.label}
                  </button>
                ))}

                {hasCompactor && (
                  <>
                    <button
                      className={`btn btn-sm ${doorOpen ? "active-cad" : ""}`}
                      onClick={() => {
                        const next = !doorOpen;
                        setDoorOpen(next);
                        sendInteraction({
                          action: "set_door_open",
                          joint_id: "j_door",
                          open: next,
                          open_deg: 45,
                          closed_deg: 0,
                        });
                      }}
                    >
                      {doorOpen
                        ? en
                          ? "Close Intake Door (A1=LOW)"
                          : "Dong Cua Nap (A1=LOW)"
                        : en
                          ? "Open Intake Door (A1=HIGH)"
                          : "Mo Cua Nap An Toan (A1=HIGH)"}
                    </button>

                    <button
                      className="btn btn-sm"
                      onMouseDown={() =>
                        sendInteraction({ action: "set_button", id: "btn_reset", pressed: true })
                      }
                      onMouseUp={() =>
                        sendInteraction({ action: "set_button", id: "btn_reset", pressed: false })
                      }
                      onMouseLeave={() =>
                        sendInteraction({ action: "set_button", id: "btn_reset", pressed: false })
                      }
                    >
                      {en ? "Hold RESET Button (D10)" : "Giu Nut RESET Loi (D10)"}
                    </button>

                    <div style={{ display: "flex", gap: 4 }}>
                      <button
                        className="btn btn-sm"
                        style={{ flex: 1 }}
                        onClick={() =>
                          sendInteraction(
                            { action: "clear_chamber" },
                            en ? "Cleared jammed chamber" : "Da go vat ket trong buong nen"
                          )
                        }
                      >
                        {en ? "Unjam" : "Go Ket"}
                      </button>
                      <button
                        className="btn btn-sm"
                        style={{ flex: 1 }}
                        onClick={() =>
                          sendInteraction(
                            { action: "fill_bin", spec_id: "can_predented", count: 72 },
                            en ? "Filled bin to test HC-SR04 FULL" : "Da do day thung test HC-SR04"
                          )
                        }
                      >
                        {en ? "Fill Bin" : "Do Day"}
                      </button>
                      <button
                        className="btn btn-sm"
                        style={{ flex: 1 }}
                        onClick={() =>
                          sendInteraction(
                            { action: "clear_bin" },
                            en ? "Emptied lower bin" : "Da don sach thung rac"
                          )
                        }
                      >
                        {en ? "Empty" : "Don Rac"}
                      </button>
                    </div>
                  </>
                )}

                {firstLsKey && (
                  <div style={{ marginTop: 4 }}>
                    <div style={{ fontSize: 11, color: "#cbd5e1", display: "flex", justifyContent: "space-between" }}>
                      <span>{en ? "Leadscrew Eff η" : "Hieu suat vit me η"}</span>
                      <span style={{ color: screwEff < 0.39 ? "#f87171" : "#34d399" }}>
                        {screwEff.toFixed(2)} {screwEff < 0.39 ? "(Kho dau!)" : "(Boi tron)"}
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0.3}
                      max={0.55}
                      step={0.01}
                      value={screwEff}
                      style={{ width: "100%" }}
                      onChange={(e) => {
                        const v = parseFloat(e.target.value);
                        setScrewEff(v);
                        sendInteraction({
                          action: "set_leadscrew_efficiency",
                          leadscrew_id: firstLsKey,
                          efficiency: v,
                        });
                      }}
                    />
                  </div>
                )}
              </div>
            </div>

            {/* Live Physics Readout */}
            {stepOut && (
              <div
                style={{
                  borderTop: "1px solid #2d333d",
                  paddingTop: 8,
                  fontSize: 11,
                  display: "grid",
                  gridTemplateColumns: "1fr 1fr",
                  gap: 6,
                }}
              >
                <div style={{ background: "#212733", padding: 6, borderRadius: 4 }}>
                  <div style={{ color: "#94a3b8", fontSize: 10 }}>Motor Current</div>
                  <div style={{ color: Math.abs(stepOut.telemetry.motor_current_a) >= 1.8 ? "#f87171" : "#f59e0b", fontWeight: 700 }}>
                    {Math.abs(stepOut.telemetry.motor_current_a).toFixed(2)} A (ADC {stepOut.telemetry.adc_a0})
                  </div>
                </div>
                <div style={{ background: "#212733", padding: 6, borderRadius: 4 }}>
                  <div style={{ color: "#94a3b8", fontSize: 10 }}>Crush Force</div>
                  <div style={{ color: "#fb7185", fontWeight: 700 }}>
                    {stepOut.telemetry.crush_force_n.toFixed(0)} N
                  </div>
                </div>
                <div style={{ background: "#212733", padding: 6, borderRadius: 4 }}>
                  <div style={{ color: "#94a3b8", fontSize: 10 }}>Shaft Speed</div>
                  <div style={{ color: "#38bdf8", fontWeight: 700 }}>
                    {stepOut.telemetry.motor_rpm.toFixed(1)} RPM
                  </div>
                </div>
                <div style={{ background: "#212733", padding: 6, borderRadius: 4 }}>
                  <div style={{ color: "#94a3b8", fontSize: 10 }}>Plate Z / Travel</div>
                  <div style={{ color: "#34d399", fontWeight: 700 }}>
                    {stepOut.telemetry.plate_z_mm.toFixed(1)} mm
                  </div>
                </div>
                <div style={{ background: "#212733", padding: 6, borderRadius: 4 }}>
                  <div style={{ color: "#94a3b8", fontSize: 10 }}>HC-SR04 Dist</div>
                  <div style={{ color: stepOut.telemetry.ultrasonic_cm < 10 ? "#f87171" : "#22d3ee", fontWeight: 700 }}>
                    {stepOut.telemetry.ultrasonic_cm.toFixed(1)} cm
                  </div>
                </div>
                <div style={{ background: "#212733", padding: 6, borderRadius: 4 }}>
                  <div style={{ color: "#94a3b8", fontSize: 10 }}>L298N Loss / Lock</div>
                  <div style={{ color: "#cbd5e1", fontWeight: 700 }}>
                    {stepOut.telemetry.l298n_loss_w.toFixed(2)}W | {stepOut.telemetry.solenoid_locked ? "LOCK" : "OPEN"}
                  </div>
                </div>
                {firstLs && (
                  <div style={{ gridColumn: "1 / -1", background: "#212733", padding: 6, borderRadius: 4 }}>
                    <div style={{ color: "#94a3b8", fontSize: 10 }}>Leadscrew Physics</div>
                    <div style={{ color: "#e2e8f0" }}>
                      λ={firstLs.lead_angle_deg.toFixed(1)}° | Self-lock: {firstLs.self_locking ? "YES" : "NO"} | Bins: {stepOut.telemetry.dropped_cans}
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>

          {/* CENTER: 3D Motion Viewport + Real-time Oscilloscope */}
          <div style={{ flex: 1, display: "flex", flexDirection: "column", minWidth: 0 }}>
            <div style={{ flex: 1, minHeight: 240 }}>
              <SimLabViewport3D
                glbBase64={loaded.model_glb_base64}
                spawnableMeshes={loaded.spawnable_meshes}
                nodePoses={stepOut?.node_poses ?? []}
                dynamicBodies={stepOut?.dynamic_bodies ?? []}
                ultrasonicRays={stepOut?.ultrasonic_rays ?? []}
                xrayHousing={xrayHousing}
                showRays={showRays}
              />
            </div>
            <div style={{ height: 175 }}>
              <SimOscilloscope samples={samples} overcurrentLimitA={1.8} />
            </div>
          </div>

          {/* RIGHT PANEL: Code Editor + Serial Monitor + Pin Inspector */}
          <div
            style={{
              width: 340,
              background: "#181c24",
              borderLeft: "1px solid #2d333d",
              display: "flex",
              flexDirection: "column",
            }}
          >
            <div style={{ display: "flex", borderBottom: "1px solid #2d333d" }}>
              {(["serial", "code", "pins"] as const).map((t) => (
                <button
                  key={t}
                  onClick={() => setRightTab(t)}
                  style={{
                    flex: 1,
                    padding: "7px 4px",
                    background: rightTab === t ? "#252c39" : "transparent",
                    color: rightTab === t ? "#38bdf8" : "#94a3b8",
                    border: "none",
                    borderBottom: rightTab === t ? "2px solid #38bdf8" : "2px solid transparent",
                    cursor: "pointer",
                    fontSize: 11,
                    fontWeight: 600,
                  }}
                >
                  {t === "serial" ? "Serial" : t === "code" ? "Arduino .ino" : "Pins & Circuit"}
                </button>
              ))}
            </div>

            {rightTab === "serial" && (
              <div style={{ flex: 1, display: "flex", flexDirection: "column", minHeight: 0, padding: 8 }}>
                <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 4 }}>
                  <span style={{ fontSize: 10, color: "#94a3b8" }}>USART0 9600/115200 baud</span>
                  <button className="btn btn-sm" onClick={() => setSerialLog("")}>
                    Clear
                  </button>
                </div>
                <pre
                  style={{
                    flex: 1,
                    background: "#0f1319",
                    color: "#a7f3d0",
                    padding: 8,
                    borderRadius: 4,
                    overflow: "auto",
                    fontFamily: "Consolas, monospace",
                    fontSize: 11,
                    whiteSpace: "pre-wrap",
                    userSelect: "text",
                  }}
                >
                  {serialLog || "(No serial output yet — click Run Sim)"}
                </pre>
              </div>
            )}

            {rightTab === "code" && (
              <div style={{ flex: 1, display: "flex", flexDirection: "column", minHeight: 0, padding: 8, gap: 6 }}>
                <div style={{ display: "flex", gap: 6 }}>
                  <button
                    className="btn btn-sm primary"
                    disabled={compiling}
                    onClick={handleCompileAndFlash}
                  >
                    {compiling ? "Compiling..." : "⚡ Compile & Flash (.ino)"}
                  </button>
                </div>
                <textarea
                  value={sketchCode}
                  onChange={(e) => setSketchCode(e.target.value)}
                  spellCheck={false}
                  style={{
                    flex: 1,
                    background: "#0f1319",
                    color: "#e2e8f0",
                    border: "1px solid #334155",
                    borderRadius: 4,
                    padding: 8,
                    fontFamily: "Consolas, monospace",
                    fontSize: 11,
                    resize: "none",
                    userSelect: "text",
                  }}
                />
                {compileLog && (
                  <pre
                    style={{
                      height: 95,
                      background: "#0b0f14",
                      color: "#cbd5e1",
                      padding: 6,
                      borderRadius: 4,
                      overflow: "auto",
                      fontSize: 10,
                      whiteSpace: "pre-wrap",
                      userSelect: "text",
                    }}
                  >
                    {compileLog}
                  </pre>
                )}
              </div>
            )}

            {rightTab === "pins" && (
              <div style={{ flex: 1, overflowY: "auto", padding: 8, fontSize: 11 }}>
                <div style={{ fontWeight: 700, color: "#94a3b8", marginBottom: 4 }}>
                  MCU OUTPUTS (PWM / DIGITAL)
                </div>
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 4, marginBottom: 10 }}>
                  {Object.entries(pinOut.digital).map(([p, v]) => {
                    const pwm = pinOut.pwm_duty[p];
                    return (
                      <div
                        key={p}
                        style={{
                          padding: "3px 6px",
                          background: "#212733",
                          borderRadius: 3,
                          display: "flex",
                          justifyContent: "space-between",
                        }}
                      >
                        <span>{p}</span>
                        <span style={{ color: v || (pwm && pwm > 0) ? "#34d399" : "#64748b" }}>
                          {pwm !== undefined && pwm > 0 && pwm < 1
                            ? `PWM ${Math.round(pwm * 100)}%`
                            : v
                              ? "HIGH"
                              : "LOW"}
                        </span>
                      </div>
                    );
                  })}
                </div>

                {stepOut && (
                  <>
                    <div style={{ fontWeight: 700, color: "#94a3b8", marginBottom: 4 }}>
                      SENSOR INPUTS & RAILS
                    </div>
                    {Object.entries(stepOut.electrical.rail_voltages).map(([r, v]) => (
                      <div key={r} style={{ marginBottom: 4, color: "#cbd5e1" }}>
                        Rail {r}: {v.toFixed(2)}V / {(stepOut.electrical.rail_currents_a[r] ?? 0).toFixed(2)}A
                      </div>
                    ))}
                    {Object.entries(stepOut.pin_in.adc_10bit).map(([p, val]) => (
                      <div key={p} style={{ marginBottom: 4, color: "#f59e0b" }}>
                        {p}: {(stepOut.pin_in.analog_v[p] ?? 0).toFixed(2)}V (ADC {val})
                      </div>
                    ))}
                  </>
                )}

                {wokwiPins.length > 0 && (
                  <>
                    <div style={{ fontWeight: 700, color: "#94a3b8", marginTop: 10, marginBottom: 4 }}>
                      WOKWI DIAGRAM.JSON MAPPING
                    </div>
                    {wokwiPins.map((wp, idx) => (
                      <div key={idx} style={{ fontSize: 10, color: "#94a3b8", marginBottom: 2 }}>
                        <b style={{ color: "#38bdf8" }}>{wp.mcuPin}</b> → {wp.label} ({wp.partType})
                      </div>
                    ))}
                  </>
                )}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
