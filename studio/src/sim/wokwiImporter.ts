/**
 * Helper to inspect Wokwi `diagram.json` files and summarize parts & Arduino pin connections
 * for display or quick-import into Forma Studio Sim Lab.
 */

export interface WokwiPart {
  type: string;
  id: string;
  attrs?: Record<string, string>;
}

export interface WokwiDiagram {
  version?: number;
  author?: string;
  parts: WokwiPart[];
  connections: [string, string, string?, string[]?][];
}

export interface WokwiPinSummary {
  mcuPin: string;
  partId: string;
  partType: string;
  label: string;
}

export function parseWokwiDiagram(jsonText: string): WokwiPinSummary[] {
  const diag = JSON.parse(jsonText) as WokwiDiagram;
  const partMap = new Map<string, WokwiPart>();
  for (const p of diag.parts ?? []) partMap.set(p.id, p);

  const out: WokwiPinSummary[] = [];
  for (const conn of diag.connections ?? []) {
    const [a, b] = conn;
    if (!a || !b) continue;
    let mcuSide: string | null = null;
    let devSide: string | null = null;
    if (a.startsWith("uno:")) {
      mcuSide = a.slice(4);
      devSide = b;
    } else if (b.startsWith("uno:")) {
      mcuSide = b.slice(4);
      devSide = a;
    }
    if (!mcuSide || !devSide) continue;
    if (mcuSide.startsWith("GND") || mcuSide === "5V" || mcuSide === "3.3V") continue;
    const devId = devSide.split(":")[0];
    const part = partMap.get(devId);
    const pinNorm = /^\d+$/.test(mcuSide) ? `D${mcuSide}` : mcuSide;
    out.push({
      mcuPin: pinNorm,
      partId: devId,
      partType: part?.type ?? "unknown",
      label: part?.attrs?.label ?? devId,
    });
  }
  return out;
}
