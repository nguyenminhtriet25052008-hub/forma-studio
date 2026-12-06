//! Spatial constraint & geometric inspection queries for LLM agents:
//! - `clearance(a, b)`: exact 3D minimum surface distance + collision/overlap detection
//! - `section_z(mesh, z)`: exact 2D horizontal cross-section area, perimeter, loop count, and bounds
//! - `align_mesh` & `place_on_mesh`: relational placement eliminating manual offset arithmetic.

use crate::math::{Aabb, Vec3};
use crate::mesh::PolyMesh;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;
use std::f64::consts::PI;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClearanceReport {
    pub min_distance: f64,
    pub intersecting: bool,
    pub closest_a: [f64; 3],
    pub closest_b: [f64; 3],
    pub aabb_gap: [f64; 3],
}

impl ClearanceReport {
    pub fn summary(&self, a_name: &str, b_name: &str) -> String {
        if self.intersecting {
            format!(
                "clearance({a_name}, {b_name}): INTERSECTING (min_dist=0.0000, aabb_gap=[{:.3},{:.3},{:.3}])",
                self.aabb_gap[0], self.aabb_gap[1], self.aabb_gap[2]
            )
        } else {
            format!(
                "clearance({a_name}, {b_name}): CLEAR min_dist={:.4} closest_a=[{:.3},{:.3},{:.3}] closest_b=[{:.3},{:.3},{:.3}]",
                self.min_distance,
                self.closest_a[0], self.closest_a[1], self.closest_a[2],
                self.closest_b[0], self.closest_b[1], self.closest_b[2],
            )
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionReport {
    pub z: f64,
    pub area: f64,
    pub perimeter: f64,
    pub loops: usize,
    pub bbox_min: [f64; 2],
    pub bbox_max: [f64; 2],
    pub size: [f64; 2],
}

impl SectionReport {
    pub fn summary(&self, name: &str) -> String {
        format!(
            "section({name}, z={:.3}): loops={} area={:.4} perim={:.4} xy=[{:.3},{:.3}]..[{:.3},{:.3}] size=[{:.3},{:.3}]",
            self.z,
            self.loops,
            self.area,
            self.perimeter,
            self.bbox_min[0], self.bbox_min[1],
            self.bbox_max[0], self.bbox_max[1],
            self.size[0], self.size[1],
        )
    }
}

struct FastTri {
    v: [Vec3; 3],
    aabb: Aabb,
}

fn mesh_tris(m: &PolyMesh) -> Vec<FastTri> {
    let mut out = Vec::with_capacity(m.faces.len() * 2);
    for fi in 0..m.faces.len() {
        for [a, b, c] in m.triangulate_face(fi) {
            let va = m.verts[a];
            let vb = m.verts[b];
            let vc = m.verts[c];
            out.push(FastTri {
                v: [va, vb, vc],
                aabb: Aabb {
                    min: va.min(vb).min(vc),
                    max: va.max(vb).max(vc),
                },
            });
        }
    }
    out
}

#[inline]
fn aabb_dist_sq(a: &Aabb, b: &Aabb) -> f64 {
    let dx = (a.min.x - b.max.x).max(b.min.x - a.max.x).max(0.0);
    let dy = (a.min.y - b.max.y).max(b.min.y - a.max.y).max(0.0);
    let dz = (a.min.z - b.max.z).max(b.min.z - a.max.z).max(0.0);
    dx * dx + dy * dy + dz * dz
}

/// Closest point on triangle `(a, b, c)` to point `p` (Ericson, Real-Time Collision Detection).
#[inline]
pub(crate) fn closest_pt_on_tri(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}

/// Closest pair of points between segments `(p1, q1)` and `(p2, q2)`.
#[inline]
fn closest_pts_seg_seg(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.len_sq();
    let e = d2.len_sq();
    let f = d2.dot(r);
    let (s, t) = if a <= 1e-14 && e <= 1e-14 {
        (0.0, 0.0)
    } else if a <= 1e-14 {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else {
        let c = d1.dot(r);
        if e <= 1e-14 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s = if denom.abs() > 1e-14 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
            (s, t)
        }
    };
    (p1 + d1 * s, p2 + d2 * t)
}

/// A transverse segment can pierce the interior of a face with every vertex
/// and edge pair still a positive distance apart. Coplanar contact is already
/// covered by the vertex/face and edge/edge distance tests below.
fn piercing_point(edges: &[Vec3; 3], face: &[Vec3; 3]) -> Option<Vec3> {
    let normal = (face[1] - face[0]).cross(face[2] - face[0]);
    let heights = edges.map(|p| (p - face[0]).dot(normal));
    for i in 0..3 {
        let j = (i + 1) % 3;
        let (a, b) = (heights[i], heights[j]);
        if a == b || a.min(b) > 0.0 || a.max(b) < 0.0 {
            continue;
        }
        let p = edges[i].lerp(edges[j], a / (a - b));
        let inside = (0..3).all(|k| {
            let edge = face[(k + 1) % 3] - face[k];
            edge.cross(p - face[k]).dot(normal) >= 0.0
        });
        if inside {
            return Some(p);
        }
    }
    None
}

#[inline]
fn tri_tri_closest(t1: &[Vec3; 3], t2: &[Vec3; 3]) -> (f64, Vec3, Vec3) {
    let mut best_d2 = f64::INFINITY;
    let mut best_a = t1[0];
    let mut best_b = t2[0];

    // Vertex-to-triangle checks (6)
    for &p in t1 {
        let q = closest_pt_on_tri(p, t2[0], t2[1], t2[2]);
        let d2 = (p - q).len_sq();
        if d2 < best_d2 {
            best_d2 = d2;
            best_a = p;
            best_b = q;
        }
    }
    for &q in t2 {
        let p = closest_pt_on_tri(q, t1[0], t1[1], t1[2]);
        let d2 = (p - q).len_sq();
        if d2 < best_d2 {
            best_d2 = d2;
            best_a = p;
            best_b = q;
        }
    }
    // Edge-to-edge checks (9)
    for i in 0..3 {
        let a0 = t1[i];
        let a1 = t1[(i + 1) % 3];
        for j in 0..3 {
            let b0 = t2[j];
            let b1 = t2[(j + 1) % 3];
            let (p, q) = closest_pts_seg_seg(a0, a1, b0, b1);
            let d2 = (p - q).len_sq();
            if d2 < best_d2 {
                best_d2 = d2;
                best_a = p;
                best_b = q;
            }
        }
    }
    (best_d2, best_a, best_b)
}

fn point_inside_tris(tris: &[FastTri], p: Vec3) -> bool {
    let mut sum = 0.0;
    for t in tris {
        let a = t.v[0] - p;
        let b = t.v[1] - p;
        let c = t.v[2] - p;
        let la = a.len();
        let lb = b.len();
        let lc = c.len();
        let det = a.dot(b.cross(c));
        let denom = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
        sum += 2.0 * det.atan2(denom);
    }
    (sum / (4.0 * PI)).abs() > 0.5
}

struct SpatialBvhNode {
    aabb: Aabb,
    left: u32,
    right: u32,
    count: u32,
}

/// Compact flat binary AABB-BVH for O(log N) closest-surface, point-distance, and overlap queries.
struct SpatialBvh {
    nodes: Vec<SpatialBvhNode>,
    indices: Vec<u32>,
}

impl SpatialBvh {
    fn build(tris: &[FastTri]) -> Self {
        let n = tris.len();
        if n == 0 {
            return Self {
                nodes: Vec::new(),
                indices: Vec::new(),
            };
        }
        let mut indices: Vec<u32> = (0..n as u32).collect();
        let mut nodes = Vec::with_capacity(n / 2 + 2);
        Self::build_rec(tris, &mut indices, &mut nodes, 0, n);
        Self { nodes, indices }
    }

    fn build_rec(
        tris: &[FastTri],
        indices: &mut [u32],
        nodes: &mut Vec<SpatialBvhNode>,
        start: usize,
        end: usize,
    ) -> u32 {
        let mut aabb = Aabb::empty();
        let mut cmin = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut cmax = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &idx in &indices[start..end] {
            let t = &tris[idx as usize];
            aabb.min = aabb.min.min(t.aabb.min);
            aabb.max = aabb.max.max(t.aabb.max);
            let c = (t.aabb.min + t.aabb.max) * 0.5;
            cmin = cmin.min(c);
            cmax = cmax.max(c);
        }
        let count = end - start;
        let node_idx = nodes.len() as u32;
        nodes.push(SpatialBvhNode {
            aabb,
            left: start as u32,
            right: 0,
            count: count as u32,
        });
        if count <= 8 {
            return node_idx;
        }
        let ext = cmax - cmin;
        let axis = if ext.x >= ext.y && ext.x >= ext.z {
            0
        } else if ext.y >= ext.z {
            1
        } else {
            2
        };
        let mid = start + count / 2;
        indices[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
            let ta = &tris[a as usize].aabb;
            let tb = &tris[b as usize].aabb;
            let (va, vb) = match axis {
                0 => (ta.min.x + ta.max.x, tb.min.x + tb.max.x),
                1 => (ta.min.y + ta.max.y, tb.min.y + tb.max.y),
                _ => (ta.min.z + ta.max.z, tb.min.z + tb.max.z),
            };
            va.total_cmp(&vb).then_with(|| a.cmp(&b))
        });
        let left = Self::build_rec(tris, indices, nodes, start, mid);
        let right = Self::build_rec(tris, indices, nodes, mid, end);
        nodes[node_idx as usize].left = left;
        nodes[node_idx as usize].right = right;
        nodes[node_idx as usize].count = 0;
        node_idx
    }

    /// Branch-and-bound closest triangle search against `ta`, updating `best` in place.
    /// Returns `true` if exact contact (`d2 == 0.0`) is found.
    fn closest_to_tri(&self, tris_b: &[FastTri], ta: &FastTri, best: &mut (f64, Vec3, Vec3)) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let root_d2 = aabb_dist_sq(&ta.aabb, &self.nodes[0].aabb);
        if root_d2 >= best.0 {
            return false;
        }
        let mut stack: SmallVec<[(u32, f64); 64]> = SmallVec::new();
        stack.push((0, root_d2));
        while let Some((ni, node_d2)) = stack.pop() {
            if node_d2 >= best.0 {
                continue;
            }
            let node = &self.nodes[ni as usize];
            if node.count > 0 {
                let s = node.left as usize;
                let e = s + node.count as usize;
                for &bi in &self.indices[s..e] {
                    let tb = &tris_b[bi as usize];
                    let lb = aabb_dist_sq(&ta.aabb, &tb.aabb);
                    if lb >= best.0 {
                        continue;
                    }
                    if lb == 0.0 {
                        if let Some(p) = piercing_point(&ta.v, &tb.v).or_else(|| piercing_point(&tb.v, &ta.v)) {
                            *best = (0.0, p, p);
                            return true;
                        }
                    }
                    let cand = tri_tri_closest(&ta.v, &tb.v);
                    if cand.0 < best.0 {
                        *best = cand;
                        if best.0 == 0.0 {
                            return true;
                        }
                    }
                }
            } else {
                let dl = aabb_dist_sq(&ta.aabb, &self.nodes[node.left as usize].aabb);
                let dr = aabb_dist_sq(&ta.aabb, &self.nodes[node.right as usize].aabb);
                // Push farther child first so closer child pops first and tightens `best.0` immediately.
                if dl <= dr {
                    if dr < best.0 {
                        stack.push((node.right, dr));
                    }
                    if dl < best.0 {
                        stack.push((node.left, dl));
                    }
                } else {
                    if dl < best.0 {
                        stack.push((node.left, dl));
                    }
                    if dr < best.0 {
                        stack.push((node.right, dr));
                    }
                }
            }
        }
        false
    }

    fn query_overlap(&self, q: &Aabb, out: &mut Vec<u32>) {
        out.clear();
        if self.nodes.is_empty() || aabb_dist_sq(q, &self.nodes[0].aabb) > 0.0 {
            return;
        }
        let mut stack: SmallVec<[u32; 64]> = SmallVec::new();
        stack.push(0);
        while let Some(ni) = stack.pop() {
            let node = &self.nodes[ni as usize];
            if aabb_dist_sq(q, &node.aabb) > 0.0 {
                continue;
            }
            if node.count > 0 {
                let s = node.left as usize;
                let e = s + node.count as usize;
                out.extend_from_slice(&self.indices[s..e]);
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
    }

    /// Returns `true` if point `p` is within `<= max_d2` squared distance of any triangle in `tris`.
    fn point_within_dist_sq(&self, tris: &[FastTri], p: Vec3, max_d2: f64) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let pbb = Aabb { min: p, max: p };
        if aabb_dist_sq(&pbb, &self.nodes[0].aabb) > max_d2 {
            return false;
        }
        let mut stack: SmallVec<[u32; 64]> = SmallVec::new();
        stack.push(0);
        while let Some(ni) = stack.pop() {
            let node = &self.nodes[ni as usize];
            if aabb_dist_sq(&pbb, &node.aabb) > max_d2 {
                continue;
            }
            if node.count > 0 {
                let s = node.left as usize;
                let e = s + node.count as usize;
                for &ti in &self.indices[s..e] {
                    let t = &tris[ti as usize];
                    if aabb_dist_sq(&pbb, &t.aabb) > max_d2 {
                        continue;
                    }
                    let q = closest_pt_on_tri(p, t.v[0], t.v[1], t.v[2]);
                    if (p - q).len_sq() <= max_d2 {
                        return true;
                    }
                }
            } else {
                stack.push(node.left);
                stack.push(node.right);
            }
        }
        false
    }
}

fn closest_surfaces_with_bvh(
    a: &[FastTri],
    b: &[FastTri],
    bvh_b: Option<&SpatialBvh>,
    bounds_b: &Aabb,
) -> (f64, Vec3, Vec3) {
    if a.is_empty() || b.is_empty() {
        return (f64::INFINITY, Vec3::ZERO, Vec3::ZERO);
    }
    if let Some(bvh) = bvh_b {
        // Order triangles of `a` by lower-bound distance to `bounds_b` so the tightest bound is found immediately.
        let mut order: Vec<(f64, u32)> = Vec::with_capacity(a.len());
        for (i, ta) in a.iter().enumerate() {
            order.push((aabb_dist_sq(&ta.aabb, bounds_b), i as u32));
        }
        order.sort_unstable_by(|x, y| x.0.total_cmp(&y.0));
        let mut best = (f64::INFINITY, Vec3::ZERO, Vec3::ZERO);
        for &(lb, ai) in &order {
            if lb >= best.0 {
                break;
            }
            if bvh.closest_to_tri(b, &a[ai as usize], &mut best) {
                return best;
            }
        }
        return best;
    }
    let mut best = (f64::INFINITY, Vec3::ZERO, Vec3::ZERO);
    for ta in a {
        if aabb_dist_sq(&ta.aabb, bounds_b) >= best.0 {
            continue;
        }
        for tb in b {
            let lower_bound = aabb_dist_sq(&ta.aabb, &tb.aabb);
            if lower_bound >= best.0 {
                continue;
            }
            if lower_bound == 0.0 {
                if let Some(p) = piercing_point(&ta.v, &tb.v).or_else(|| piercing_point(&tb.v, &ta.v)) {
                    return (0.0, p, p);
                }
            }
            let candidate = tri_tri_closest(&ta.v, &tb.v);
            if candidate.0 < best.0 {
                best = candidate;
                if best.0 == 0.0 {
                    return best;
                }
            }
        }
    }
    best
}

fn closest_surfaces(a: &[FastTri], b: &[FastTri], bounds_b: &Aabb) -> (f64, Vec3, Vec3) {
    if b.len() > 24 && a.len() > 8 {
        let bvh_b = SpatialBvh::build(b);
        closest_surfaces_with_bvh(a, b, Some(&bvh_b), bounds_b)
    } else {
        closest_surfaces_with_bvh(a, b, None, bounds_b)
    }
}

/// With disjoint surfaces, containment is constant on each connected component.
/// Sample each used component once, including smaller islands after the first.
fn has_contained_component(mesh: &PolyMesh, other: &[FastTri], bounds: &Aabb) -> bool {
    use crate::invariants::{dsu_find, dsu_union};
    let mut parents: Vec<u32> = (0..mesh.verts.len() as u32).collect();
    for face in &mesh.faces {
        for pair in face.verts.windows(2) {
            dsu_union(&mut parents, pair[0] as u32, pair[1] as u32);
        }
    }
    let mut checked = vec![false; parents.len()];
    for face in &mesh.faces {
        let Some(&vertex) = face.verts.first() else { continue };
        let id = dsu_find(&mut parents, vertex as u32) as usize;
        if !std::mem::replace(&mut checked[id], true) {
            let p = mesh.verts[vertex];
            if bounds.overlaps(&Aabb { min: p, max: p }, 0.0) && point_inside_tris(other, p) {
                return true;
            }
        }
    }
    false
}

/// Minimum surface distance with contact and solid containment detection.
pub fn clearance(a: &PolyMesh, b: &PolyMesh) -> ClearanceReport {
    let bba = a.aabb();
    let bbb = b.aabb();
    let gap = [
        (bba.min.x - bbb.max.x).max(bbb.min.x - bba.max.x),
        (bba.min.y - bbb.max.y).max(bbb.min.y - bba.max.y),
        (bba.min.z - bbb.max.z).max(bbb.min.z - bba.max.z),
    ];
    let tris_a = mesh_tris(a);
    let tris_b = mesh_tris(b);
    let (d2, pa, pb) = closest_surfaces(&tris_a, &tris_b, &bbb);
    let scale = bba.size().len().max(bbb.size().len()).max(1e-12);
    let contact_eps = (1e-5 * scale).min(1e-5);
    let contact_eps2 = contact_eps * contact_eps;
    let intersecting = d2 < contact_eps2 || (d2.is_finite() && bba.overlaps(&bbb, 0.0)
        && (has_contained_component(a, &tris_b, &bbb) || has_contained_component(b, &tris_a, &bba)));
    ClearanceReport {
        min_distance: if intersecting { 0.0 } else { d2.sqrt() },
        intersecting,
        closest_a: pa.to_array(),
        closest_b: pb.to_array(),
        aabb_gap: gap,
    }
}

/// Pairwise assembly contact classification for Layer A deterministic critique.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContactKind {
    Intersecting,
    FlushContact,
    NearGap,
    Disjoint,
}

impl ContactKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Intersecting => "INTERSECTING",
            Self::FlushContact => "CONTACT",
            Self::NearGap => "NEAR_GAP",
            Self::Disjoint => "DISJOINT",
        }
    }
}

