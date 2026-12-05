//! ISO 1101 / TCVN 5906 Metrology-Valid Annotations, DFM Feature Callouts,
//! BOM-to-Balloon Traceability, Generalized Inspection Spec Tables & Automated QC Validator.

use crate::stamp::BomItem;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// ISO 1101 / TCVN 5906 Geometric Characteristic Symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GdtSymbol {
    Position,         // ⌖
    Concentricity,    // ⌾
    Runout,           // ↗  (NEVER allows Ø prefix!)
    TotalRunout,      // ↗↗ (NEVER allows Ø prefix!)
    Perpendicularity, // ⊥
    Parallelism,      // ∥
    Flatness,         // ▱  (NEVER allows Ø prefix!)
    Roundness,        // ○  (NEVER allows Ø prefix!)
    Cylindricity,     // ⌭  (NEVER allows Ø prefix!)
    Straightness,     // —
}

impl GdtSymbol {
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Position => "⌖",
            Self::Concentricity => "⌾",
            Self::Runout => "↗",
            Self::TotalRunout => "↗↗",
            Self::Perpendicularity => "⊥",
            Self::Parallelism => "∥",
            Self::Flatness => "▱",
            Self::Roundness => "○",
            Self::Cylindricity => "⌭",
            Self::Straightness => "—",
        }
    }

    /// Strict ISO 1101 rule: only cylindrical/coaxial tolerance zones permit the `Ø` prefix.
    /// Circular/total runout, roundness, cylindricity, and flatness NEVER take `Ø`.
    pub fn allows_diameter_prefix(self) -> bool {
        matches!(
            self,
            Self::Position | Self::Concentricity | Self::Perpendicularity | Self::Parallelism | Self::Straightness
        )
    }

    pub fn requires_datum(self) -> bool {
        matches!(
            self,
            Self::Runout | Self::TotalRunout | Self::Concentricity | Self::Perpendicularity | Self::Parallelism
        )
    }
}

/// ISO 1101 Datum Feature Symbol: filled black triangle anchored on geometry `(tx, ty)` + boxed letter at `(bx, by)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatumMarker {
    pub label: String,
    pub tx: f64,
    pub ty: f64,
    pub bx: f64,
    pub by: f64,
}

/// Anchored ISO 1101 GD&T Feature Control Frame with mandatory leader arrow to controlled surface `(tx, ty)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GdtCallout {
    pub symbol: GdtSymbol,
    pub tolerance: String,
    #[serde(default)]
    pub use_diameter: bool,
    #[serde(default)]
    pub datums: Vec<String>,
    pub tx: f64,
    pub ty: f64,
    pub lx: f64,
    pub ly: f64,
}

/// Anchored Manufacturing Feature Callout (chamfer, fillet, grinding undercut DIN 509, thread, or TCVN 2511 Ra).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureCallout {
    /// "chamfer" | "fillet" | "undercut" | "thread" | "roughness" | "note"
    pub kind: String,
    pub text: String,
    pub tx: f64,
    pub ty: f64,
    pub lx: f64,
    pub ly: f64,
}

/// Standard TCVN Assembly BOM Position Leader (filled dot on part `(tx, ty)` + horizontal shelf at `(lx, ly)`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BomBalloon {
    pub item_id: u32,
    pub tx: f64,
    pub ty: f64,
    pub lx: f64,
    pub ly: f64,
}

/// Generalized shop-floor inspection / manufacturing specification table (gears, splines, threads, heat treatment, etc.).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpecTable {
    pub title: String,
    pub rows: Vec<(String, String)>,
}

/// Real-time QC audit report returned alongside every rendered TCVN sheet.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct QcValidationReport {
    pub warnings: Vec<String>,
    pub bom_covered: usize,
    pub bom_total: usize,
    pub missing_bom_ids: Vec<u32>,
    pub missing_datums: Vec<String>,
    pub invalid_gdt_diameter_count: usize,
}

/// Drawing annotation / UI language for labels & QC messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DrawingLang {
    #[default]
    Vi,
    En,
}

/// Validate ISO 1101 GD&T rules (no illegal `Ø` on runout/roundness/flatness, every referenced Datum exists)
/// and 100% BOM-to-Balloon parity on assembly sheets.
pub fn validate_drawing_qc(
    lang: DrawingLang,
    is_assembly: bool,
    show_bom: bool,
    bom: &[BomItem],
    datums: &[DatumMarker],
    gdts: &[GdtCallout],
    balloons: &[BomBalloon],
) -> QcValidationReport {
    let mut rep = QcValidationReport::default();
    let en = lang == DrawingLang::En;

    let defined_datums: BTreeSet<String> = datums
        .iter()
        .map(|d| d.label.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut missing_d = BTreeSet::new();
    for (idx, g) in gdts.iter().enumerate() {
        if g.use_diameter && !g.symbol.allows_diameter_prefix() {
            rep.invalid_gdt_diameter_count += 1;
            let g_glyph = g.symbol.glyph();
            let n = idx + 1;
            rep.warnings.push(if en {
                format!("ISO 1101: GD&T #{n} ({g_glyph}) must NOT use Ø prefix (automatically stripped on export).")
            } else {
                format!("ISO 1101: GD&T #{n} ({g_glyph}) khong duoc dung ky hieu Ø (da tu dong bo Ø khi xuat).")
            });
        }
        if g.symbol.requires_datum() && g.datums.is_empty() {
            let g_glyph = g.symbol.glyph();
            let n = idx + 1;
            rep.warnings.push(if en {
                format!("ISO 1101: GD&T #{n} ({g_glyph}) requires at least one Datum reference.")
            } else {
                format!("ISO 1101: GD&T #{n} ({g_glyph}) bat buoc phai tham chieu it nhat 1 chuan Datum.")
            });
        }
        for d in &g.datums {
            let key = d.trim().to_ascii_uppercase();
            if !key.is_empty() && !defined_datums.contains(&key) {
                missing_d.insert(key);
            }
        }
    }
    for md in missing_d {
        rep.warnings.push(if en {
            format!("ISO 1101: Datum [{md}] is referenced in GD&T frame but has no triangle Datum symbol placed on the drawing.")
        } else {
            format!("ISO 1101: Chuan Datum [{md}] duoc goi trong khung GD&T nhung chua gan ky hieu tam giac tren hinh.")
        });
        rep.missing_datums.push(md);
    }

    if is_assembly && show_bom && !bom.is_empty() {
        rep.bom_total = bom.len();
        let called: BTreeSet<u32> = balloons.iter().map(|b| b.item_id).collect();
        for item in bom {
            if called.contains(&item.id) {
                rep.bom_covered += 1;
            } else {
                rep.missing_bom_ids.push(item.id);
            }
        }
        if !rep.missing_bom_ids.is_empty() {
            rep.warnings.push(if en {
                format!(
                    "BOM: Only {}/{} items have position balloons (missing items: {:?}).",
                    rep.bom_covered, rep.bom_total, rep.missing_bom_ids
                )
            } else {
                format!(
                    "BOM: Moi danh so {}/{} muc (con thieu TT: {:?}).",
                    rep.bom_covered, rep.bom_total, rep.missing_bom_ids
                )
            });
        }
    }

    rep
}
