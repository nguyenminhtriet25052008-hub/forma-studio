//! 100% Pure Black-and-White Vietnamese TCVN Technical Drawing Composer & Exporters:
//!   - SVG (TCVN 7285 / 8-24 / 7284 / 7286, strictly #000000 on #ffffff)
//!   - PDF 1.4 (pure-Rust exact physical millimeter vector output, zero external deps)
//!   - DXF R2000 (AutoCAD-native layered entities: OUTLINE, HIDDEN, CENTER, HATCH, DIM, TITLEBLOCK)

use crate::annotations::{
    BomBalloon, DatumMarker, DrawingLang, FeatureCallout, GdtCallout, QcValidationReport,
    SpecTable, validate_drawing_qc,
};
use crate::project::{EdgeKind, ProjectedView, ViewKind, project_parts};
use crate::section::{SectionAxis, slice_parts};
use crate::stamp::BomItem;
use forma_core::PolyMesh;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PaperSize {
    A4,
    #[default]
    A3,
    A2,
    A1,
}

impl PaperSize {
    /// Landscape sheet physical dimensions in millimeters (TCVN 7285 / ISO 5457).
    pub fn dims_mm(self) -> (f64, f64) {
        match self {
            Self::A4 => (297.0, 210.0),
            Self::A3 => (420.0, 297.0),
            Self::A2 => (594.0, 420.0),
            Self::A1 => (841.0, 594.0),
        }
    }