/// Pairwise contact entry between two named parts in a scene.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartContact {
    pub a: String,
    pub b: String,
    pub kind: ContactKind,
    pub min_distance: f64,
}

/// Returns an inward-side witness point along an edge of `edges` if that edge strictly pierces
/// the interior of `face` (rejecting coplanar or boundary-edge grazes such as a flush pin in a bore).
fn strict_piercing_witness(edges: &[Vec3; 3], face: &[Vec3; 3], eps: f64, nudge: f64) -> Option<Vec3> {
    let normal = (face[1] - face[0]).cross(face[2] - face[0]);
    let nlen = normal.len();
    if nlen < 1e-14 {
        return None;
    }
    let n_hat = normal * (1.0 / nlen);
    let heights = edges.map(|p| (p - face[0]).dot(n_hat));
    for i in 0..3 {
        let j = (i + 1) % 3;
        let (a, b) = (heights[i], heights[j]);
        if a.min(b) > -eps || a.max(b) < eps {
            continue;
        }
        let p = edges[i].lerp(edges[j], a / (a - b));
        let strictly_inside = (0..3).all(|k| {
            let e = face[(k + 1) % 3] - face[k];
            let elen = e.len();
            elen > 1e-14 && e.cross(p - face[k]).dot(n_hat) > eps * elen
        });
        if strictly_inside {
            // Step from `p` along the piercing segment into the inward (-n_hat) half-space of `face`.
            let inward_end = if a < 0.0 { edges[i] } else { edges[j] };
            let dir = inward_end - p;
            let dlen = dir.len();
            if dlen > 1e-12 {
                let step = nudge.min(0.5 * dlen);
                return Some(p + dir * (step / dlen));
            }
        }
    }
    None
}

