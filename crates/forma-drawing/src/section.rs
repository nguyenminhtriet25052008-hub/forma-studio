//! Dynamic X / Y / Z arbitrary plane section slicer with alternating 45° / 135°
//! clipped TCVN cross-hatching per solid part.

use forma_core::math::Vec3;
use forma_core::PolyMesh;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SectionAxis {
    X,
    Y,
    Z,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Seg2D {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionResult {
    pub axis: SectionAxis,
    pub plane_pos: f64,
    pub outlines: Vec<Seg2D>,
    pub hatches: Vec<Seg2D>,
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

#[inline]
fn axis_coord(p: Vec3, axis: SectionAxis) -> f64 {
    match axis {
        SectionAxis::X => p.x,
        SectionAxis::Y => p.y,
        SectionAxis::Z => p.z,
    }
}

#[inline]
fn to_plane_2d(p: Vec3, axis: SectionAxis) -> (f64, f64) {
    match axis {
        SectionAxis::X => (-p.y, p.z),
        SectionAxis::Y => (p.x, p.z),
        SectionAxis::Z => (p.x, -p.y),
    }
}

fn slice_triangle(p0: Vec3, p1: Vec3, p2: Vec3, axis: SectionAxis, plane: f64) -> Option<Seg2D> {
    let d0 = axis_coord(p0, axis) - plane;
    let d1 = axis_coord(p1, axis) - plane;
    let d2 = axis_coord(p2, axis) - plane;
    // Slight tie-break eps so coplanar vertices stay consistent without double-counting
    let s0 = if d0.abs() < 1e-7 { 1e-7 } else { d0 };
    let s1 = if d1.abs() < 1e-7 { 1e-7 } else { d1 };
    let s2 = if d2.abs() < 1e-7 { 1e-7 } else { d2 };

    let mut pts = [(0.0f64, 0.0f64); 2];
    let mut n = 0usize;
    for (pa, sa, pb, sb) in [(p0, s0, p1, s1), (p1, s1, p2, s2), (p2, s2, p0, s0)] {
        if (sa > 0.0 && sb < 0.0) || (sa < 0.0 && sb > 0.0) {
            let t = sa / (sa - sb);
            let hit = pa.lerp(pb, t);
            if n < 2 {
                pts[n] = to_plane_2d(hit, axis);
                n += 1;
            }
        }
    }
    if n == 2 {
        let dx = pts[1].0 - pts[0].0;
        let dy = pts[1].1 - pts[0].1;
        if dx * dx + dy * dy > 1e-8 {
            return Some(Seg2D { x1: pts[0].0, y1: pts[0].1, x2: pts[1].0, y2: pts[1].1 });
        }
    }
    None
}

/// Generate clipped hatch segments inside a closed 2D outline set using even-odd scanline intersection.
fn hatch_outline(segs: &[Seg2D], angle_deg: f64, spacing: f64) -> Vec<Seg2D> {
    if segs.is_empty() || spacing <= 1e-4 {
        return Vec::new();
    }
    let rad = angle_deg.to_radians();
    let c = rad.cos();
    let s = rad.sin();

    // Rotate segments by -angle so hatch lines become horizontal y = const
    let mut rsegs: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(segs.len());
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for seg in segs {
        let rx1 = seg.x1 * c + seg.y1 * s;
        let ry1 = -seg.x1 * s + seg.y1 * c;
        let rx2 = seg.x2 * c + seg.y2 * s;
        let ry2 = -seg.x2 * s + seg.y2 * c;
        y_min = y_min.min(ry1).min(ry2);
        y_max = y_max.max(ry1).max(ry2);
        rsegs.push((rx1, ry1, rx2, ry2));
    }

    let mut out = Vec::new();
    let mut y = (y_min / spacing).floor() * spacing + spacing * 0.5;
    let mut xs: Vec<f64> = Vec::new();
    while y < y_max {
        xs.clear();
        for &(x1, y1, x2, y2) in &rsegs {
            if (y1 <= y && y2 > y) || (y2 <= y && y1 > y) {
                let t = (y - y1) / (y2 - y1);
                xs.push(x1 + t * (x2 - x1));
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.chunks_exact(2) {
            let xa = pair[0];
            let xb = pair[1];
            if xb - xa > 1e-3 {
                // Rotate back by +angle
                out.push(Seg2D {
                    x1: xa * c - y * s,
                    y1: xa * s + y * c,
                    x2: xb * c - y * s,
                    y2: xb * s + y * c,
                });
            }
        }
        y += spacing;
    }
    out
}

/// Slice all parts along `axis` at normalized position `ratio` in `0.0..=1.0` (between global min/max).
pub fn slice_parts(
    parts: &[(String, PolyMesh)],
    axis: SectionAxis,
    ratio: f64,
    hatch_spacing: f64,
) -> SectionResult {
    let mut ax_min = f64::INFINITY;
    let mut ax_max = f64::NEG_INFINITY;
    for (_, mesh) in parts {
        for &v in &mesh.verts {
            let c = axis_coord(v, axis);
            ax_min = ax_min.min(c);
            ax_max = ax_max.max(c);
        }
    }
    if !ax_min.is_finite() {
        return SectionResult {
            axis,
            plane_pos: 0.0,
            outlines: Vec::new(),
            hatches: Vec::new(),
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
        };
    }

    let clamped = ratio.clamp(0.01, 0.99);
    let plane_pos = ax_min + (ax_max - ax_min) * clamped;

    let mut outlines = Vec::new();
    let mut hatches = Vec::new();
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for (part_idx, (_, mesh)) in parts.iter().enumerate() {
        let mut p_segs = Vec::new();
        for face in &mesh.faces {
            if face.verts.len() < 3 {
                continue;
            }
            let p0 = mesh.verts[face.verts[0]];
            for i in 1..(face.verts.len() - 1) {
                let p1 = mesh.verts[face.verts[i]];
                let p2 = mesh.verts[face.verts[i + 1]];
                if let Some(seg) = slice_triangle(p0, p1, p2, axis, plane_pos) {
                    min_x = min_x.min(seg.x1).min(seg.x2);
                    max_x = max_x.max(seg.x1).max(seg.x2);
                    min_y = min_y.min(seg.y1).min(seg.y2);
                    max_y = max_y.max(seg.y1).max(seg.y2);
                    p_segs.push(seg);
                }
            }
        }
        if !p_segs.is_empty() {
            // Alternate 45° and 135° TCVN cross-hatching across adjacent mating parts
            let angle = if part_idx % 2 == 0 { 45.0 } else { 135.0 };
            let p_hatch = hatch_outline(&p_segs, angle, hatch_spacing);
            outlines.extend(p_segs);
            hatches.extend(p_hatch);
        }
    }

    if !min_x.is_finite() {
        min_x = 0.0;
        max_x = 0.0;
        min_y = 0.0;
        max_y = 0.0;
    }

    SectionResult { axis, plane_pos, outlines, hatches, min_x, max_x, min_y, max_y }
}
