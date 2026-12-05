import React, { useEffect, useRef } from "react";

export interface TelemetryPoint {
  time_s: number;
  motor_current_a: number;
  motor_voltage_v: number;
  motor_rpm: number;
  motor_torque_nm: number;
  crush_force_n: number;
  plate_z_mm: number;
  ultrasonic_cm: number;
  adc_a0: number;
  l298n_loss_w: number;
  solenoid_locked: boolean;
  dropped_cans: number;
}

interface Props {
  samples: TelemetryPoint[];
  overcurrentLimitA?: number;
}

export const SimOscilloscope: React.FC<Props> = ({ samples, overcurrentLimitA = 1.8 }) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = canvas.clientWidth || 640;
    const h = canvas.clientHeight || 160;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = "#10141b";
    ctx.fillRect(0, 0, w, h);

    // Subtle oscilloscope grid
    ctx.strokeStyle = "#1f2937";
    ctx.lineWidth = 1;
    for (let x = 0; x <= w; x += 64) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, h);
      ctx.stroke();
    }
    for (let y = 0; y <= h; y += 32) {
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(w, y);
      ctx.stroke();
    }

    const padL = 42;
    const padR = 12;
    const padT = 22;
    const padB = 18;
    const pw = Math.max(10, w - padL - padR);
    const ph = Math.max(10, h - padT - padB);

    const drawSeries = (
      getter: (p: TelemetryPoint) => number,
      minV: number,
      maxV: number,
      color: string,
      width = 1.6
    ) => {
      if (samples.length < 2) return;
      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      ctx.beginPath();
      const n = samples.length;
      for (let i = 0; i < n; i++) {
        const x = padL + (i / Math.max(1, n - 1)) * pw;
        const v = getter(samples[i]);
        const norm = Math.max(0, Math.min(1, (v - minV) / Math.max(1e-6, maxV - minV)));
        const y = padT + (1 - norm) * ph;
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();
    };

    // Overcurrent reference dashed line (scaled on 0..3.5 A axis)
    const iMax = 3.5;
    const ocY = padT + (1 - Math.min(1, overcurrentLimitA / iMax)) * ph;
    ctx.save();
    ctx.strokeStyle = "rgba(239, 68, 68, 0.65)";
    ctx.setLineDash([5, 4]);
    ctx.beginPath();
    ctx.moveTo(padL, ocY);
    ctx.lineTo(padL + pw, ocY);
    ctx.stroke();
    ctx.restore();

    ctx.fillStyle = "#ef4444";
    ctx.font = "10px Consolas, monospace";
    ctx.fillText(`${overcurrentLimitA.toFixed(1)}A`, 4, ocY + 3);

    // Draw channels:
    // 1. Motor Current |Ia| (0..3.5 A) - amber
    drawSeries((p) => Math.abs(p.motor_current_a), 0, iMax, "#f59e0b", 2.0);
    // 2. Crush Force F (0..1200 N) - rose
    drawSeries((p) => p.crush_force_n, 0, 1200, "#fb7185", 1.5);
    // 3. Motor RPM |rpm| (0..100 RPM) - cyan
    drawSeries((p) => Math.abs(p.motor_rpm), 0, 100, "#38bdf8", 1.4);
    // 4. Plate Z position (normalized 0..600 mm) - emerald
    drawSeries((p) => p.plate_z_mm, 450, 560, "#34d399", 1.4);

    // Legend & live numeric readout
    const last = samples[samples.length - 1];
    ctx.font = "11px Consolas, monospace";
    const items: [string, string][] = [
      ["#f59e0b", `Ia: ${last ? Math.abs(last.motor_current_a).toFixed(2) : "0.00"} A`],
      ["#fb7185", `F: ${last ? last.crush_force_n.toFixed(0) : "0"} N`],
      ["#38bdf8", `RPM: ${last ? last.motor_rpm.toFixed(1) : "0.0"}`],
      ["#34d399", `Z: ${last ? last.plate_z_mm.toFixed(1) : "0.0"} mm`],
      ["#94a3b8", `t: ${last ? last.time_s.toFixed(2) : "0.00"} s`],
    ];
    let lx = padL;
    for (const [col, txt] of items) {
      ctx.fillStyle = col;
      ctx.fillText(txt, lx, 14);
      lx += Math.max(92, txt.length * 7.2 + 12);
    }

    ctx.restore();
  }, [samples, overcurrentLimitA]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: "100%", height: "100%", display: "block", borderTop: "1px solid #2d333d" }}
    />
  );
};