fn has_deep_penetration(
    tris_a: &[FastTri],
    tris_b: &[FastTri],
    bvh_a: &SpatialBvh,
    bvh_b: &SpatialBvh,
    bba: &Aabb,
    bbb: &Aabb,
    scale: f64,
) -> bool {
    let eps = (1e-4 * scale).max(1e-9);
    let nudge = (2e-4 * scale).max(1e-7);
    let min_clear_sq = (eps * 0.25) * (eps * 0.25);
    let is_strictly_inside = |p: Vec3, dst: &[FastTri], dst_bvh: &SpatialBvh, dst_bb: &Aabb| -> bool {
        if !dst_bb.overlaps(&Aabb { min: p, max: p }, 0.0) || !point_inside_tris(dst, p) {
            return false;
        }
        !dst_bvh.point_within_dist_sq(dst, p, min_clear_sq)
    };

    // 1. BVH-accelerated overlap: only test triangle pairs whose AABBs actually touch.
    let mut cands: Vec<u32> = Vec::with_capacity(32);
    for ta in tris_a {
        if aabb_dist_sq(&ta.aabb, bbb) > 0.0 {
            continue;
        }
        bvh_b.query_overlap(&ta.aabb, &mut cands);
        for &bi in &cands {
            let tb = &tris_b[bi as usize];
            if aabb_dist_sq(&ta.aabb, &tb.aabb) > 0.0 {
                continue;
            }
            if let Some(q) = strict_piercing_witness(&ta.v, &tb.v, eps, nudge) {
                if is_strictly_inside(q, tris_b, bvh_b, bbb) {
                    return true;
                }
            }
            if let Some(q) = strict_piercing_witness(&tb.v, &ta.v, eps, nudge) {
                if is_strictly_inside(q, tris_a, bvh_a, bba) {
                    return true;
                }
            }
        }
    }
    // 2. Check whether any inward-nudged face centroid of A is strictly inside B (catches full containment).
    let check_centroids = |src: &[FastTri], dst: &[FastTri], dst_bvh: &SpatialBvh, dst_bb: &Aabb| -> bool {
        for t in src {
            if aabb_dist_sq(&t.aabb, dst_bb) > 0.0 {
                continue;
            }
            let c = (t.v[0] + t.v[1] + t.v[2]) * (1.0 / 3.0);
            let n = (t.v[1] - t.v[0]).cross(t.v[2] - t.v[0]);
            let nl = n.len();
            if nl < 1e-14 {
                continue;
            }
            let p_in = c - n * (nudge / nl);
            if is_strictly_inside(p_in, dst, dst_bvh, dst_bb) {
                return true;
            }
        }
        false
    };
    check_centroids(tris_a, tris_b, bvh_b, bbb) || check_centroids(tris_b, tris_a, bvh_a, bba)
}

