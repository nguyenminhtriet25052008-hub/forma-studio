//! forma-drawing: Pure-Rust 3D-to-2D TCVN Technical Drawing Engine & Track Stamp Metadata.
//!
//! Capabilities:
//! - Read/write embedded `asset.extras.forma_stamp` inside GLB & `# @forma:track=` inside `.forma`
//! - Clean crease + silhouette edge extraction & spatial-grid hidden-line removal (HLR)
//! - First-Angle orthographic projection (TCVN) + Isometric view + 2D snap points + Per-Part Isolation
//! - Dynamic X/Y/Z cross-section slicing with alternating 45°/135° clipped TCVN hatching
//! - ISO 1101 anchored GD&T, Datum triangles, DFM feature/Ra callouts, BOM balloons, Inspection Spec Tables & QC Validator
//! - 100% pure black-and-white TCVN 7285/8-24/7286 exporters: SVG, exact-mm PDF 1.4, and AutoCAD DXF

pub mod annotations;
pub mod export_tcvn;
pub mod project;
pub mod section;
pub mod stamp;

pub use annotations::{
    BomBalloon, DatumMarker, DrawingLang, FeatureCallout, GdtCallout, GdtSymbol,
    QcValidationReport, SpecTable, validate_drawing_qc,
};
pub use export_tcvn::{
    DrawingConfig, DrawingOutput, PaperSize, UserDimension, compose_tcvn_drawing,
    export_tcvn_dxf, export_tcvn_pdf, export_tcvn_svg,
};
pub use project::{EdgeKind, ProjectedEdge, ProjectedView, SnapPoint, ViewKind, project_parts};
pub use section::{SectionAxis, SectionResult, slice_parts};
pub use stamp::{
    BomItem, FormaStamp, GlbAssetStats, TrackMode, parse_forma_header, read_glb_parts_and_stats,
    read_glb_stamp, write_glb_stamp,
};
