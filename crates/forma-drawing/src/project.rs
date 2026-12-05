//! Sharp-edge & silhouette extraction + Spatial-Grid Hidden-Line Removal (HLR)
//! for TCVN First-Angle Orthographic & Isometric projections.

use forma_core::math::Vec3;
use forma_core::PolyMesh;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewKind {
    Front,
    Top,
    Left,
    Iso,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeKind {
    Visible,
    Hidden,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ProjectedEdge {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub kind: EdgeKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapPoint {
    pub x: f64,
    pub y: f64,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectedView {
    pub kind: ViewKind,
    pub edges: Vec<ProjectedEdge>,
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
    pub snaps: Vec<SnapPoint>,
}

/// Camera orthonormal basis `(u_axis, v_axis, toward_viewer_axis)` in Z-up CAD coordinates.
/// Matches Vietnamese TCVN First-Angle Projection alignment:
/// - Front: u=+X, v=+Z, view_dir=-Y (looking toward +Y)
/// - Top (placed BELOW Front): u=+X, v=-Y, view_dir=+Z (looking toward -Z)
/// - Left (placed RIGHT of Front): u=-Y, v=+Z, view_dir=-X (looking toward +X)
/// - Iso: standard 30-deg isometric view
fn view_basis(kind: ViewKind) -> (Vec3, Vec3, Vec3) {
    match kind {
        ViewKind::Front => (Vec3::X, Vec3::Z, Vec3::new(0.0, -1.0, 0.0)),
        ViewKind::Top => (Vec3::X, Vec3::new(0.0, -1.0, 0.0), Vec3::Z),
        ViewKind::Left => (Vec3::new(0.0, -1.0, 0.0), Vec3::Z, Vec3::new(-1.0, 0.0, 0.0)),
        ViewKind::Iso => {
            let dir = Vec3::new(1.0, -1.0, 0.85).normalized();
            let u = Vec3::Z.cross(dir).normalized();
            let v = dir.cross(u).normalized();
            (u, v, dir)
        }
    }
}

#[inline]
fn quantize(p: Vec3) -> (i64, i64, i64) {
    (
        (p.x * 10_000.0).round() as i64,
        (p.y * 10_000.0).round() as i64,
        (p.z * 10_000.0).round() as i64,
    )
}

#[derive(Clone, Copy)]
struct Tri2D {
    ax: f64,
    ay: f64,
    az: f64,
    bx: f64,
    by: f64,
    bz: f64,
    cx: f64,
    cy: f64,
    cz: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    max_z: f64,
}

impl Tri2D {
    fn from_pts(a: [f64; 3], b: [f64; 3], c: [f64; 3]) -> Option<Self> {
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-8 {
            return None;
        }
        Some(Self {
            ax: a[0],
            ay: a[1],
            az: a[2],
            bx: b[0],
            by: b[1],
            bz: b[2],
            cx: c[0],
            cy: c[1],
            cz: c[2],
            min_x: a[0].min(b[0]).min(c[0]),
            max_x: a[0].max(b[0]).max(c[0]),
            min_y: a[1].min(b[1]).min(c[1]),
            max_y: a[1].max(b[1]).max(c[1]),
            max_z: a[2].max(b[2]).max(c[2]),
        })
    }

    #[inline]
    fn depth_at(&self, px: f64, py: f64) -> Option<f64> {
        if px < self.min_x || px > self.max_x || py < self.min_y || py > self.max_y {
            return None;
        }
        let v0x = self.cx - self.ax;
        let v0y = self.cy - self.ay;
        let v1x = self.bx - self.ax;
        let v1y = self.by - self.ay;
        let v2x = px - self.ax;
        let v2y = py - self.ay;

        let dot00 = v0x * v0x + v0y * v0y;
        let dot01 = v0x * v1x + v0y * v1y;
        let dot02 = v0x * v2x + v0y * v2y;
        let dot11 = v1x * v1x + v1y * v1y;
        let dot12 = v1x * v2x + v1y * v2y;

        let denom = dot00 * dot11 - dot01 * dot01;
        if denom.abs() < 1e-12 {
            return None;
        }
        let inv = 1.0 / denom;
        let u = (dot11 * dot02 - dot01 * dot12) * inv;
        let v = (dot00 * dot12 - dot01 * dot02) * inv;
        if u >= -1e-4 && v >= -1e-4 && (u + v) <= 1.0 + 1e-4 {
            let w = 1.0 - u - v;
            Some(w * self.az + v * self.bz + u * self.cz)
        } else {
            None
        }
    }
}

struct OccGrid {
    nx: usize,
    ny: usize,
    min_x: f64,
    min_y: f64,
    inv_dx: f64,
    inv_dy: f64,
    tris: Vec<Tri2D>,
    cells: Vec<Vec<u32>>,
}

impl OccGrid {
    fn build(tris: Vec<Tri2D>, min_x: f64, max_x: f64, min_y: f64, max_y: f64) -> Self {
        let nx = 48usize;
        let ny = 48usize;
        let span_x = (max_x - min_x).max(1e-3);
        let span_y = (max_y - min_y).max(1e-3);
        let inv_dx = (nx as f64) / span_x;
        let inv_dy = (ny as f64) / span_y;
        let mut cells = vec![Vec::new(); nx * ny];

        for (ti, t) in tris.iter().enumerate() {
            let ix0 = (((t.min_x - min_x) * inv_dx).floor() as isize).clamp(0, (nx - 1) as isize) as usize;
            let ix1 = (((t.max_x - min_x) * inv_dx).floor() as isize).clamp(0, (nx - 1) as isize) as usize;
            let iy0 = (((t.min_y - min_y) * inv_dy).floor() as isize).clamp(0, (ny - 1) as isize) as usize;
            let iy1 = (((t.max_y - min_y) * inv_dy).floor() as isize).clamp(0, (ny - 1) as isize) as usize;
            for iy in iy0..=iy1 {
                let row = iy * nx;
                for ix in ix0..=ix1 {
                    cells[row + ix].push(ti as u32);
                }
            }
        }
        Self { nx, ny, min_x, min_y, inv_dx, inv_dy, tris, cells }
    }

    #[inline]
    fn is_occluded(&self, px: f64, py: f64, pz: f64, eps: f64) -> bool {
        let ix = (((px - self.min_x) * self.inv_dx).floor() as isize).clamp(0, (self.nx - 1) as isize) as usize;
        let iy = (((py - self.min_y) * self.inv_dy).floor() as isize).clamp(0, (self.ny - 1) as isize) as usize;
        for &ti in &self.cells[iy * self.nx + ix] {
            let tri = &self.tris[ti as usize];
            if tri.max_z <= pz + eps {
                continue;
            }
            if let Some(tz) = tri.depth_at(px, py) {
                if tz > pz + eps {
                    return true;
                }
            }
        }
        false
    }
}

/// Project multi-part CAD geometry into crisp silhouette + crease edges with optional Hidden-Line Removal.
pub fn project_parts(
    parts: &[(String, PolyMesh)],
    kind: ViewKind,
    include_hidden: bool,
    crease_deg: f64,
) -> ProjectedView {
    let (u_ax, v_ax, view_dir) = view_basis(kind);
    let cos_thresh = crease_deg.to_radians().cos();

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;

    let mut occ_tris: Vec<Tri2D> = Vec::new();
    let mut raw_edges: Vec<([f64; 3], [f64; 3])> = Vec::new();
    let mut snaps: Vec<SnapPoint> = Vec::new();

    for (part_name, mesh) in parts {
        if mesh.verts.is_empty() || mesh.faces.is_empty() {
            continue;
        }
        // Weld coincident vertices within part so crease/silhouette adjacency is exact
        let mut weld_map: HashMap<(i64, i64, i64), usize> = HashMap::with_capacity(mesh.verts.len());
        let mut welded: Vec<Vec3> = Vec::with_capacity(mesh.verts.len());
        let mut remap: Vec<usize> = Vec::with_capacity(mesh.verts.len());
        let mut p_min_x = f64::INFINITY;
        let mut p_max_x = f64::NEG_INFINITY;
        let mut p_min_y = f64::INFINITY;
        let mut p_max_y = f64::NEG_INFINITY;

        for &v in &mesh.verts {
            let pu = v.dot(u_ax);
            let pv = v.dot(v_ax);
            let pz = v.dot(view_dir);
            min_x = min_x.min(pu);
            max_x = max_x.max(pu);
            min_y = min_y.min(pv);
            max_y = max_y.max(pv);
            min_z = min_z.min(pz);
            max_z = max_z.max(pz);
            p_min_x = p_min_x.min(pu);
            p_max_x = p_max_x.max(pu);
            p_min_y = p_min_y.min(pv);
            p_max_y = p_max_y.max(pv);

            let key = quantize(v);
            let idx = *weld_map.entry(key).or_insert_with(|| {
                let id = welded.len();
                welded.push(v);
                id
            });
            remap.push(idx);
        }

        if p_min_x.is_finite() && snaps.len() < 48 {
            snaps.push(SnapPoint {
                x: (p_min_x + p_max_x) * 0.5,
                y: (p_min_y + p_max_y) * 0.5,
                label: part_name.clone(),
            });
        }

        // Build triangle normals & edge-to-face adjacency
        let mut edge_normals: HashMap<(usize, usize), Vec<Vec3>> = HashMap::new();
        for face in &mesh.faces {
            if face.verts.len() < 3 {
                continue;
            }
            let v0 = remap[face.verts[0]];
            for i in 1..(face.verts.len() - 1) {
                let v1 = remap[face.verts[i]];
                let v2 = remap[face.verts[i + 1]];
                if v0 == v1 || v1 == v2 || v2 == v0 {
                    continue;
                }
                let p0 = welded[v0];
                let p1 = welded[v1];
                let p2 = welded[v2];
                let n = (p1 - p0).cross(p2 - p0);
                let nl = n.len();
                if nl < 1e-10 {
                    continue;
                }
                let n = n / nl;

                // Collect front-facing triangles for HLR occlusion
                if n.dot(view_dir) > 1e-5 {
                    let q0 = [p0.dot(u_ax), p0.dot(v_ax), p0.dot(view_dir)];
                    let q1 = [p1.dot(u_ax), p1.dot(v_ax), p1.dot(view_dir)];
                    let q2 = [p2.dot(u_ax), p2.dot(v_ax), p2.dot(view_dir)];
                    if let Some(t2d) = Tri2D::from_pts(q0, q1, q2) {
                        occ_tris.push(t2d);
                    }
                }

                for (a, b) in [(v0, v1), (v1, v2), (v2, v0)] {
                    let ek = if a < b { (a, b) } else { (b, a) };
                    edge_normals.entry(ek).or_default().push(n);
                }
            }
        }

        // Keep ONLY sharp crease edges, silhouette contour edges, or open boundary edges
        for ((a, b), ns) in edge_normals {
            let keep = if ns.len() == 1 {
                true
            } else if ns.len() == 2 {
                let n0 = ns[0];
                let n1 = ns[1];
                let crease = n0.dot(n1) < cos_thresh;
                let d0 = n0.dot(view_dir);
                let d1 = n1.dot(view_dir);
                let silhouette = (d0 > 1e-5 && d1 <= 1e-5) || (d1 > 1e-5 && d0 <= 1e-5);
                crease || silhouette
            } else {
                true
            };
            if keep {
                let pa = welded[a];
                let pb = welded[b];
                let qa = [pa.dot(u_ax), pa.dot(v_ax), pa.dot(view_dir)];
                let qb = [pb.dot(u_ax), pb.dot(v_ax), pb.dot(view_dir)];
                let seg_len_sq = (qb[0] - qa[0]).powi(2) + (qb[1] - qa[1]).powi(2);
                if seg_len_sq > 1e-4 {
                    raw_edges.push((qa, qb));
                }
            }
        }
    }

    if !min_x.is_finite() {
        return ProjectedView {
            kind,
            edges: Vec::new(),
            min_x: 0.0,
            max_x: 0.0,
            min_y: 0.0,
            max_y: 0.0,
            snaps: Vec::new(),
        };
    }

    // Add outer envelope snap points (corners + midpoints) first so they are always reachable
    let cx = (min_x + max_x) * 0.5;
    let cy = (min_y + max_y) * 0.5;
    let mut final_snaps = vec![
        SnapPoint { x: min_x, y: min_y, label: "Goc duoi-trai".to_owned() },
        SnapPoint { x: max_x, y: min_y, label: "Goc duoi-phai".to_owned() },
        SnapPoint { x: min_x, y: max_y, label: "Goc tren-trai".to_owned() },
        SnapPoint { x: max_x, y: max_y, label: "Goc tren-phai".to_owned() },
        SnapPoint { x: cx, y: cy, label: "Tam hinh chieu".to_owned() },
        SnapPoint { x: cx, y: min_y, label: "Canh duoi".to_owned() },
        SnapPoint { x: cx, y: max_y, label: "Canh tren".to_owned() },
        SnapPoint { x: min_x, y: cy, label: "Canh trai".to_owned() },
        SnapPoint { x: max_x, y: cy, label: "Canh phai".to_owned() },
    ];
    final_snaps.extend(snaps);

    let grid = OccGrid::build(occ_tris, min_x, max_x, min_y, max_y);
    let depth_eps = ((max_z - min_z).max(1.0)) * 2.5e-3;
    let diag = ((max_x - min_x).powi(2) + (max_y - min_y).powi(2)).sqrt().max(1.0);

    let mut edges: Vec<ProjectedEdge> = Vec::with_capacity(raw_edges.len());
    for (qa, qb) in raw_edges {
        let seg_len = ((qb[0] - qa[0]).powi(2) + (qb[1] - qa[1]).powi(2)).sqrt();
        // Split longer edges into up to 4 sub-segments for crisp partial occlusion transitions
        let n_sub = if seg_len > diag * 0.12 {
            4usize
        } else if seg_len > diag * 0.04 {
            2usize
        } else {
            1usize
        };
        for s in 0..n_sub {
            let t0 = (s as f64) / (n_sub as f64);
            let t1 = ((s + 1) as f64) / (n_sub as f64);
            let tm = 0.5 * (t0 + t1);
            let mx = qa[0] + (qb[0] - qa[0]) * tm;
            let my = qa[1] + (qb[1] - qa[1]) * tm;
            let mz = qa[2] + (qb[2] - qa[2]) * tm;
            let hidden = grid.is_occluded(mx, my, mz, depth_eps);
            if hidden && !include_hidden {
                continue;
            }
            edges.push(ProjectedEdge {
                x1: qa[0] + (qb[0] - qa[0]) * t0,
                y1: qa[1] + (qb[1] - qa[1]) * t0,
                x2: qa[0] + (qb[0] - qa[0]) * t1,
                y2: qa[1] + (qb[1] - qa[1]) * t1,
                kind: if hidden { EdgeKind::Hidden } else { EdgeKind::Visible },
            });
        }
    }

    ProjectedView {
        kind,
        edges,
        min_x,
        max_x,
        min_y,
        max_y,
        snaps: final_snaps,
    }
}