/// Classify pairwise contact between `a` and `b` using scale-invariant grazing ratio
/// (`0 < min_dist < grazing_ratio * pair_diag`) and deep-penetration vs flush-contact disambiguation.
pub fn classify_contact(a: &PolyMesh, b: &PolyMesh, grazing_ratio: f64) -> (ContactKind, f64) {
    let bba = a.aabb();
    let bbb = b.aabb();
    if !bba.is_valid() || !bbb.is_valid() {
        return (ContactKind::Disjoint, f64::INFINITY);
    }
    let mut union_bb = bba;
    union_bb.include(bbb.min);
    union_bb.include(bbb.max);
    let scale = union_bb.size().len().max(1e-9);
    let grazing_max = grazing_ratio * scale;

    // Fast AABB lower bound reject
    let bb_d2 = aabb_dist_sq(&bba, &bbb);
    if bb_d2 > grazing_max * grazing_max {
        return (ContactKind::Disjoint, bb_d2.sqrt());
    }

    // Build triangles and BVH once and reuse across clearance + deep-penetration checks
    let tris_a = mesh_tris(a);
    let tris_b = mesh_tris(b);
    let bvh_b = if tris_b.len() > 24 && tris_a.len() > 8 {
        Some(SpatialBvh::build(&tris_b))
    } else {
        None
    };
    let (d2, _, _) = closest_surfaces_with_bvh(&tris_a, &tris_b, bvh_b.as_ref(), &bbb);
    let cscale = bba.size().len().max(bbb.size().len()).max(1e-12);
    let contact_eps = (1e-5 * cscale).min(1e-5);
    let intersecting = d2 < contact_eps * contact_eps
        || (d2.is_finite()
            && bba.overlaps(&bbb, 0.0)
            && (has_contained_component(a, &tris_b, &bbb) || has_contained_component(b, &tris_a, &bba)));

    if !intersecting {
        let min_dist = d2.sqrt();
        if min_dist > 0.0 && min_dist < grazing_max {
            return (ContactKind::NearGap, min_dist);
        }
        return (ContactKind::Disjoint, min_dist);
    }

    // Disambiguate flush mating contact vs volumetric interpenetration:
    // if AABBs overlap by <= 1e-4*scale along any axis, the parts only touch along a plane.
    let ov_x = bba.max.x.min(bbb.max.x) - bba.min.x.max(bbb.min.x);
    let ov_y = bba.max.y.min(bbb.max.y) - bba.min.y.max(bbb.min.y);
    let ov_z = bba.max.z.min(bbb.max.z) - bba.min.z.max(bbb.min.z);
    let flush_eps = 1e-4 * scale;
    if ov_x <= flush_eps || ov_y <= flush_eps || ov_z <= flush_eps {
        return (ContactKind::FlushContact, 0.0);
    }

    let bvh_b_ref = bvh_b.unwrap_or_else(|| SpatialBvh::build(&tris_b));
    let bvh_a = SpatialBvh::build(&tris_a);
    if has_deep_penetration(&tris_a, &tris_b, &bvh_a, &bvh_b_ref, &bba, &bbb, scale) {
        (ContactKind::Intersecting, 0.0)
    } else {
        (ContactKind::FlushContact, 0.0)
    }
}