    pub fn margins_mm(self) -> (f64, f64) {
        // Left margin = 20 mm (binding edge per TCVN 7285), other 3 edges = 5 mm (A4/A3) or 10 mm (A2/A1)
        match self {
            Self::A4 | Self::A3 => (20.0, 5.0),
            Self::A2 | Self::A1 => (20.0, 10.0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDimension {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub offset: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawingConfig {
    #[serde(default)]
    pub paper: PaperSize,
    /// "auto" or standard TCVN scale ("2:1", "1:1", "1:2", "1:2.5", "1:5", "1:10", "1:20")
    #[serde(default = "default_scale")]
    pub scale: String,
    #[serde(default = "default_true")]
    pub show_hidden: bool,
    #[serde(default = "default_true")]
    pub show_iso: bool,
    #[serde(default)]
    pub section_enabled: bool,
    #[serde(default = "default_sec_axis")]
    pub section_axis: SectionAxis,
    #[serde(default = "default_half")]
    pub section_ratio: f64,
    #[serde(default = "default_true")]
    pub show_bom: bool,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub drawing_no: String,
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub mass_text: String,
    #[serde(default)]
    pub designer: String,
    #[serde(default)]
    pub bom: Vec<BomItem>,
    #[serde(default)]
    pub user_dims: Vec<UserDimension>,
    /// Optional single-part isolation filter for standalone Detail Part sheets (`Tờ k / N`)
    #[serde(default)]
    pub part_filter: Option<String>,
    /// Sheet indicator printed in TCVN Title Block (e.g. "1/1", "2/8")
    #[serde(default = "default_sheet_label")]
    pub sheet_label: String,
    #[serde(default)]
    pub datums: Vec<DatumMarker>,
    #[serde(default)]
    pub gdts: Vec<GdtCallout>,
    #[serde(default)]
    pub features: Vec<FeatureCallout>,
    #[serde(default)]
    pub balloons: Vec<BomBalloon>,
    #[serde(default)]
    pub spec_tables: Vec<SpecTable>,
    /// Output drawing label language ("vi" | "en")
    #[serde(default)]
    pub lang: DrawingLang,
}

fn default_sheet_label() -> String {
    "1/1".to_owned()
}

fn default_scale() -> String {
    "auto".to_owned()
}
fn default_true() -> bool {
    true
}
fn default_sec_axis() -> SectionAxis {
    SectionAxis::Y
}
fn default_half() -> f64 {
    0.5
}

impl Default for DrawingConfig {
    fn default() -> Self {
        Self {
            paper: PaperSize::A3,
            scale: "auto".to_owned(),
            show_hidden: true,
            show_iso: true,
            section_enabled: false,
            section_axis: SectionAxis::Y,
            section_ratio: 0.5,
            show_bom: true,
            title: "BAN VE KY THUAT".to_owned(),
            drawing_no: "FM-00-00".to_owned(),
            material: "Thep hop kim".to_owned(),
            mass_text: "-".to_owned(),
            designer: "Ky su TK".to_owned(),
            bom: Vec::new(),
            user_dims: Vec::new(),
            part_filter: None,
            sheet_label: "1/1".to_owned(),
            datums: Vec::new(),
            gdts: Vec::new(),
            features: Vec::new(),
            balloons: Vec::new(),
            spec_tables: Vec::new(),
            lang: DrawingLang::Vi,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Outline,
    Hidden,
    Center,
    Hatch,
    Dim,
    TitleBlock,
}

impl Layer {
    pub fn dxf_name(self) -> &'static str {
        match self {
            Self::Outline => "OUTLINE",
            Self::Hidden => "HIDDEN",
            Self::Center => "CENTER",
            Self::Hatch => "HATCH",
            Self::Dim => "DIM",
            Self::TitleBlock => "TITLEBLOCK",
        }
    }

    pub fn stroke_mm(self) -> f64 {
        match self {
            Self::Outline => 0.55,
            Self::TitleBlock => 0.45,
            Self::Hidden | Self::Hatch | Self::Dim => 0.25,
            Self::Center => 0.20,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SheetLine {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub layer: Layer,
}

#[derive(Debug, Clone)]
pub struct SheetCircle {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub layer: Layer,
}

#[derive(Debug, Clone)]
pub struct SheetText {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub height_mm: f64,
    pub anchor: &'static str, // "start" | "middle" | "end"
    pub bold: bool,
    pub rotate_deg: f64,
    pub layer: Layer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetSnap {
    /// Physical sheet coordinates in mm (Y-down matching SVG)
    pub sx: f64,
    pub sy: f64,
    /// Model physical coordinates in mm (for true distance calculation)
    pub mx: f64,
    pub my: f64,
    pub view: String,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct SheetPoly {
    pub pts: Vec<(f64, f64)>,
    pub filled: bool,
    pub layer: Layer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawingOutput {
    pub paper_w_mm: f64,
    pub paper_h_mm: f64,
    pub scale_label: String,
    pub scale_factor: f64,
    pub svg: String,
    pub snaps: Vec<SheetSnap>,
    pub qc: QcValidationReport,
}

/// Internal sheet representation in physical millimeters (origin top-left, +X right, +Y down).
pub struct ComposedSheet {
    pub w_mm: f64,
    pub h_mm: f64,
    pub scale_label: String,
    pub scale_factor: f64,
    pub lines: Vec<SheetLine>,
    pub circles: Vec<SheetCircle>,
    pub polys: Vec<SheetPoly>,
    pub texts: Vec<SheetText>,
    pub snaps: Vec<SheetSnap>,
    pub qc: QcValidationReport,
}

const TCVN_SCALES: [(&str, f64); 11] = [
    ("5:1", 5.0),
    ("2:1", 2.0),
    ("1:1", 1.0),
    ("1:2", 0.5),
    ("1:2.5", 0.4),
    ("1:5", 0.2),
    ("1:10", 0.1),
    ("1:20", 0.05),
    ("1:50", 0.02),
    ("1:100", 0.01),
    ("1:200", 0.005),
];

fn resolve_scale(req: &str, model_w: f64, model_h: f64, avail_w: f64, avail_h: f64) -> (String, f64) {
    if req != "auto" {
        for &(lbl, fac) in &TCVN_SCALES {
            if lbl == req.trim() {
                return (lbl.to_owned(), fac);
            }
        }
    }
    for &(lbl, fac) in &TCVN_SCALES {
        if model_w * fac <= avail_w && model_h * fac <= avail_h {
            return (lbl.to_owned(), fac);
        }
    }
    ("1:200".to_owned(), 0.005)
}

fn push_rect(lines: &mut Vec<SheetLine>, x: f64, y: f64, w: f64, h: f64, layer: Layer) {
    lines.push(SheetLine { x1: x, y1: y, x2: x + w, y2: y, layer });
    lines.push(SheetLine { x1: x + w, y1: y, x2: x + w, y2: y + h, layer });
    lines.push(SheetLine { x1: x + w, y1: y + h, x2: x, y2: y + h, layer });
    lines.push(SheetLine { x1: x, y1: y + h, x2: x, y2: y, layer });
}

#[expect(clippy::too_many_arguments, reason = "internal helper taking explicit CAD dimension coordinates")]
fn push_dim_h(
    lines: &mut Vec<SheetLine>,
    texts: &mut Vec<SheetText>,
    x1: f64,
    x2: f64,
    y_dim: f64,
    y_ref1: f64,
    y_ref2: f64,
    label: String,
) {
    let ext = if y_dim < y_ref1 { -1.8 } else { 1.8 };
    lines.push(SheetLine { x1, y1: y_ref1, x2: x1, y2: y_dim + ext, layer: Layer::Dim });
    lines.push(SheetLine { x1: x2, y1: y_ref2, x2, y2: y_dim + ext, layer: Layer::Dim });
    lines.push(SheetLine { x1, y1: y_dim, x2, y2: y_dim, layer: Layer::Dim });
    // Crisp architectural/CAD arrow ticks
    let aw = 2.6;
    let ah = 0.85;
    lines.push(SheetLine { x1, y1: y_dim, x2: x1 + aw, y2: y_dim - ah, layer: Layer::Dim });
    lines.push(SheetLine { x1, y1: y_dim, x2: x1 + aw, y2: y_dim + ah, layer: Layer::Dim });
    lines.push(SheetLine { x1: x2, y1: y_dim, x2: x2 - aw, y2: y_dim - ah, layer: Layer::Dim });
    lines.push(SheetLine { x1: x2, y1: y_dim, x2: x2 - aw, y2: y_dim + ah, layer: Layer::Dim });
    texts.push(SheetText {
        x: 0.5 * (x1 + x2),
        y: y_dim - 1.4,
        text: label,
        height_mm: 3.2,
        anchor: "middle",
        bold: false,
        rotate_deg: 0.0,
        layer: Layer::Dim,
    });
}

#[expect(clippy::too_many_arguments, reason = "internal helper taking explicit CAD dimension coordinates")]
fn push_dim_v(
    lines: &mut Vec<SheetLine>,
    texts: &mut Vec<SheetText>,
    x_dim: f64,
    y1: f64,
    y2: f64,
    x_ref1: f64,
    x_ref2: f64,
    label: String,
) {
    let ext = if x_dim < x_ref1 { -1.8 } else { 1.8 };
    lines.push(SheetLine { x1: x_ref1, y1, x2: x_dim + ext, y2: y1, layer: Layer::Dim });
    lines.push(SheetLine { x1: x_ref2, y1: y2, x2: x_dim + ext, y2, layer: Layer::Dim });
    lines.push(SheetLine { x1: x_dim, y1, x2: x_dim, y2, layer: Layer::Dim });
    let aw = 2.6;
    let ah = 0.85;
    let (yt, yb) = if y1 < y2 { (y1, y2) } else { (y2, y1) };
    lines.push(SheetLine { x1: x_dim, y1: yt, x2: x_dim - ah, y2: yt + aw, layer: Layer::Dim });
    lines.push(SheetLine { x1: x_dim, y1: yt, x2: x_dim + ah, y2: yt + aw, layer: Layer::Dim });
    lines.push(SheetLine { x1: x_dim, y1: yb, x2: x_dim - ah, y2: yb - aw, layer: Layer::Dim });
    lines.push(SheetLine { x1: x_dim, y1: yb, x2: x_dim + ah, y2: yb - aw, layer: Layer::Dim });
    texts.push(SheetText {
        x: x_dim - 1.5,
        y: 0.5 * (yt + yb),
        text: label,
        height_mm: 3.2,
        anchor: "middle",
        bold: false,
        rotate_deg: -90.0,
        layer: Layer::Dim,
    });
}

/// Compose the full TCVN black-and-white sheet geometry from parts & config.
pub fn compose_sheet(all_parts: &[(String, PolyMesh)], cfg: &DrawingConfig) -> ComposedSheet {
    let filtered: Vec<(String, PolyMesh)>;
    let parts: &[(String, PolyMesh)] = if let Some(ref pf) = cfg.part_filter {
        filtered = all_parts
            .iter()
            .filter(|(name, _)| name == pf)
            .cloned()
            .collect();
        if filtered.is_empty() { all_parts } else { &filtered }
    } else {
        all_parts
    };
    let is_assembly = cfg.part_filter.is_none() && all_parts.len() > 1;
    let qc = validate_drawing_qc(cfg.lang, is_assembly, cfg.show_bom, &cfg.bom, &cfg.datums, &cfg.gdts, &cfg.balloons);

    let (w_mm, h_mm) = cfg.paper.dims_mm();
    let (ml, mo) = cfg.paper.margins_mm();
    let inner_x = ml;
    let inner_y = mo;
    let inner_w = w_mm - ml - mo;
    let inner_h = h_mm - 2.0 * mo;

    let mut lines: Vec<SheetLine> = Vec::new();
    let mut circles: Vec<SheetCircle> = Vec::new();
    let mut polys: Vec<SheetPoly> = Vec::new();
    let mut texts: Vec<SheetText> = Vec::new();
    let mut snaps: Vec<SheetSnap> = Vec::new();

    // TCVN 7285 outer paper border + inner thick drawing frame
    push_rect(&mut lines, 0.5, 0.5, w_mm - 1.0, h_mm - 1.0, Layer::Dim);
    push_rect(&mut lines, inner_x, inner_y, inner_w, inner_h, Layer::Outline);

    // Project 3 canonical First-Angle views (+ Iso if needed)
    let front = project_parts(parts, ViewKind::Front, cfg.show_hidden, 22.0);
    let top = project_parts(parts, ViewKind::Top, cfg.show_hidden, 22.0);
    let left = project_parts(parts, ViewKind::Left, cfg.show_hidden, 22.0);

    let fw = (front.max_x - front.min_x).max(1.0);
    let fh = (front.max_y - front.min_y).max(1.0);
    let tw = (top.max_x - top.min_x).max(1.0);
    let th = (top.max_y - top.min_y).max(1.0);
    let lw = (left.max_x - left.min_x).max(1.0);

    // Reserve title block & optional BOM on bottom-right (BOM only on assembly sheets)
    let tb_w = if cfg.paper == PaperSize::A4 { 140.0 } else { 185.0 };
    let tb_h = if cfg.paper == PaperSize::A4 { 32.0 } else { 55.0 };
    let bom_rows = if is_assembly && cfg.show_bom { cfg.bom.len().min(14) } else { 0 };
    let bom_h = if bom_rows > 0 { (bom_rows as f64 + 1.0) * 6.5 } else { 0.0 };

    // Calculate available drawing zone for Front + Left (horizontal) and Front + Top (vertical)
    let gap = 24.0;
    let pad = 18.0;
    let draw_w = (inner_w - 2.0 * pad - gap).max(80.0);
    let draw_h = (inner_h - 2.0 * pad - gap - tb_h * 0.55).max(80.0);

    let (scale_label, scale) = resolve_scale(&cfg.scale, fw.max(tw) + lw, fh + th, draw_w, draw_h);

    // Place Front (top-left), Left/Side (top-right, horizontally aligned!), Top (bottom-left, vertically aligned!)
    let fx0 = inner_x + pad;
    let fy0 = inner_y + pad + 6.0;
    let front_w_s = fw * scale;
    let front_h_s = fh * scale;

    let lx0 = fx0 + front_w_s + gap;
    let ly0 = fy0;

    let tx0 = fx0;
    let ty0 = fy0 + front_h_s + gap;

    let mut place_view = |v: &ProjectedView, ox: f64, oy: f64, vname: &str, label: &str| {
        let vh_s = (v.max_y - v.min_y).max(1.0) * scale;
        let vw_s = (v.max_x - v.min_x).max(1.0) * scale;
        for e in &v.edges {
            let sx1 = ox + (e.x1 - v.min_x) * scale;
            let sy1 = oy + (v.max_y - e.y1) * scale;
            let sx2 = ox + (e.x2 - v.min_x) * scale;
            let sy2 = oy + (v.max_y - e.y2) * scale;
            lines.push(SheetLine {
                x1: sx1,
                y1: sy1,
                x2: sx2,
                y2: sy2,
                layer: match e.kind {
                    EdgeKind::Visible => Layer::Outline,
                    EdgeKind::Hidden => Layer::Hidden,
                },
            });
        }
        // Centerlines (TCVN chain-thin)
        let cx = ox + vw_s * 0.5;
        let cy = oy + vh_s * 0.5;
        lines.push(SheetLine { x1: ox - 4.0, y1: cy, x2: ox + vw_s + 4.0, y2: cy, layer: Layer::Center });
        lines.push(SheetLine { x1: cx, y1: oy - 4.0, x2: cx, y2: oy + vh_s + 4.0, layer: Layer::Center });
        texts.push(SheetText {
            x: cx,
            y: oy - 5.5,
            text: label.to_owned(),
            height_mm: 3.6,
            anchor: "middle",
            bold: true,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
        for sp in &v.snaps {
            snaps.push(SheetSnap {
                sx: ox + (sp.x - v.min_x) * scale,
                sy: oy + (v.max_y - sp.y) * scale,
                mx: sp.x,
                my: sp.y,
                view: vname.to_owned(),
                label: sp.label.clone(),
            });
        }
    };

    let en = cfg.lang == DrawingLang::En;
    place_view(&front, fx0, fy0, "front", &format!("{} ({scale_label})", if en { "FRONT VIEW" } else { "HINH CHIEU DUNG" }));
    place_view(&left, lx0, ly0, "left", if en { "SIDE VIEW" } else { "HINH CHIEU CANH" });
    place_view(&top, tx0, ty0, "top", if en { "TOP VIEW" } else { "HINH CHIEU BANG" });

    // Automatic overall envelope dimensions (TCVN black-and-white)
    push_dim_h(&mut lines, &mut texts, fx0, fx0 + front_w_s, fy0 + front_h_s + 8.5, fy0 + front_h_s, fy0 + front_h_s, format!("{fw:.1}"));
    push_dim_v(&mut lines, &mut texts, fx0 - 8.5, fy0, fy0 + front_h_s, fx0, fx0, format!("{fh:.1}"));
    push_dim_h(&mut lines, &mut texts, lx0, lx0 + lw * scale, ly0 + front_h_s + 8.5, ly0 + front_h_s, ly0 + front_h_s, format!("{lw:.1}"));

    // 4th Quadrant: Dynamic Section A-A (with 45°/135° hatch) OR Isometric View
    let q4_x = lx0;
    let q4_y = ty0;
    let q4_avail_w = (inner_x + inner_w - q4_x - 6.0).max(30.0);
    let q4_avail_h = (inner_y + inner_h - tb_h - bom_h - q4_y - 8.0).max(28.0);

    if cfg.section_enabled {
        let hatch_pitch = (3.5 / scale).clamp(1.2, 25.0);
        let sec = slice_parts(parts, cfg.section_axis, cfg.section_ratio, hatch_pitch);
        let sw = (sec.max_x - sec.min_x).max(1.0);
        let sh = (sec.max_y - sec.min_y).max(1.0);
        let s_sec = scale.min(q4_avail_w / sw).min(q4_avail_h / sh);
        for seg in &sec.outlines {
            lines.push(SheetLine {
                x1: q4_x + (seg.x1 - sec.min_x) * s_sec,
                y1: q4_y + (sec.max_y - seg.y1) * s_sec,
                x2: q4_x + (seg.x2 - sec.min_x) * s_sec,
                y2: q4_y + (sec.max_y - seg.y2) * s_sec,
                layer: Layer::Outline,
            });
        }
        for h in &sec.hatches {
            lines.push(SheetLine {
                x1: q4_x + (h.x1 - sec.min_x) * s_sec,
                y1: q4_y + (sec.max_y - h.y1) * s_sec,
                x2: q4_x + (h.x2 - sec.min_x) * s_sec,
                y2: q4_y + (sec.max_y - h.y2) * s_sec,
                layer: Layer::Hatch,
            });
        }
        let ax_lbl = match cfg.section_axis {
            SectionAxis::X => "X",
            SectionAxis::Y => "Y",
            SectionAxis::Z => "Z",
        };
        texts.push(SheetText {
            x: q4_x + sw * s_sec * 0.5,
            y: q4_y - 4.5,
            text: format!("{} ({ax_lbl} = {:.1} mm)", if en { "SECTION A-A" } else { "MAT CAT A-A" }, sec.plane_pos),
            height_mm: 3.5,
            anchor: "middle",
            bold: true,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
    } else if cfg.show_iso {
        let iso = project_parts(parts, ViewKind::Iso, false, 24.0);
        let iw = (iso.max_x - iso.min_x).max(1.0);
        let ih = (iso.max_y - iso.min_y).max(1.0);
        let s_iso = (scale * 0.85).min(q4_avail_w / iw).min(q4_avail_h / ih);
        for e in &iso.edges {
            lines.push(SheetLine {
                x1: q4_x + (e.x1 - iso.min_x) * s_iso,
                y1: q4_y + (iso.max_y - e.y1) * s_iso,
                x2: q4_x + (e.x2 - iso.min_x) * s_iso,
                y2: q4_y + (iso.max_y - e.y2) * s_iso,
                layer: Layer::Outline,
            });
        }
        texts.push(SheetText {
            x: q4_x + iw * s_iso * 0.5,
            y: q4_y - 4.5,
            text: (if en { "ISOMETRIC VIEW" } else { "HINH CHIEU TRUC DO (ISO)" }).to_owned(),
            height_mm: 3.4,
            anchor: "middle",
            bold: true,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
    }

    // User-placed interactive 2-point dimensions
    for ud in &cfg.user_dims {
        let dx = (ud.x2 - ud.x1).abs();
        let dy = (ud.y2 - ud.y1).abs();
        if dx >= dy {
            let y_dim = ud.y1.min(ud.y2) - ud.offset.max(6.0);
            let (xa, xb, ya, yb) = if ud.x1 <= ud.x2 {
                (ud.x1, ud.x2, ud.y1, ud.y2)
            } else {
                (ud.x2, ud.x1, ud.y2, ud.y1)
            };
            push_dim_h(&mut lines, &mut texts, xa, xb, y_dim, ya, yb, ud.text.clone());
        } else {
            let x_dim = ud.x1.min(ud.x2) - ud.offset.max(6.0);
            let (ya, yb, xa, xb) = if ud.y1 <= ud.y2 {
                (ud.y1, ud.y2, ud.x1, ud.x2)
            } else {
                (ud.y2, ud.y1, ud.x2, ud.x1)
            };
            push_dim_v(&mut lines, &mut texts, x_dim, ya, yb, xa, xb, ud.text.clone());
        }
    }

    // -------------------------------------------------------------------------
    // ISO 1101 DATUM TRIANGLES, ANCHORED GD&T, DFM FEATURES, BOM BALLOONS & SPEC TABLES
    // -------------------------------------------------------------------------
    let push_arrow = |polys: &mut Vec<SheetPoly>, tx: f64, ty: f64, fx: f64, fy: f64| {
        let dx = fx - tx;
        let dy = fy - ty;
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let ux = dx / l;
        let uy = dy / l;
        let px = -uy;
        let py = ux;
        let al = 2.8;
        let aw = 0.85;
        polys.push(SheetPoly {
            pts: vec![
                (tx, ty),
                (tx + ux * al + px * aw, ty + uy * al + py * aw),
                (tx + ux * al - px * aw, ty + uy * al - py * aw),
            ],
            filled: true,
            layer: Layer::Dim,
        });
    };

    for dm in &cfg.datums {
        let dx = dm.bx - dm.tx;
        let dy = dm.by - dm.ty;
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let ux = dx / l;
        let uy = dy / l;
        let px = -uy;
        let py = ux;
        let tw = 2.4;
        let th = 3.2;
        polys.push(SheetPoly {
            pts: vec![
                (dm.tx + px * tw, dm.ty + py * tw),
                (dm.tx - px * tw, dm.ty - py * tw),
                (dm.tx + ux * th, dm.ty + uy * th),
            ],
            filled: true,
            layer: Layer::Dim,
        });
        let box_s = 6.2;
        lines.push(SheetLine { x1: dm.tx + ux * th, y1: dm.ty + uy * th, x2: dm.bx, y2: dm.by, layer: Layer::Dim });
        push_rect(&mut lines, dm.bx - box_s * 0.5, dm.by - box_s * 0.5, box_s, box_s, Layer::TitleBlock);
        texts.push(SheetText {
            x: dm.bx,
            y: dm.by + 1.3,
            text: dm.label.trim().to_ascii_uppercase(),
            height_mm: 3.4,
            anchor: "middle",
            bold: true,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
    }

    for g in &cfg.gdts {
        let fh = 6.4;
        let sym_w = 7.2;
        let use_phi = g.use_diameter && g.symbol.allows_diameter_prefix();
        let tol_txt = if use_phi { format!("Ø{}", g.tolerance) } else { g.tolerance.clone() };
        let tol_w = (tol_txt.len() as f64 * 2.1 + 5.0).max(13.0);
        let dw = 6.2;
        let total_w = sym_w + tol_w + (g.datums.len() as f64) * dw;

        let fx = if g.lx >= g.tx { g.lx } else { g.lx + total_w };
        let fy = g.ly + fh * 0.5;
        lines.push(SheetLine { x1: g.tx, y1: g.ty, x2: fx, y2: fy, layer: Layer::Dim });
        push_arrow(&mut polys, g.tx, g.ty, fx, fy);

        push_rect(&mut lines, g.lx, g.ly, total_w, fh, Layer::TitleBlock);
        lines.push(SheetLine { x1: g.lx + sym_w, y1: g.ly, x2: g.lx + sym_w, y2: g.ly + fh, layer: Layer::TitleBlock });
        texts.push(SheetText {
            x: g.lx + sym_w * 0.5,
            y: g.ly + 4.5,
            text: g.symbol.glyph().to_owned(),
            height_mm: 3.3,
            anchor: "middle",
            bold: true,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
        texts.push(SheetText {
            x: g.lx + sym_w + tol_w * 0.5,
            y: g.ly + 4.5,
            text: tol_txt,
            height_mm: 3.0,
            anchor: "middle",
            bold: false,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
        let mut cx = g.lx + sym_w + tol_w;
        for d in &g.datums {
            lines.push(SheetLine { x1: cx, y1: g.ly, x2: cx, y2: g.ly + fh, layer: Layer::TitleBlock });
            texts.push(SheetText {
                x: cx + dw * 0.5,
                y: g.ly + 4.5,
                text: d.trim().to_ascii_uppercase(),
                height_mm: 3.1,
                anchor: "middle",
                bold: true,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
            cx += dw;
        }
    }

    for f in &cfg.features {
        if f.kind.eq_ignore_ascii_case("roughness") {
            lines.push(SheetLine { x1: f.tx, y1: f.ty, x2: f.lx, y2: f.ly, layer: Layer::Dim });
            push_arrow(&mut polys, f.tx, f.ty, f.lx, f.ly);
            let x = f.lx;
            let y = f.ly;
            lines.push(SheetLine { x1: x - 2.2, y1: y - 3.6, x2: x, y2: y, layer: Layer::Dim });
            lines.push(SheetLine { x1: x, y1: y, x2: x + 3.6, y2: y - 6.8, layer: Layer::Dim });
            lines.push(SheetLine { x1: x - 1.1, y1: y - 1.8, x2: x + 1.8, y2: y - 1.8, layer: Layer::Dim });
            lines.push(SheetLine { x1: x + 3.6, y1: y - 6.8, x2: x + 13.5, y2: y - 6.8, layer: Layer::Dim });
            texts.push(SheetText {
                x: x + 8.5,
                y: y - 7.6,
                text: f.text.clone(),
                height_mm: 2.8,
                anchor: "middle",
                bold: false,
                rotate_deg: 0.0,
                layer: Layer::Dim,
            });
        } else {
            let shelf_w = (f.text.len() as f64 * 1.9 + 4.0).max(14.0);
            let sx_end = if f.lx >= f.tx { f.lx + shelf_w } else { f.lx - shelf_w };
            lines.push(SheetLine { x1: f.tx, y1: f.ty, x2: f.lx, y2: f.ly, layer: Layer::Dim });
            lines.push(SheetLine { x1: f.lx, y1: f.ly, x2: sx_end, y2: f.ly, layer: Layer::Dim });
            push_arrow(&mut polys, f.tx, f.ty, f.lx, f.ly);
            texts.push(SheetText {
                x: 0.5 * (f.lx + sx_end),
                y: f.ly - 1.2,
                text: f.text.clone(),
                height_mm: 2.9,
                anchor: "middle",
                bold: false,
                rotate_deg: 0.0,
                layer: Layer::Dim,
            });
        }
    }

    for b in &cfg.balloons {
        let shelf = 8.5;
        let sx_end = if b.lx >= b.tx { b.lx + shelf } else { b.lx - shelf };
        lines.push(SheetLine { x1: b.tx, y1: b.ty, x2: b.lx, y2: b.ly, layer: Layer::Dim });
        lines.push(SheetLine { x1: b.lx, y1: b.ly, x2: sx_end, y2: b.ly, layer: Layer::Dim });
        circles.push(SheetCircle { cx: b.tx, cy: b.ty, r: 0.85, layer: Layer::Outline });
        texts.push(SheetText {
            x: 0.5 * (b.lx + sx_end),
            y: b.ly - 1.2,
            text: b.item_id.to_string(),
            height_mm: 3.4,
            anchor: "middle",
            bold: true,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
    }

    if !cfg.spec_tables.is_empty() {
        let st_w = if cfg.paper == PaperSize::A4 { 92.0 } else { 118.0 };
        let st_x = inner_x + inner_w - st_w - 4.0;
        let mut cur_y = inner_y + 4.0;
        let row_h = 5.6;
        for tbl in &cfg.spec_tables {
            let h = (tbl.rows.len() as f64 + 1.0) * row_h;
            push_rect(&mut lines, st_x, cur_y, st_w, h, Layer::Outline);
            lines.push(SheetLine { x1: st_x, y1: cur_y + row_h, x2: st_x + st_w, y2: cur_y + row_h, layer: Layer::Outline });
            texts.push(SheetText {
                x: st_x + st_w * 0.5,
                y: cur_y + 4.0,
                text: tbl.title.clone(),
                height_mm: 2.7,
                anchor: "middle",
                bold: true,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
            let split_x = st_x + st_w * 0.58;
            lines.push(SheetLine { x1: split_x, y1: cur_y + row_h, x2: split_x, y2: cur_y + h, layer: Layer::TitleBlock });
            for (ri, (k, v)) in tbl.rows.iter().enumerate() {
                let ry = cur_y + ((ri + 1) as f64) * row_h;
                lines.push(SheetLine { x1: st_x, y1: ry + row_h, x2: st_x + st_w, y2: ry + row_h, layer: Layer::TitleBlock });
                texts.push(SheetText {
                    x: st_x + 2.0,
                    y: ry + 4.0,
                    text: k.clone(),
                    height_mm: 2.4,
                    anchor: "start",
                    bold: false,
                    rotate_deg: 0.0,
                    layer: Layer::TitleBlock,
                });
                texts.push(SheetText {
                    x: split_x + 2.0,
                    y: ry + 4.0,
                    text: v.clone(),
                    height_mm: 2.4,
                    anchor: "start",
                    bold: true,
                    rotate_deg: 0.0,
                    layer: Layer::TitleBlock,
                });
            }
            cur_y += h + 4.0;
        }
    }

    // Standard Vietnamese TCVN 7285 Title Block (bottom-right)
    let tb_x = inner_x + inner_w - tb_w;
    let tb_y = inner_y + inner_h - tb_h;
    push_rect(&mut lines, tb_x, tb_y, tb_w, tb_h, Layer::Outline);
    let left_col = if cfg.paper == PaperSize::A4 { 48.0 } else { 65.0 };
    let r_x = tb_x + left_col;
    lines.push(SheetLine { x1: r_x, y1: tb_y, x2: r_x, y2: tb_y + tb_h, layer: Layer::Outline });

    // Left signature rows
    let n_rows = if cfg.paper == PaperSize::A4 { 4 } else { 5 };
    let row_h = tb_h / (n_rows as f64);
    let sig_c1 = tb_x + left_col * 0.42;
    lines.push(SheetLine { x1: sig_c1, y1: tb_y, x2: sig_c1, y2: tb_y + tb_h, layer: Layer::TitleBlock });
    let sig_labels = if en {
        ["Drawn", "Checked", "Std", "Approved", "Date"]
    } else {
        ["Thiet ke", "Kiem tra", "T.Chuan", "Duyet", "Ngay"]
    };
    let designer_txt = if cfg.designer.is_empty() {
        if en { "Engineer" } else { "Ky su TK" }
    } else {
        cfg.designer.as_str()
    };
    for (r, sig_label) in sig_labels.iter().enumerate().take(n_rows) {
        let ry = tb_y + (r as f64) * row_h;
        if r > 0 {
            lines.push(SheetLine { x1: tb_x, y1: ry, x2: r_x, y2: ry, layer: Layer::TitleBlock });
        }
        texts.push(SheetText {
            x: tb_x + 2.0,
            y: ry + row_h * 0.72,
            text: (*sig_label).to_owned(),
            height_mm: 2.6,
            anchor: "start",
            bold: false,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
        if r == 0 {
            texts.push(SheetText {
                x: sig_c1 + 2.0,
                y: ry + row_h * 0.72,
                text: designer_txt.to_owned(),
                height_mm: 2.6,
                anchor: "start",
                bold: false,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
        }
    }

    // Right title block grid
    let rw = tb_w - left_col;
    let y_mid = tb_y + tb_h * 0.45;
    let y_sub = tb_y + tb_h * 0.68;
    let y_bot = tb_y + tb_h * 0.84;
    lines.push(SheetLine { x1: r_x, y1: y_mid, x2: tb_x + tb_w, y2: y_mid, layer: Layer::Outline });
    lines.push(SheetLine { x1: r_x, y1: y_sub, x2: tb_x + tb_w, y2: y_sub, layer: Layer::TitleBlock });
    lines.push(SheetLine { x1: r_x, y1: y_bot, x2: tb_x + tb_w, y2: y_bot, layer: Layer::TitleBlock });

    let c_mat = r_x + rw * 0.45;
    let c_mass = r_x + rw * 0.68;
    let c_sc = r_x + rw * 0.85;
    for cx in [c_mat, c_mass, c_sc] {
        lines.push(SheetLine { x1: cx, y1: y_sub, x2: cx, y2: tb_y + tb_h, layer: Layer::TitleBlock });
    }

    let title_str = if cfg.title.is_empty() {
        if en { "ENGINEERING DRAWING" } else { "BAN VE KY THUAT TCVN" }
    } else {
        cfg.title.as_str()
    };
    let dwg_str = if cfg.drawing_no.is_empty() { "FM-00-00" } else { cfg.drawing_no.as_str() };
    let mat_str = if cfg.material.is_empty() { "-" } else { cfg.material.as_str() };
    let mass_str = if cfg.mass_text.is_empty() { "-" } else { cfg.mass_text.as_str() };

    texts.push(SheetText {
        x: r_x + rw * 0.5,
        y: tb_y + tb_h * 0.28,
        text: title_str.to_owned(),
        height_mm: if cfg.paper == PaperSize::A4 { 3.6 } else { 4.8 },
        anchor: "middle",
        bold: true,
        rotate_deg: 0.0,
        layer: Layer::TitleBlock,
    });
    texts.push(SheetText {
        x: r_x + 3.0,
        y: y_mid + (y_sub - y_mid) * 0.72,
        text: format!("{}{dwg_str}", if en { "DWG NO: " } else { "KY HIEU: " }),
        height_mm: 3.1,
        anchor: "start",
        bold: true,
        rotate_deg: 0.0,
        layer: Layer::TitleBlock,
    });

    // First-Angle Projection symbol (Chiếu góc thứ nhất — chuẩn Việt Nam)
    let sym_cy = 0.5 * (y_mid + y_sub);
    let sym_cx = tb_x + tb_w - 8.5;
    circles.push(SheetCircle { cx: sym_cx, cy: sym_cy, r: 3.2, layer: Layer::TitleBlock });
    circles.push(SheetCircle { cx: sym_cx, cy: sym_cy, r: 1.6, layer: Layer::TitleBlock });
    let tx_l = sym_cx - 14.0;
    let tx_r = sym_cx - 6.5;
    lines.push(SheetLine { x1: tx_l, y1: sym_cy - 1.6, x2: tx_r, y2: sym_cy - 3.2, layer: Layer::TitleBlock });
    lines.push(SheetLine { x1: tx_r, y1: sym_cy - 3.2, x2: tx_r, y2: sym_cy + 3.2, layer: Layer::TitleBlock });
    lines.push(SheetLine { x1: tx_r, y1: sym_cy + 3.2, x2: tx_l, y2: sym_cy + 1.6, layer: Layer::TitleBlock });
    lines.push(SheetLine { x1: tx_l, y1: sym_cy + 1.6, x2: tx_l, y2: sym_cy - 1.6, layer: Layer::TitleBlock });
    lines.push(SheetLine { x1: tx_l - 2.0, y1: sym_cy, x2: sym_cx + 4.5, y2: sym_cy, layer: Layer::Center });

    let sheet_str = if cfg.sheet_label.is_empty() { "1/1" } else { cfg.sheet_label.as_str() };
    for (x, lbl, val) in [
        (0.5 * (r_x + c_mat), if en { "Material" } else { "Vat lieu" }, mat_str),
        (0.5 * (c_mat + c_mass), if en { "Mass" } else { "Khoi luong" }, mass_str),
        (0.5 * (c_mass + c_sc), if en { "Scale" } else { "Ti le" }, scale_label.as_str()),
        (0.5 * (c_sc + tb_x + tb_w), if en { "Sheet" } else { "To" }, sheet_str),
    ] {
        texts.push(SheetText {
            x,
            y: y_sub + (y_bot - y_sub) * 0.72,
            text: lbl.to_owned(),
            height_mm: 2.3,
            anchor: "middle",
            bold: false,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
        texts.push(SheetText {
            x,
            y: y_bot + (tb_y + tb_h - y_bot) * 0.72,
            text: val.to_owned(),
            height_mm: 2.7,
            anchor: "middle",
            bold: true,
            rotate_deg: 0.0,
            layer: Layer::TitleBlock,
        });
    }

    // Black-and-white BOM table sitting flush on top of Title Block
    if bom_rows > 0 {
        let bom_y = tb_y - bom_h;
        push_rect(&mut lines, tb_x, bom_y, tb_w, bom_h, Layer::Outline);
        let rh = 6.5;
        lines.push(SheetLine { x1: tb_x, y1: bom_y + rh, x2: tb_x + tb_w, y2: bom_y + rh, layer: Layer::Outline });
        let bc1 = tb_x + 12.0;
        let bc2 = tb_x + tb_w * 0.54;
        let bc3 = tb_x + tb_w * 0.64;
        for cx in [bc1, bc2, bc3] {
            lines.push(SheetLine { x1: cx, y1: bom_y, x2: cx, y2: bom_y + bom_h, layer: Layer::TitleBlock });
        }
        for (x, h) in [
            (0.5 * (tb_x + bc1), if en { "Item" } else { "TT" }),
            (0.5 * (bc1 + bc2), if en { "Part Name" } else { "Ten chi tiet" }),
            (0.5 * (bc2 + bc3), if en { "Qty" } else { "SL" }),
            (0.5 * (bc3 + tb_x + tb_w), if en { "Material" } else { "Vat lieu" }),
        ] {
            texts.push(SheetText {
                x,
                y: bom_y + 4.6,
                text: h.to_owned(),
                height_mm: 2.6,
                anchor: "middle",
                bold: true,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
        }
        for (idx, item) in cfg.bom.iter().take(bom_rows).enumerate() {
            let ry = bom_y + ((idx + 1) as f64) * rh;
            lines.push(SheetLine { x1: tb_x, y1: ry + rh, x2: tb_x + tb_w, y2: ry + rh, layer: Layer::TitleBlock });
            texts.push(SheetText {
                x: 0.5 * (tb_x + bc1),
                y: ry + 4.6,
                text: item.id.to_string(),
                height_mm: 2.4,
                anchor: "middle",
                bold: false,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
            texts.push(SheetText {
                x: bc1 + 2.0,
                y: ry + 4.6,
                text: item.name.chars().take(28).collect(),
                height_mm: 2.4,
                anchor: "start",
                bold: false,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
            texts.push(SheetText {
                x: 0.5 * (bc2 + bc3),
                y: ry + 4.6,
                text: item.qty.to_string(),
                height_mm: 2.4,
                anchor: "middle",
                bold: false,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
            texts.push(SheetText {
                x: bc3 + 2.0,
                y: ry + 4.6,
                text: item.material.chars().take(18).collect(),
                height_mm: 2.4,
                anchor: "start",
                bold: false,
                rotate_deg: 0.0,
                layer: Layer::TitleBlock,
            });
        }
    }

    ComposedSheet { w_mm, h_mm, scale_label, scale_factor: scale, lines, circles, polys, texts, snaps, qc }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Export 100% pure black-and-white (`#000000` on `#ffffff`) TCVN vector SVG.
pub fn export_tcvn_svg(sheet: &ComposedSheet) -> String {
    let mut svg = String::with_capacity(32_768);
    let _ = writeln!(
        svg,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.1}mm\" height=\"{:.1}mm\" viewBox=\"0 0 {:.2} {:.2}\">",
        sheet.w_mm, sheet.h_mm, sheet.w_mm, sheet.h_mm
    );
    svg.push_str(
        "<defs><style>\
         .bg{fill:#ffffff}\
         .l-out{fill:none;stroke:#000000;stroke-width:0.55;stroke-linecap:round}\
         .l-hid{fill:none;stroke:#000000;stroke-width:0.25;stroke-dasharray:2.4,1.2}\
         .l-cen{fill:none;stroke:#000000;stroke-width:0.20;stroke-dasharray:6.0,1.4,0.8,1.4}\
         .l-hat{fill:none;stroke:#000000;stroke-width:0.22}\
         .l-dim{fill:none;stroke:#000000;stroke-width:0.25}\
         .l-tb{fill:none;stroke:#000000;stroke-width:0.38}\
         .t{font-family:'ISOCPEUR','Arial Narrow',Arial,sans-serif;fill:#000000}\
         </style></defs>\n",
    );
    let _ = writeln!(
        svg,
        "<rect x=\"0\" y=\"0\" width=\"{:.2}\" height=\"{:.2}\" class=\"bg\"/>",
        sheet.w_mm, sheet.h_mm
    );

    for ln in &sheet.lines {
        let cls = match ln.layer {
            Layer::Outline => "l-out",
            Layer::Hidden => "l-hid",
            Layer::Center => "l-cen",
            Layer::Hatch => "l-hat",
            Layer::Dim => "l-dim",
            Layer::TitleBlock => "l-tb",
        };
        let _ = writeln!(
            svg,
            "<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" class=\"{cls}\"/>",
            ln.x1, ln.y1, ln.x2, ln.y2
        );
    }
    for c in &sheet.circles {
        let _ = writeln!(
            svg,
            "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" class=\"l-tb\"/>",
            c.cx, c.cy, c.r
        );
    }
    for poly in &sheet.polys {
        if poly.pts.len() >= 3 {
            let mut pts_s = String::new();
            for (i, (px, py)) in poly.pts.iter().enumerate() {
                if i > 0 {
                    pts_s.push(' ');
                }
                let _ = write!(pts_s, "{px:.2},{py:.2}");
            }
            let fill = if poly.filled { "#000000" } else { "none" };
            let _ = writeln!(svg, "<polygon points=\"{pts_s}\" fill=\"{fill}\" stroke=\"#000000\" stroke-width=\"0.25\"/>");
        }
    }
    for t in &sheet.texts {
        let weight = if t.bold { " font-weight=\"700\"" } else { "" };
        let tf = if t.rotate_deg.abs() > 0.1 {
            format!(" transform=\"rotate({:.1} {:.2} {:.2})\"", t.rotate_deg, t.x, t.y)
        } else {
            String::new()
        };
        let _ = writeln!(
            svg,
            "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"{:.2}\" text-anchor=\"{}\"{weight}{tf} class=\"t\">{}</text>",
            t.x,
            t.y,
            t.height_mm,
            t.anchor,
            xml_escape(&t.text)
        );
    }
    svg.push_str("</svg>\n");
    svg
}

/// High-level helper returning SVG + interactive snap points + live ISO 1101/BOM QC report for Forma Studio UI.
pub fn compose_tcvn_drawing(parts: &[(String, PolyMesh)], cfg: &DrawingConfig) -> DrawingOutput {
    let sheet = compose_sheet(parts, cfg);
    let svg = export_tcvn_svg(&sheet);
    DrawingOutput {
        paper_w_mm: sheet.w_mm,
        paper_h_mm: sheet.h_mm,
        scale_label: sheet.scale_label,
        scale_factor: sheet.scale_factor,
        svg,
        snaps: sheet.snaps,
        qc: sheet.qc,
    }
}

fn pdf_escape_ascii(s: &str) -> String {
    // Standard PDF Helvetica WinAnsi fallback: replace non-ASCII cleanly for deterministic print safety
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let c = match ch {
            'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ' | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'A',
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ' | 'ẩ' | 'ẫ' | 'ậ' => 'a',
            'Đ' => 'D',
            'đ' => 'd',
            'È' | 'É' | 'Ẻ' | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'E',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' => 'e',
            'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'I',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ' | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'O',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'Ù' | 'Ú' | 'Ủ' | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'U',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' => 'u',
            'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'Y',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'Ø' | 'ø' => 'D',
            '×' => 'x',
            '–' | '—' => '-',
            '(' => {
                out.push_str("\\(");
                continue;
            }
            ')' => {
                out.push_str("\\)");
                continue;
            }
            '\\' => {
                out.push_str("\\\\");
                continue;
            }
            x if x.is_ascii() => x,
            _ => ' ',
        };
        out.push(c);
    }
    out
}

/// Export exact physical millimeter vector PDF 1.4 (zero external dependencies, print-ready A1-A4).
pub fn export_tcvn_pdf(sheet: &ComposedSheet) -> Vec<u8> {
    let pt = 72.0 / 25.4; // mm -> PDF points
    let pw = sheet.w_mm * pt;
    let ph = sheet.h_mm * pt;

    let mut stream = String::with_capacity(65_536);
    stream.push_str("0 0 0 RG 0 0 0 rg 1 J 1 j\n");
    for ln in &sheet.lines {
        let w = ln.layer.stroke_mm() * pt;
        let dash = match ln.layer {
            Layer::Hidden => "[6 3] 0 d",
            Layer::Center => "[14 3 2 3] 0 d",
            _ => "[] 0 d",
        };
        let _ = writeln!(
            stream,
            "{w:.2} w {dash} {:.2} {:.2} m {:.2} {:.2} l S",
            ln.x1 * pt,
            ph - ln.y1 * pt,
            ln.x2 * pt,
            ph - ln.y2 * pt
        );
    }
    for c in &sheet.circles {
        let k = 0.552_284_75 * c.r * pt;
        let cx = c.cx * pt;
        let cy = ph - c.cy * pt;
        let r = c.r * pt;
        let _ = writeln!(
            stream,
            "1.0 w [] 0 d {:.2} {:.2} m {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c S",
            cx + r, cy,
            cx + r, cy + k, cx + k, cy + r, cx, cy + r,
            cx - k, cy + r, cx - r, cy + k, cx - r, cy,
            cx - r, cy - k, cx - k, cy - r, cx, cy - r,
            cx + k, cy - r, cx + r, cy - k, cx + r, cy
        );
    }
    for poly in &sheet.polys {
        if let Some(&(x0, y0)) = poly.pts.first() {
            let _ = write!(stream, "0.6 w [] 0 d {:.2} {:.2} m ", x0 * pt, ph - y0 * pt);
            for &(px, py) in poly.pts.iter().skip(1) {
                let _ = write!(stream, "{:.2} {:.2} l ", px * pt, ph - py * pt);
            }
            let _ = writeln!(stream, "h {}", if poly.filled { "f" } else { "S" });
        }
    }
    for t in &sheet.texts {
        let fs = (t.height_mm * pt).max(5.0);
        let txt = pdf_escape_ascii(&t.text);
        let approx_w = (txt.len() as f64) * fs * 0.52;
        let px = t.x * pt
            - match t.anchor {
                "middle" => approx_w * 0.5,
                "end" => approx_w,
                _ => 0.0,
            };
        let py = ph - t.y * pt;
        if t.rotate_deg.abs() > 1.0 {
            let rad = (-t.rotate_deg).to_radians();
            let (cs, sn) = (rad.cos(), rad.sin());
            let _ = writeln!(
                stream,
                "BT /F1 {fs:.2} Tf {cs:.4} {sn:.4} {:.4} {cs:.4} {:.2} {:.2} Tm ({txt}) Tj ET",
                -sn,
                t.x * pt,
                py
            );
        } else {
            let _ = writeln!(stream, "BT /F1 {fs:.2} Tf 1 0 0 1 {px:.2} {py:.2} Tm ({txt}) Tj ET");
        }
    }

    let mut pdf = Vec::with_capacity(stream.len() + 1024);
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offs = Vec::new();
    let objs = [
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_owned(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_owned(),
        format!(
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n"
        ),
        "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_owned(),
        format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            stream
        ),
    ];
    for o in &objs {
        offs.push(pdf.len());
        pdf.extend_from_slice(o.as_bytes());
    }
    let xref_off = pdf.len();
    let _ = write!(
        &mut String::new(),
        "" // keep std::fmt::Write live
    );
    let mut tail = String::new();
    let _ = writeln!(tail, "xref\n0 {}", objs.len() + 1);
    tail.push_str("0000000000 65535 f \n");
    for off in offs {
        let _ = writeln!(tail, "{off:010} 00000 n ");
    }
    let _ = writeln!(
        tail,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF",
        objs.len() + 1
    );
    pdf.extend_from_slice(tail.as_bytes());
    pdf
}

/// Export standard AutoCAD ASCII DXF (R12/R2000 compatible) with named layers (`OUTLINE`, `HIDDEN`, `CENTER`, `HATCH`, `DIM`, `TITLEBLOCK`).
pub fn export_tcvn_dxf(sheet: &ComposedSheet) -> String {
    let mut dxf = String::with_capacity(65_536);
    dxf.push_str("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n");
    dxf.push_str("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n3\n");
    dxf.push_str("0\nLTYPE\n2\nCONTINUOUS\n70\n0\n3\nSolid\n72\n65\n73\n0\n40\n0.0\n");
    dxf.push_str("0\nLTYPE\n2\nDASHED\n70\n0\n3\nHidden\n72\n65\n73\n2\n40\n3.6\n49\n2.4\n49\n-1.2\n");
    dxf.push_str("0\nLTYPE\n2\nCENTER\n70\n0\n3\nCenter\n72\n65\n73\n4\n40\n9.6\n49\n6.0\n49\n-1.4\n49\n0.8\n49\n-1.4\n");
    dxf.push_str("0\nENDTAB\n0\nTABLE\n2\nLAYER\n70\n6\n");
    for (name, ltype, color) in [
        ("OUTLINE", "CONTINUOUS", 7),
        ("HIDDEN", "DASHED", 8),
        ("CENTER", "CENTER", 8),
        ("HATCH", "CONTINUOUS", 8),
        ("DIM", "CONTINUOUS", 7),
        ("TITLEBLOCK", "CONTINUOUS", 7),
    ] {
        let _ = write!(dxf, "0\nLAYER\n2\n{name}\n70\n0\n62\n{color}\n6\n{ltype}\n");
    }
    dxf.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");

    let h = sheet.h_mm;
    for ln in &sheet.lines {
        let _ = write!(
            dxf,
            "0\nLINE\n8\n{}\n10\n{:.3}\n20\n{:.3}\n11\n{:.3}\n21\n{:.3}\n",
            ln.layer.dxf_name(),
            ln.x1,
            h - ln.y1,
            ln.x2,
            h - ln.y2
        );
    }
    for c in &sheet.circles {
        let _ = write!(
            dxf,
            "0\nCIRCLE\n8\n{}\n10\n{:.3}\n20\n{:.3}\n40\n{:.3}\n",
            c.layer.dxf_name(),
            c.cx,
            h - c.cy,
            c.r
        );
    }
    for poly in &sheet.polys {
        for win in poly.pts.windows(2) {
            let _ = write!(
                dxf,
                "0\nLINE\n8\n{}\n10\n{:.3}\n20\n{:.3}\n11\n{:.3}\n21\n{:.3}\n",
                poly.layer.dxf_name(),
                win[0].0,
                h - win[0].1,
                win[1].0,
                h - win[1].1
            );
        }
        if let (Some(first), Some(last)) = (poly.pts.first(), poly.pts.last()) {
            let _ = write!(
                dxf,
                "0\nLINE\n8\n{}\n10\n{:.3}\n20\n{:.3}\n11\n{:.3}\n21\n{:.3}\n",
                poly.layer.dxf_name(),
                last.0,
                h - last.1,
                first.0,
                h - first.1
            );
        }
    }
    for t in &sheet.texts {
        let _ = write!(
            dxf,
            "0\nTEXT\n8\n{}\n10\n{:.3}\n20\n{:.3}\n40\n{:.3}\n50\n{:.1}\n1\n{}\n",
            t.layer.dxf_name(),
            t.x,
            h - t.y,
            t.height_mm,
            -t.rotate_deg,
            t.text
        );
    }
    dxf.push_str("0\nENDSEC\n0\nEOF\n");
    dxf
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::GdtSymbol;
    use crate::stamp::{FormaStamp, TrackMode};
    use forma_core::primitives::{make_box, make_pipe};

    #[test]
    fn stamp_roundtrip_and_tcvn_exports() {
        let part = make_pipe(40.0, 20.0, 60.0, 32, 0).expect("pipe");
        let glb = forma_core::export::write_glb_bytes_with_unit(&part, true, forma_core::Unit::Millimeter)
            .expect("glb export");

        let stamp = FormaStamp {
            track: TrackMode::Cad,
            title: "ONG LOT TEST".to_owned(),
            drawing_no: "FM-TEST-01".to_owned(),
            material: "42CrMo4".to_owned(),
            mass_kg: Some(1.42),
            ..FormaStamp::default()
        };
        let stamped = crate::stamp::write_glb_stamp(&glb, &stamp).expect("stamp glb");
        let back = crate::stamp::read_glb_stamp(&stamped).expect("read stamp");
        assert_eq!(back.track, TrackMode::Cad);
        assert_eq!(back.drawing_no, "FM-TEST-01");

        let (parts, stats) = crate::stamp::read_glb_parts_and_stats(&stamped, true).expect("parse glb");
        assert!(!parts.is_empty());
        assert!(stats.total_triangles > 0);

        let cfg = DrawingConfig {
            paper: PaperSize::A3,
            section_enabled: true,
            section_axis: SectionAxis::Z,
            section_ratio: 0.5,
            title: "ONG LOT TEST".to_owned(),
            drawing_no: "FM-TEST-01".to_owned(),
            ..DrawingConfig::default()
        };
        let sheet = compose_sheet(&parts, &cfg);
        let svg = export_tcvn_svg(&sheet);
        assert!(svg.contains("<svg") && svg.contains("</svg>"));
        for (i, _) in svg.match_indices('#') {
            let hex = svg.get(i..i + 7).unwrap_or("");
            assert!(hex == "#000000" || hex == "#ffffff", "Non-TCVN color found: {hex}");
        }

        let pdf = export_tcvn_pdf(&sheet);
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));

        let dxf = export_tcvn_dxf(&sheet);
        assert!(dxf.contains("OUTLINE") && dxf.contains("HATCH") && dxf.contains("EOF"));

        let bx = make_box(100.0, 60.0, 40.0, 0);
        let v = project_parts(&[("box".to_owned(), bx)], ViewKind::Front, true, 22.0);
        assert!(!v.edges.is_empty());
    }

    #[test]
    fn iso1101_gdt_qc_bom_and_part_isolation() {
        let p1 = make_pipe(40.0, 15.0, 50.0, 24, 0).expect("pipe 1");
        let p2 = make_box(80.0, 80.0, 20.0, 0);
        let parts = vec![("gear_sun".to_owned(), p1), ("housing".to_owned(), p2)];

        // 1. Assembly QC checks: illegal Ø on Runout, missing Datum B, missing BOM balloons
        let cfg = DrawingConfig {
            paper: PaperSize::A3,
            show_bom: true,
            bom: vec![
                BomItem { id: 1, name: "gear_sun".to_owned(), qty: 1, material: "18CrNiMo7-6".to_owned(), note: String::new() },
                BomItem { id: 2, name: "housing".to_owned(), qty: 1, material: "EN-GJS-500".to_owned(), note: String::new() },
            ],
            datums: vec![DatumMarker { label: "A".to_owned(), tx: 60.0, ty: 80.0, bx: 60.0, by: 95.0 }],
            gdts: vec![GdtCallout {
                symbol: GdtSymbol::Runout,
                tolerance: "0.012".to_owned(),
                use_diameter: true, // ILLEGAL per ISO 1101!
                datums: vec!["A".to_owned(), "B".to_owned()],
                tx: 90.0,
                ty: 60.0,
                lx: 115.0,
                ly: 40.0,
            }],
            features: vec![
                FeatureCallout { kind: "roughness".to_owned(), text: "Ra 0.4".to_owned(), tx: 85.0, ty: 70.0, lx: 105.0, ly: 55.0 },
                FeatureCallout { kind: "chamfer".to_owned(), text: "C1.5x45°".to_owned(), tx: 75.0, ty: 75.0, lx: 95.0, ly: 65.0 },
            ],
            balloons: vec![BomBalloon { item_id: 1, tx: 70.0, ty: 70.0, lx: 50.0, ly: 40.0 }],
            spec_tables: vec![SpecTable {
                title: "THONG SO CHE TAO & KIEM TRA BANH RANG".to_owned(),
                rows: vec![
                    ("Mo-dun phap tuyen m".to_owned(), "3.5 mm".to_owned()),
                    ("So rang Z / x".to_owned(), "20 / +0.25".to_owned()),
                    ("Phap tuyen chung W3".to_owned(), "27.42 ±0.03 mm".to_owned()),
                ],
            }],
            ..DrawingConfig::default()
        };

        let sheet = compose_sheet(&parts, &cfg);
        assert_eq!(sheet.qc.invalid_gdt_diameter_count, 1);
        assert_eq!(sheet.qc.missing_datums, vec!["B".to_owned()]);
        assert_eq!(sheet.qc.bom_covered, 1);
        assert_eq!(sheet.qc.bom_total, 2);
        assert_eq!(sheet.qc.missing_bom_ids, vec![2]);
        assert!(!sheet.polys.is_empty());

        let svg = export_tcvn_svg(&sheet);
        // Must auto-strip Ø from Runout while keeping tolerance value and spec table
        assert!(!svg.contains("Ø0.012"), "Illegal Ø must be stripped from runout GD&T");
        assert!(svg.contains("0.012") && svg.contains("Ra 0.4") && svg.contains("27.42"));
        for (i, _) in svg.match_indices('#') {
            let hex = svg.get(i..i + 7).unwrap_or("");
            assert!(hex == "#000000" || hex == "#ffffff", "Non-TCVN color found: {hex}");
        }

        // 2. Single-part isolation: disables BOM parity check and isolates geometry
        let iso_cfg = DrawingConfig {
            part_filter: Some("gear_sun".to_owned()),
            sheet_label: "2/3".to_owned(),
            lang: DrawingLang::En,
            ..cfg
        };
        let iso_sheet = compose_sheet(&parts, &iso_cfg);
        assert_eq!(iso_sheet.qc.bom_total, 0);
        let iso_svg = export_tcvn_svg(&iso_sheet);
        assert!(iso_svg.contains("2/3") && iso_svg.contains("FRONT VIEW"));
    }
}
