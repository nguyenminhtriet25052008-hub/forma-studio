import React, { useEffect, useRef, useState } from "react";
import { DrawingOutput, DrawingTool, SheetSnap, UserDimension } from "../types";

interface Props {
  drawing: DrawingOutput | null;
  loading: boolean;
  lang: "en" | "vi";
  activeTool: DrawingTool;
  toolHint?: string;
  onAddDimension: (dim: UserDimension) => void;
  onPlaceAnnotation: (tool: Exclude<DrawingTool, "pan" | "dim">, sx: number, sy: number) => void;
}

export const TcvnDrawingLayout: React.FC<Props> = ({
  drawing,
  loading,
  lang,
  activeTool,
  toolHint,
  onAddDimension,
  onPlaceAnnotation,
}) => {
  const wrapRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState(2.0);
  const [pan, setPan] = useState({ x: 36, y: 24 });
  const dragRef = useRef<{ active: boolean; sx: number; sy: number; px: number; py: number }>({
    active: false,
    sx: 0,
    sy: 0,
    px: 0,
    py: 0,
  });
  const [firstSnap, setFirstSnap] = useState<SheetSnap | null>(null);
  const [hoverSnap, setHoverSnap] = useState<SheetSnap | null>(null);

  const isAnnotating = activeTool !== "pan";

  // Auto-fit sheet on first load or paper size change
  useEffect(() => {
    if (!drawing || !wrapRef.current) return;
    const w = wrapRef.current.clientWidth;
    const h = wrapRef.current.clientHeight;
    if (w > 40 && h > 40) {
      const z = Math.min((w - 48) / drawing.paper_w_mm, (h - 48) / drawing.paper_h_mm);
      setZoom(z);
      setPan({
        x: (w - drawing.paper_w_mm * z) * 0.5,
        y: (h - drawing.paper_h_mm * z) * 0.5,
      });
    }
  }, [drawing?.paper_w_mm, drawing?.paper_h_mm]);

  useEffect(() => {
    if (activeTool !== "dim") setFirstSnap(null);
  }, [activeTool]);

  const onWheel = (e: React.WheelEvent) => {
    e.preventDefault();
    const factor = e.deltaY < 0 ? 1.12 : 0.89;
    setZoom((z) => Math.max(0.4, Math.min(12, z * factor)));
  };

  const onMouseDown = (e: React.MouseEvent) => {
    // Middle/right button always pans; left button pans only in pan mode
    if (isAnnotating && e.button === 0) return;
    dragRef.current = { active: true, sx: e.clientX, sy: e.clientY, px: pan.x, py: pan.y };
  };

  const onMouseMove = (e: React.MouseEvent) => {
    if (dragRef.current.active) {
      setPan({
        x: dragRef.current.px + (e.clientX - dragRef.current.sx),
        y: dragRef.current.py + (e.clientY - dragRef.current.sy),
      });
    }
  };

  const onMouseUp = () => {
    dragRef.current.active = false;
  };

  const handleSnapClick = (sp: SheetSnap) => {
    if (activeTool === "dim") {
      if (!firstSnap) {
        setFirstSnap(sp);
        return;
      }
      const distMm = Math.hypot(sp.mx - firstSnap.mx, sp.my - firstSnap.my);
      if (distMm > 0.05) {
        onAddDimension({
          x1: firstSnap.sx,
          y1: firstSnap.sy,
          x2: sp.sx,
          y2: sp.sy,
          offset: 11.0,
          text: `${distMm.toFixed(1)}`,
        });
      }
      setFirstSnap(null);
      return;
    }
    if (activeTool !== "pan") {
      onPlaceAnnotation(activeTool, sp.sx, sp.sy);
    }
  };

  const handleOverlayClick = (e: React.MouseEvent<SVGSVGElement>) => {
    if (!drawing || activeTool === "pan" || activeTool === "dim" || !stageRef.current) return;
    const rect = stageRef.current.getBoundingClientRect();
    const sx = (e.clientX - rect.left) / zoom;
    const sy = (e.clientY - rect.top) / zoom;
    if (sx >= 5 && sy >= 5 && sx <= drawing.paper_w_mm - 5 && sy <= drawing.paper_h_mm - 5) {
      onPlaceAnnotation(activeTool, sx, sy);
    }
  };

  return (
    <div
      ref={wrapRef}
      className={`sheet-canvas ${isAnnotating ? "dim-mode" : ""}`}
      onWheel={onWheel}
      onMouseDown={onMouseDown}
      onMouseMove={onMouseMove}
      onMouseUp={onMouseUp}
      onMouseLeave={onMouseUp}
    >
      {loading && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            background: "rgba(24,28,34,0.65)",
            zIndex: 20,
            fontSize: 13,
          }}
        >
          {lang === "en" ? "Projecting views & slicing TCVN cross-sections..." : "Dang chieu hinh va tinh mat cat TCVN..."}
        </div>
      )}

      {drawing && (
        <div
          ref={stageRef}
          className="sheet-stage"
          style={{
            width: `${drawing.paper_w_mm}px`,
            height: `${drawing.paper_h_mm}px`,
            transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
          }}
        >
          <div
            style={{ width: "100%", height: "100%" }}
            dangerouslySetInnerHTML={{
              __html: drawing.svg.replace(
                /width="[^"]+mm"\s+height="[^"]+mm"/,
                `width="${drawing.paper_w_mm}" height="${drawing.paper_h_mm}"`
              ),
            }}
          />

          {/* Interactive Snap & Direct Surface Placement Overlay */}
          {isAnnotating && (
            <svg
              width={drawing.paper_w_mm}
              height={drawing.paper_h_mm}
              viewBox={`0 0 ${drawing.paper_w_mm} ${drawing.paper_h_mm}`}
              style={{ position: "absolute", inset: 0, pointerEvents: "auto" }}
              onClick={handleOverlayClick}
            >
              {activeTool === "dim" && firstSnap && hoverSnap && (
                <line
                  x1={firstSnap.sx}
                  y1={firstSnap.sy}
                  x2={hoverSnap.sx}
                  y2={hoverSnap.sy}
                  stroke="#000000"
                  strokeWidth={0.4}
                  strokeDasharray="1.5,1"
                />
              )}
              {drawing.snaps.map((sp, idx) => {
                const isSel = firstSnap === sp;
                const isHov = hoverSnap === sp;
                return (
                  <circle
                    key={idx}
                    cx={sp.sx}
                    cy={sp.sy}
                    r={isSel || isHov ? 2.4 : 1.5}
                    fill={isSel ? "#000000" : isHov ? "#333333" : "rgba(0,0,0,0.22)"}
                    stroke="#000000"
                    strokeWidth={0.35}
                    style={{ cursor: "crosshair" }}
                    onMouseEnter={() => setHoverSnap(sp)}
                    onMouseLeave={() => setHoverSnap(null)}
                    onClick={(e) => {
                      e.stopPropagation();
                      handleSnapClick(sp);
                    }}
                  />
                );
              })}
            </svg>
          )}
        </div>
      )}

      {isAnnotating && (
        <div className="toast">
          {activeTool === "dim"
            ? firstSnap
              ? lang === "en"
                ? `Point 1 selected (${firstSnap.label}) — Click point 2 to place dimension`
                : `Da chon diem 1 (${firstSnap.label}) — Click diem 2 de ghi kich thuoc`
              : lang === "en"
              ? "2-Point Dimension: Click two snap points on the drawing"
              : "Do 2 diem: Click 2 diem bat dinh tren ban ve TCVN"
            : toolHint ||
              (lang === "en"
                ? "Click a snap point or surface to place annotation (Right-drag to pan)"
                : "Click vao diem bat dinh hoac be mat tren ban ve de gan ghi chu (Keo chuot phai de pan)")}
        </div>
      )}
    </div>
  );
};