/// Exact 2D horizontal cross-section query at elevation `Z = z`.
pub fn section_z(mesh: &PolyMesh, z: f64) -> SectionReport {
    // Use exact half-open [z, +inf) vertex classification so horizontal faces at exact z
    // do not double-count cross-section edges.
    let mut segs: Vec<((f64, f64), (f64, f64))> = Vec::new();
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for fi in 0..mesh.faces.len() {
        for [ia, ib, ic] in mesh.triangulate_face(fi) {
            let v = [mesh.verts[ia], mesh.verts[ib], mesh.verts[ic]];
            let d = [v[0].z - z, v[1].z - z, v[2].z - z];
            // Strictly above (>= 0) vs strictly below (< 0)
            let above = [d[0] >= 0.0, d[1] >= 0.0, d[2] >= 0.0];
            let cnt = above.iter().filter(|&&b| b).count();
            if cnt == 0 || cnt == 3 {
                continue;
            }
            let mut pts: [(f64, f64); 2] = [(0.0, 0.0); 2];
            let mut k = 0;
            for i in 0..3 {
                let j = (i + 1) % 3;
                if above[i] != above[j] {
                    let t = d[i] / (d[i] - d[j]);
                    let p = v[i].lerp(v[j], t);
                    if k < 2 {
                        pts[k] = (p.x, p.y);
                        k += 1;
                    }
                }
            }
            if k == 2 {
                let len = (pts[1].0 - pts[0].0).hypot(pts[1].1 - pts[0].1);
                if len > 1e-9 {
                    // Orient segment so interior of solid is to the LEFT (CCW outer, CW hole)
                    let n = (v[1] - v[0]).cross(v[2] - v[0]);
                    let seg_dx = pts[1].0 - pts[0].0;
                    let seg_dy = pts[1].1 - pts[0].1;
                    // Outward 2D normal of CCW segment (dx, dy) is (dy, -dx)
                    let oriented = if seg_dy * n.x - seg_dx * n.y >= 0.0 {
                        (pts[0], pts[1])
                    } else {
                        (pts[1], pts[0])
                    };
                    for &(x, y) in &[oriented.0, oriented.1] {
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x);
                        max_y = max_y.max(y);
                    }
                    segs.push(oriented);
                }
            }
        }
    }

    if segs.is_empty() {
        return SectionReport {
            z,
            area: 0.0,
            perimeter: 0.0,
            loops: 0,
            bbox_min: [0.0, 0.0],
            bbox_max: [0.0, 0.0],
            size: [0.0, 0.0],
        };
    }

    let mut area2 = 0.0f64;
    let mut perimeter = 0.0f64;
    for &(a, b) in &segs {
        area2 += a.0 * b.1 - b.0 * a.1;
        perimeter += (b.0 - a.0).hypot(b.1 - a.1);
    }

    // Count connected closed loops via endpoint adjacency
    let mut used = vec![false; segs.len()];
    let mut loops = 0usize;
    let tol2 = 1e-8;
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        loops += 1;
        used[start] = true;
        let mut cur = segs[start].1;
        let origin = segs[start].0;
        for _ in 0..segs.len() {
            if (cur.0 - origin.0).powi(2) + (cur.1 - origin.1).powi(2) < tol2 {
                break;
            }
            let mut next_idx = None;
            let mut best_d2 = 1e-4;
            for j in 0..segs.len() {
                if used[j] {
                    continue;
                }
                let d2 = (segs[j].0 .0 - cur.0).powi(2) + (segs[j].0 .1 - cur.1).powi(2);
                if d2 < best_d2 {
                    best_d2 = d2;
                    next_idx = Some(j);
                }
            }
            if let Some(ni) = next_idx {
                used[ni] = true;
                cur = segs[ni].1;
            } else {
                break;
            }
        }
    }

    SectionReport {
        z,
        area: 0.5 * area2.abs(),
        perimeter,
        loops,
        bbox_min: [min_x, min_y],
        bbox_max: [max_x, max_y],
        size: [max_x - min_x, max_y - min_y],
    }
}

/// Align `mesh`'s `min`, `center`, or `max` coordinate along `axis` ('x'|'y'|'z') to `target`.
pub fn align_mesh(mesh: &mut PolyMesh, axis: char, mode: &str, target: f64) -> Result<(), String> {
    let bb = mesh.aabb();
    if !bb.is_valid() {
        return Ok(());
    }
    let (mn, mx) = match axis.to_ascii_lowercase() {
        'x' => (bb.min.x, bb.max.x),
        'y' => (bb.min.y, bb.max.y),
        'z' => (bb.min.z, bb.max.z),
        _ => return Err(format!("invalid align axis '{axis}' (use x, y, z)")),
    };
    let cur = match mode.to_lowercase().as_str() {
        "min" | "bottom" | "left" | "front" | "lo" => mn,
        "max" | "top" | "right" | "back" | "hi" => mx,
        "center" | "mid" | "middle" => 0.5 * (mn + mx),
        _ => return Err(format!("invalid align mode '{mode}' (use min, center, max)")),
    };
    let delta = target - cur;
    match axis.to_ascii_lowercase() {
        'x' => mesh.translate(Vec3::new(delta, 0.0, 0.0)),
        'y' => mesh.translate(Vec3::new(0.0, delta, 0.0)),
        _ => mesh.translate(Vec3::new(0.0, 0.0, delta)),
    }
    Ok(())
}

/// Place `mesh` directly on top of `base` (`mesh.min.z = base.max.z + gap`).
pub fn place_on_mesh(mesh: &mut PolyMesh, base: &PolyMesh, gap: f64) {
    let bb_base = base.aabb();
    let bb_m = mesh.aabb();
    if bb_base.is_valid() && bb_m.is_valid() {
        mesh.translate(Vec3::new(0.0, 0.0, (bb_base.max.z + gap) - bb_m.min.z));
    }
}

