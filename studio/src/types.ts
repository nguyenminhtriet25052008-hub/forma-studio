export type TrackMode = "cad" | "game";
export type UiLang = "en" | "vi";
export type PaperSize = "A4" | "A3" | "A2" | "A1";
export type SectionAxis = "x" | "y" | "z";
export type DrawingTool = "pan" | "dim" | "datum" | "gdt" | "feature" | "balloon";

export type GdtSymbol =
  | "position"
  | "concentricity"
  | "runout"
  | "total_runout"
  | "perpendicularity"
  | "parallelism"
  | "flatness"
  | "roundness"
  | "cylindricity"
  | "straightness";

export interface SpecTable {
  title: string;
  rows: [string, string][];
}

export interface DatumMarker {
  label: string;
  tx: number;
  ty: number;
  bx: number;
  by: number;
}

export interface GdtCallout {
  symbol: GdtSymbol;
  tolerance: string;
  use_diameter: boolean;
  datums: string[];
  tx: number;
  ty: number;
  lx: number;
  ly: number;
}

export interface FeatureCallout {
  kind: string;
  text: string;
  tx: number;
  ty: number;
  lx: number;
  ly: number;
}

export interface BomBalloon {
  item_id: number;
  tx: number;
  ty: number;
  lx: number;
  ly: number;
}

export interface QcValidationReport {
  warnings: string[];
  bom_covered: number;
  bom_total: number;
  missing_bom_ids: number[];
  missing_datums: string[];
  invalid_gdt_diameter_count: number;
}

export interface BomItem {
  id: number;
  name: string;
  qty: number;
  material: string;
  note: string;
}

export interface FormaStamp {
  schema: number;
  track: TrackMode;
  units: string;
  title: string;
  drawing_no: string;
  material: string;
  scale: string;
  mass_kg: number | null;
  default_mood: string;
  bom: BomItem[];
  spec_tables?: SpecTable[];
}

export interface PartSummary {
  name: string;
  triangles: number;
  vertices: number;
  material: string;
  bbox_min: [number, number, number];
  bbox_max: [number, number, number];
}

export interface GlbAssetStats {
  stamp: FormaStamp | null;
  total_triangles: number;
  total_vertices: number;
  mesh_count: number;
  material_names: string[];
  extensions_used: string[];
  bbox_min: [number, number, number];
  bbox_max: [number, number, number];
  parts: PartSummary[];
}

export interface LoadedAssetResponse {
  file_name: string;
  file_path: string;
  ext: string;
  stats: GlbAssetStats;
  glb_base64: string;
}

export type OverlapKind = "solid_interference" | "coplanar_layer_stack" | "contained_shell";

export interface CadOverlapViolation {
  part_a: string;
  part_b: string;
  kind: OverlapKind;
  witness_point: [number, number, number];
  overlap_extent: number;
  message: string;
}

export interface CadInterferenceReport {
  passed: boolean;
  total_pairs_checked: number;
  violations: CadOverlapViolation[];
  summary: string;
}

export interface OpenModelResponse {
  tab_id: string;
  file_name: string;
  file_path: string;
  ext: string;
  track: TrackMode;
  stamp_detected: boolean;
  stamp: FormaStamp;
  stats: GlbAssetStats;
  glb_base64: string;
  cad_interference: CadInterferenceReport;
}

export interface UserDimension {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  offset: number;
  text: string;
}

export interface DrawingConfig {
  paper: PaperSize;
  scale: string;
  show_hidden: boolean;
  show_iso: boolean;
  section_enabled: boolean;
  section_axis: SectionAxis;
  section_ratio: number;
  show_bom: boolean;
  part_filter: string | null;
  sheet_label: string;
  title: string;
  drawing_no: string;
  material: string;
  mass_text: string;
  designer: string;
  bom: BomItem[];
  user_dims: UserDimension[];
  datums: DatumMarker[];
  gdts: GdtCallout[];
  features: FeatureCallout[];
  balloons: BomBalloon[];
  spec_tables: SpecTable[];
  lang: UiLang;
}

export interface SheetSnap {
  sx: number;
  sy: number;
  mx: number;
  my: number;
  view: string;
  label: string;
}

export interface DrawingOutput {
  paper_w_mm: number;
  paper_h_mm: number;
  scale_label: string;
  scale_factor: number;
  svg: string;
  snaps: SheetSnap[];
  qc: QcValidationReport;
}

export interface HdriEntry {
  name: string;
  path: string;
}

export interface TabDoc {
  id: string;
  fileName: string;
  filePath: string;
  ext: string;
  mode: TrackMode;
  stampDetected: boolean;
  stamp: FormaStamp;
  stats: GlbAssetStats;
  glbBase64: string;
  cadSubView: "model" | "layout";
  gameSubView: "inspect" | "assemble";
  drawingConfig: DrawingConfig;
  drawingOutput: DrawingOutput | null;
  cadInterference: CadInterferenceReport;
}