// ============================================================================
// CAD Manufacturing Overlap & Layer-Stacking Hard-Gate Auditor
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlapKind {
    /// Two CAD solids physically interpenetrate (share interior volume).
    SolidInterference,
    /// Two parts have coplanar surfaces facing the same direction with overlapping 2D area
    /// (stacked layers / duplicate faces / Z-fighting — NOT valid flush mating contact).
    CoplanarLayerStack,
    /// One part shell is completely contained inside another part.
    ContainedShell,
}

impl OverlapKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SolidInterference => "SOLID_INTERFERENCE",
            Self::CoplanarLayerStack => "COPLANAR_LAYER_STACK",
            Self::ContainedShell => "CONTAINED_SHELL",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CadOverlapViolation {
    pub part_a: String,
    pub part_b: String,
    pub kind: OverlapKind,
    pub witness_point: [f64; 3],
    /// Penetration depth or equivalent overlap extent in model units (typically mm).
    pub overlap_extent: f64,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CadInterferenceReport {
    pub passed: bool,
    pub total_pairs_checked: usize,
    pub violations: Vec<CadOverlapViolation>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy)]
pub struct CadPoseTransform {
    pub pivot: [f64; 3],
    pub axis: [f64; 3],
    pub angle_rad: f64,
    pub translation: [f64; 3],
}

fn apply_rodrigues_pose(p: Vec3, tf: &CadPoseTransform) -> Vec3 {
    let piv = Vec3::new(tf.pivot[0], tf.pivot[1], tf.pivot[2]);
    let tr = Vec3::new(tf.translation[0], tf.translation[1], tf.translation[2]);
    if tf.angle_rad.abs() <= 1e-12 {
        return p + tr;
    }
    let ax_raw = Vec3::new(tf.axis[0], tf.axis[1], tf.axis[2]);
    let ax_len = ax_raw.len();
    if ax_len <= 1e-12 {
        return p + tr;
    }
    let k = ax_raw * (1.0 / ax_len);
    let v = p - piv;
    let (s, c) = tf.angle_rad.sin_cos();
    let rot_v = v * c + k.cross(v) * s + k * (k.dot(v) * (1.0 - c));
    piv + rot_v + tr
}

fn mesh_tris_posed(m: &PolyMesh, tf: Option<&CadPoseTransform>) -> (Vec<FastTri>, Aabb) {
    let mut out = Vec::with_capacity(m.faces.len() * 2);
    let mut aabb = Aabb::empty();
    for fi in 0..m.faces.len() {
        for [a, b, c] in m.triangulate_face(fi) {
            let mut va = m.verts[a];
            let mut vb = m.verts[b];
            let mut vc = m.verts[c];
            if let Some(t) = tf {
                va = apply_rodrigues_pose(va, t);
                vb = apply_rodrigues_pose(vb, t);
                vc = apply_rodrigues_pose(vc, t);
            }
            aabb.include(va);
            aabb.include(vb);
            aabb.include(vc);
            out.push(FastTri {
                v: [va, vb, vc],
                aabb: Aabb {
                    min: va.min(vb).min(vc),
                    max: va.max(vb).max(vc),
                },
            });
        }
    }
    (out, aabb)
}

fn project_2d(p: Vec3, drop_axis: usize) -> [f64; 2] {
    match drop_axis {
        0 => [p.y, p.z],
        1 => [p.x, p.z],
        _ => [p.x, p.y],
    }
}

fn cross_2d(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Exact 2D polygon intersection area of two triangles using Sutherland-Hodgman clipping.
fn tri_tri_overlap_area_2d(t1: [[f64; 2]; 3], t2: [[f64; 2]; 3]) -> f64 {
    let orient = |t: [[f64; 2]; 3]| -> [[f64; 2]; 3] {
        if cross_2d(t[0], t[1], t[2]) < 0.0 {
            [t[0], t[2], t[1]]
        } else {
            t
        }
    };
    let subject = orient(t1);
    let clipper = orient(t2);
    let mut poly: SmallVec<[[f64; 2]; 8]> = SmallVec::from_slice(&subject);

    for i in 0..3 {
        if poly.is_empty() {
            return 0.0;
        }
        let cp1 = clipper[i];
        let cp2 = clipper[(i + 1) % 3];
        let mut next: SmallVec<[[f64; 2]; 8]> = SmallVec::new();
        let n = poly.len();
        for j in 0..n {
            let s = poly[j];
            let e = poly[(j + 1) % n];
            let s_in = cross_2d(cp1, cp2, s) >= -1e-12;
            let e_in = cross_2d(cp1, cp2, e) >= -1e-12;
            let intersect = |p1: [f64; 2], p2: [f64; 2]| -> [f64; 2] {
                let d1 = cross_2d(cp1, cp2, p1);
                let d2 = cross_2d(cp1, cp2, p2);
                let denom = d1 - d2;
                if denom.abs() < 1e-15 {
                    p1
                } else {
                    let t = (d1 / denom).clamp(0.0, 1.0);
                    [p1[0] + (p2[0] - p1[0]) * t, p1[1] + (p2[1] - p1[1]) * t]
                }
            };
            match (s_in, e_in) {
                (true, true) => next.push(e),
                (true, false) => next.push(intersect(s, e)),
                (false, true) => {
                    next.push(intersect(s, e));
                    next.push(e);
                }
                (false, false) => {}
            }
        }
        poly = next;
    }

    if poly.len() < 3 {
        return 0.0;
    }
    let mut area2 = 0.0;
    for i in 0..poly.len() {
        let p = poly[i];
        let q = poly[(i + 1) % poly.len()];
        area2 += p[0] * q[1] - q[0] * p[1];
    }
    0.5 * area2.abs()
}

/// Detect coplanar same-direction stacked faces between two meshes (Z-fighting / double layers).
/// Flush mating faces (opposing outward normals `dot(n1, n2) < 0`) are explicitly ALLOWED.
fn detect_coplanar_layer_stack(
    tris_a: &[FastTri],
    tris_b: &[FastTri],
    bvh_b: &SpatialBvh,
    bbb: &Aabb,
    scale: f64,
) -> Option<(Vec3, f64)> {
    let plane_eps = (2e-4 * scale).clamp(1e-4, 0.02);
    let min_area_thresh = (1e-4 * scale * scale).clamp(1e-3, 0.05);
    let mut total_overlap_area = 0.0;
    let mut witness: Option<Vec3> = None;
    let mut cands: Vec<u32> = Vec::with_capacity(32);

    let bbb_pad = Aabb {
        min: bbb.min - Vec3::new(plane_eps, plane_eps, plane_eps),
        max: bbb.max + Vec3::new(plane_eps, plane_eps, plane_eps),
    };

    for ta in tris_a {
        if aabb_dist_sq(&ta.aabb, &bbb_pad) > 0.0 {
            continue;
        }
        let na_raw = (ta.v[1] - ta.v[0]).cross(ta.v[2] - ta.v[0]);
        let na_len = na_raw.len();
        if na_len < 1e-12 {
            continue;
        }
        let na = na_raw * (1.0 / na_len);
        let q_bb = Aabb {
            min: ta.aabb.min - Vec3::new(plane_eps, plane_eps, plane_eps),
            max: ta.aabb.max + Vec3::new(plane_eps, plane_eps, plane_eps),
        };
        bvh_b.query_overlap(&q_bb, &mut cands);
        if cands.is_empty() {
            continue;
        }

        let ax = na.x.abs();
        let ay = na.y.abs();
        let az = na.z.abs();
        let drop_axis = if ax >= ay && ax >= az {
            0
        } else if ay >= az {
            1
        } else {
            2
        };
        let proj_scale = match drop_axis {
            0 => ax,
            1 => ay,
            _ => az,
        }
        .max(1e-6);
        let ta_2d = [
            project_2d(ta.v[0], drop_axis),
            project_2d(ta.v[1], drop_axis),
            project_2d(ta.v[2], drop_axis),
        ];

        for &bi in &cands {
            let tb = &tris_b[bi as usize];
            let nb_raw = (tb.v[1] - tb.v[0]).cross(tb.v[2] - tb.v[0]);
            let nb_len = nb_raw.len();
            if nb_len < 1e-12 {
                continue;
            }
            let nb = nb_raw * (1.0 / nb_len);
            // Only flag SAME-DIRECTION coplanar faces (layer stacking), NOT opposing flush mates.
            if na.dot(nb) < 0.96 {
                continue;
            }
            let max_plane_dist = tb
                .v
                .iter()
                .map(|&v| (v - ta.v[0]).dot(na).abs())
                .fold(0.0_f64, f64::max);
            if max_plane_dist > plane_eps {
                continue;
            }
            let tb_2d = [
                project_2d(tb.v[0], drop_axis),
                project_2d(tb.v[1], drop_axis),
                project_2d(tb.v[2], drop_axis),
            ];
            let area_2d = tri_tri_overlap_area_2d(ta_2d, tb_2d);
            let area_3d = area_2d / proj_scale;
            if area_3d > 1e-6 {
                total_overlap_area += area_3d;
                if witness.is_none() {
                    let ca = (ta.v[0] + ta.v[1] + ta.v[2]) * (1.0 / 3.0);
                    let cb = (tb.v[0] + tb.v[1] + tb.v[2]) * (1.0 / 3.0);
                    witness = Some((ca + cb) * 0.5);
                }
            }
        }
    }

    if total_overlap_area >= min_area_thresh {
        witness.map(|w| (w, total_overlap_area.sqrt()))
    } else {
        None
    }
}

fn find_deep_penetration_witness(
    tris_a: &[FastTri],
    tris_b: &[FastTri],
    bvh_a: &SpatialBvh,
    bvh_b: &SpatialBvh,
    bba: &Aabb,
    bbb: &Aabb,
    scale: f64,
) -> Option<(Vec3, OverlapKind)> {
    let eps = (1e-4 * scale).clamp(1e-6, 0.01);
    let nudge = (2e-4 * scale).clamp(2e-6, 0.02);
    let min_clear_sq = (eps * 0.25) * (eps * 0.25);
    let is_strictly_inside = |p: Vec3, dst: &[FastTri], dst_bvh: &SpatialBvh, dst_bb: &Aabb| -> bool {
        if !dst_bb.overlaps(&Aabb { min: p, max: p }, 0.0) || !point_inside_tris(dst, p) {
            return false;
        }
        !dst_bvh.point_within_dist_sq(dst, p, min_clear_sq)
    };

    let mut cands: Vec<u32> = Vec::with_capacity(32);
    for ta in tris_a {
        if aabb_dist_sq(&ta.aabb, bbb) > 0.0 {
            continue;
        }
        bvh_b.query_overlap(&ta.aabb, &mut cands);
        for &bi in &cands {
            let tb = &tris_b[bi as usize];
            if aabb_dist_sq(&ta.aabb, &tb.aabb) > 0.0 {
                continue;
            }
            if let Some(q) = strict_piercing_witness(&ta.v, &tb.v, eps, nudge) {
                if is_strictly_inside(q, tris_b, bvh_b, bbb) {
                    return Some((q, OverlapKind::SolidInterference));
                }
            }
            if let Some(q) = strict_piercing_witness(&tb.v, &ta.v, eps, nudge) {
                if is_strictly_inside(q, tris_a, bvh_a, bba) {
                    return Some((q, OverlapKind::SolidInterference));
                }
            }
        }
    }

    let check_centroids =
        |src: &[FastTri], dst: &[FastTri], dst_bvh: &SpatialBvh, dst_bb: &Aabb| -> Option<Vec3> {
            for t in src {
                if aabb_dist_sq(&t.aabb, dst_bb) > 0.0 {
                    continue;
                }
                let c = (t.v[0] + t.v[1] + t.v[2]) * (1.0 / 3.0);
                let n = (t.v[1] - t.v[0]).cross(t.v[2] - t.v[0]);
                let nl = n.len();
                if nl < 1e-14 {
                    continue;
                }
                let p_in = c - n * (nudge / nl);
                if is_strictly_inside(p_in, dst, dst_bvh, dst_bb) {
                    return Some(p_in);
                }
            }
            None
        };
    if let Some(w) = check_centroids(tris_a, tris_b, bvh_b, bbb)
        .or_else(|| check_centroids(tris_b, tris_a, bvh_a, bba))
    {
        return Some((w, OverlapKind::ContainedShell));
    }
    None
}

/// Audit a CAD assembly for forbidden physical solid interference, coplanar same-side
/// layer stacking, or contained/duplicate shells.
///
/// Valid flush mating contacts (opposing outward normals touching on a plane) PASS cleanly.
pub fn audit_cad_overlaps(parts: &[(String, PolyMesh)]) -> CadInterferenceReport {
    audit_cad_overlaps_posed(parts, &std::collections::HashMap::new())
}

/// Audit a CAD assembly with per-part rigid-body transforms (used by Sim Lab during motion).
pub fn audit_cad_overlaps_posed(
    parts: &[(String, PolyMesh)],
    poses: &std::collections::HashMap<String, CadPoseTransform>,
) -> CadInterferenceReport {
    let n = parts.len();
    if n < 2 {
        return CadInterferenceReport {
            passed: true,
            total_pairs_checked: 0,
            violations: Vec::new(),
            summary: "CAD OVERLAP CHECK PASS (single part)".to_owned(),
        };
    }

    struct CachedPart<'a> {
        name: &'a str,
        tris: Vec<FastTri>,
        aabb: Aabb,
        bvh: SpatialBvh,
    }

    let cached: Vec<CachedPart<'_>> = parts
        .iter()
        .map(|(name, mesh)| {
            let (tris, aabb) = mesh_tris_posed(mesh, poses.get(name));
            let bvh = SpatialBvh::build(&tris);
            CachedPart {
                name: name.as_str(),
                tris,
                aabb,
                bvh,
            }
        })
        .collect();

    let mut violations = Vec::new();
    let mut total_pairs_checked = 0usize;

    for i in 0..n {
        let a = &cached[i];
        if !a.aabb.is_valid() || a.tris.is_empty() {
            continue;
        }
        for j in (i + 1)..n {
            let b = &cached[j];
            if !b.aabb.is_valid() || b.tris.is_empty() {
                continue;
            }
            total_pairs_checked += 1;

            let mut union_bb = a.aabb;
            union_bb.include(b.aabb.min);
            union_bb.include(b.aabb.max);
            let scale = union_bb.size().len().max(1e-6);
            let pad = (2e-4 * scale).clamp(1e-4, 0.02);

            if aabb_dist_sq(&a.aabb, &b.aabb) > pad * pad {
                continue;
            }

            let ov_x = a.aabb.max.x.min(b.aabb.max.x) - a.aabb.min.x.max(b.aabb.min.x);
            let ov_y = a.aabb.max.y.min(b.aabb.max.y) - a.aabb.min.y.max(b.aabb.min.y);
            let ov_z = a.aabb.max.z.min(b.aabb.max.z) - a.aabb.min.z.max(b.aabb.min.z);
            let flush_eps = (1e-4 * scale).clamp(1e-5, 0.02);

            // 1. Volumetric solid interpenetration / contained shell check
            if ov_x > flush_eps && ov_y > flush_eps && ov_z > flush_eps {
                if let Some((w, kind)) = find_deep_penetration_witness(
                    &a.tris, &b.tris, &a.bvh, &b.bvh, &a.aabb, &b.aabb, scale,
                ) {
                    let extent = ov_x.min(ov_y).min(ov_z).max(0.0);
                    let msg = format!(
                        "CRITICAL CAD {}: '{}' overlaps '{}' at ({:.2}, {:.2}, {:.2}) [overlap ~{:.2}]",
                        kind.as_str(),
                        a.name,
                        b.name,
                        w.x,
                        w.y,
                        w.z,
                        extent
                    );
                    violations.push(CadOverlapViolation {
                        part_a: a.name.to_owned(),
                        part_b: b.name.to_owned(),
                        kind,
                        witness_point: w.to_array(),
                        overlap_extent: extent,
                        message: msg,
                    });
                    continue;
                }
            }

            // 2. Coplanar same-side layer stacking check (catches duplicate walls / stacked sheets)
            if let Some((w, extent)) =
                detect_coplanar_layer_stack(&a.tris, &b.tris, &b.bvh, &b.aabb, scale)
            {
                let msg = format!(
                    "CRITICAL CAD COPLANAR_LAYER_STACK: '{}' stacked on '{}' at ({:.2}, {:.2}, {:.2}) [span ~{:.2}]",
                    a.name, b.name, w.x, w.y, w.z, extent
                );
                violations.push(CadOverlapViolation {
                    part_a: a.name.to_owned(),
                    part_b: b.name.to_owned(),
                    kind: OverlapKind::CoplanarLayerStack,
                    witness_point: w.to_array(),
                    overlap_extent: extent,
                    message: msg,
                });
            }
        }
    }

    let passed = violations.is_empty();
    let summary = if passed {
        format!("CAD OVERLAP CHECK PASS ({total_pairs_checked} pairs verified, 0 overlaps)")
    } else {
        format!(
            "CRITICAL CAD OVERLAP BLOCKED: {} violation(s) across {total_pairs_checked} pairs — {}",
            violations.len(),
            violations[0].message
        )
    };

    CadInterferenceReport {
        passed,
        total_pairs_checked,
        violations,
        summary,
    }
}

#[cfg(test)]
mod cad_overlap_tests {
    use super::*;
    use crate::primitives::make_box;

    #[test]
    fn cad_overlap_allows_flush_mating_and_blocks_interference_and_coplanar_stack() {
        let base = make_box(20.0, 20.0, 10.0, 1); // centered at origin: Z in [-5, +5]

        // 1. Flush mating on top (Z in [+5, +15]): opposing normals -> MUST PASS
        let mut top_mate = make_box(10.0, 10.0, 10.0, 2);
        top_mate.translate(Vec3::new(0.0, 0.0, 10.0));
        let rep_mate = audit_cad_overlaps(&[
            ("base".to_owned(), base.clone()),
            ("top_mate".to_owned(), top_mate),
        ]);
        assert!(rep_mate.passed, "Flush mating must pass: {:?}", rep_mate.violations);

        // 2. Solid interpenetration (Z in [+3, +13]): overlaps 2 mm -> MUST FAIL
        let mut penetrating = make_box(10.0, 10.0, 10.0, 3);
        penetrating.translate(Vec3::new(0.0, 0.0, 8.0));
        let rep_pen = audit_cad_overlaps(&[
            ("base".to_owned(), base.clone()),
            ("penetrating".to_owned(), penetrating),
        ]);
        assert!(!rep_pen.passed, "Solid penetration must be blocked");
        assert_eq!(rep_pen.violations[0].kind, OverlapKind::SolidInterference);

        // 3. Coplanar same-direction stacked shell (duplicate top plate sharing Z=+5 outward face)
        let mut stacked = make_box(12.0, 12.0, 2.0, 4);
        stacked.translate(Vec3::new(0.0, 0.0, 4.0)); // Z in [3, 5] inside & coplanar with Z=5
        let rep_stack = audit_cad_overlaps(&[
            ("base".to_owned(), base),
            ("stacked".to_owned(), stacked),
        ]);
        assert!(!rep_stack.passed, "Stacked layer must be blocked");
    }
}
