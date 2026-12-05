//! Embedded track stamp (`asset.extras.forma_stamp`) & multi-part GLB reader.

use crate::annotations::SpecTable;
use forma_core::math::Vec3;
use forma_core::PolyMesh;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TrackMode {
    #[default]
    Cad,
    Game,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BomItem {
    pub id: u32,
    pub name: String,
    pub qty: u32,
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FormaStamp {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default)]
    pub track: TrackMode,
    #[serde(default = "default_units")]
    pub units: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub drawing_no: String,
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub scale: String,
    #[serde(default)]
    pub mass_kg: Option<f64>,
    #[serde(default)]
    pub default_mood: String,
    #[serde(default)]
    pub bom: Vec<BomItem>,
    #[serde(default)]
    pub spec_tables: Vec<SpecTable>,
}

fn default_schema() -> u32 {
    1
}

fn default_units() -> String {
    "mm".to_owned()
}

impl Default for FormaStamp {
    fn default() -> Self {
        Self {
            schema: 1,
            track: TrackMode::Cad,
            units: "mm".to_owned(),
            title: "BAN VE KY THUAT".to_owned(),
            drawing_no: "FM-00-00".to_owned(),
            material: "Thep hop kim".to_owned(),
            scale: "auto".to_owned(),
            mass_kg: None,
            default_mood: "studio".to_owned(),
            bom: Vec::new(),
            spec_tables: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartSummary {
    pub name: String,
    pub triangles: usize,
    pub vertices: usize,
    pub material: String,
    pub bbox_min: [f64; 3],
    pub bbox_max: [f64; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlbAssetStats {
    pub stamp: Option<FormaStamp>,
    pub total_triangles: usize,
    pub total_vertices: usize,
    pub mesh_count: usize,
    pub material_names: Vec<String>,
    pub extensions_used: Vec<String>,
    pub bbox_min: [f64; 3],
    pub bbox_max: [f64; 3],
    pub parts: Vec<PartSummary>,
}

fn parse_glb_chunks(bytes: &[u8]) -> Result<(Value, &[u8]), String> {
    if bytes.len() < 20 {
        return Err("GLB buffer too short".to_owned());
    }
    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if magic != GLB_MAGIC {
        return Err("Invalid GLB magic header".to_owned());
    }
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let json_type = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    if json_type != CHUNK_JSON || bytes.len() < 20 + json_len {
        return Err("Invalid GLB JSON chunk".to_owned());
    }
    let json_val: Value = serde_json::from_slice(&bytes[20..20 + json_len])
        .map_err(|e| format!("GLB JSON parse error: {e}"))?;

    let bin_off = 20 + json_len;
    let bin = if bytes.len() >= bin_off + 8 {
        let bin_len =
            u32::from_le_bytes([bytes[bin_off], bytes[bin_off + 1], bytes[bin_off + 2], bytes[bin_off + 3]])
                as usize;
        let bin_type = u32::from_le_bytes([
            bytes[bin_off + 4],
            bytes[bin_off + 5],
            bytes[bin_off + 6],
            bytes[bin_off + 7],
        ]);
        if bin_type == CHUNK_BIN && bytes.len() >= bin_off + 8 + bin_len {
            &bytes[bin_off + 8..bin_off + 8 + bin_len]
        } else {
            &[]
        }
    } else {
        &[]
    };
    Ok((json_val, bin))
}

/// Read embedded `asset.extras.forma_stamp` from a GLB buffer.
pub fn read_glb_stamp(bytes: &[u8]) -> Option<FormaStamp> {
    let (gltf, _) = parse_glb_chunks(bytes).ok()?;
    let stamp_val = gltf.get("asset")?.get("extras")?.get("forma_stamp")?;
    serde_json::from_value::<FormaStamp>(stamp_val.clone()).ok()
}

/// Inject or overwrite `asset.extras.forma_stamp` inside a binary GLB buffer.
pub fn write_glb_stamp(bytes: &[u8], stamp: &FormaStamp) -> Result<Vec<u8>, String> {
    let (mut gltf, bin) = parse_glb_chunks(bytes)?;
    let stamp_val = serde_json::to_value(stamp).map_err(|e| format!("Stamp serialize error: {e}"))?;

    let root = gltf.as_object_mut().ok_or("GLB root is not a JSON object")?;
    let asset = root
        .entry("asset")
        .or_insert_with(|| Value::Object(serde_json::Map::new()))
        .as_object_mut()
        .ok_or("GLB asset is not an object")?;
    let extras = asset
        .entry("extras")
        .or_insert_with(|| Value::Object(serde_json::Map::new()))
        .as_object_mut()
        .ok_or("GLB asset.extras is not an object")?;
    extras.insert("forma_stamp".to_owned(), stamp_val);

    let mut json_bytes =
        serde_json::to_vec(&gltf).map_err(|e| format!("GLB JSON encode error: {e}"))?;
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(0x20); // space padding per glTF 2.0 spec
    }

    let mut bin_pad = bin.len();
    while bin_pad % 4 != 0 {
        bin_pad += 1;
    }

    let total_len = 12 + 8 + json_bytes.len() + if bin.is_empty() { 0 } else { 8 + bin_pad };
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total_len as u32).to_le_bytes());

    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json_bytes);

    if !bin.is_empty() {
        out.extend_from_slice(&(bin_pad as u32).to_le_bytes());
        out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
        out.extend_from_slice(bin);
        for _ in bin.len()..bin_pad {
            out.push(0);
        }
    }
    Ok(out)
}

/// Parse `# @forma:track=cad|game` and optional metadata header directives from a `.forma` script.
pub fn parse_forma_header(src: &str) -> Option<FormaStamp> {
    let mut found = false;
    let mut stamp = FormaStamp::default();
    for line in src.lines().take(32) {
        let trimmed = line.trim();
        let rest = if let Some(r) = trimmed.strip_prefix("# @forma:") {
            r.trim()
        } else if let Some(r) = trimmed.strip_prefix("#@forma:") {
            r.trim()
        } else {
            continue;
        };
        if let Some((k, v)) = rest.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "track" => {
                    found = true;
                    stamp.track = match val.to_ascii_lowercase().as_str() {
                        "game" | "art" | "lookdev" => TrackMode::Game,
                        _ => TrackMode::Cad,
                    };
                }
                "units" => {
                    stamp.units = val.to_owned();
                }
                "title" => {
                    found = true;
                    stamp.title = val.to_owned();
                }
                "drawing_no" | "dwg" => {
                    stamp.drawing_no = val.to_owned();
                }
                "material" => {
                    stamp.material = val.to_owned();
                }
                "scale" => {
                    stamp.scale = val.to_owned();
                }
                "mass_kg" | "mass" => {
                    if let Ok(m) = val.parse::<f64>() {
                        stamp.mass_kg = Some(m);
                    }
                }
                _ => {}
            }
        }
    }
    if found { Some(stamp) } else { None }
}

fn read_f32_le(bin: &[u8], off: usize) -> Option<f32> {
    let sl = bin.get(off..off + 4)?;
    Some(f32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]))
}

fn read_u16_le(bin: &[u8], off: usize) -> Option<u16> {
    let sl = bin.get(off..off + 2)?;
    Some(u16::from_le_bytes([sl[0], sl[1]]))
}

fn read_u32_le(bin: &[u8], off: usize) -> Option<u32> {
    let sl = bin.get(off..off + 4)?;
    Some(u32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]))
}

fn mat4_from_node(node: &Value) -> [f64; 16] {
    if let Some(arr) = node.get("matrix").and_then(Value::as_array) {
        if arr.len() == 16 {
            let mut m = [0.0; 16];
            for (i, v) in arr.iter().enumerate() {
                m[i] = v.as_f64().unwrap_or(0.0);
            }
            return m;
        }
    }
    let t = node
        .get("translation")
        .and_then(Value::as_array)
        .map(|a| {
            [
                a.first().and_then(Value::as_f64).unwrap_or(0.0),
                a.get(1).and_then(Value::as_f64).unwrap_or(0.0),
                a.get(2).and_then(Value::as_f64).unwrap_or(0.0),
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0]);
    let s = node
        .get("scale")
        .and_then(Value::as_array)
        .map(|a| {
            [
                a.first().and_then(Value::as_f64).unwrap_or(1.0),
                a.get(1).and_then(Value::as_f64).unwrap_or(1.0),
                a.get(2).and_then(Value::as_f64).unwrap_or(1.0),
            ]
        })
        .unwrap_or([1.0, 1.0, 1.0]);
    let q = node
        .get("rotation")
        .and_then(Value::as_array)
        .map(|a| {
            [
                a.first().and_then(Value::as_f64).unwrap_or(0.0),
                a.get(1).and_then(Value::as_f64).unwrap_or(0.0),
                a.get(2).and_then(Value::as_f64).unwrap_or(0.0),
                a.get(3).and_then(Value::as_f64).unwrap_or(1.0),
            ]
        })
        .unwrap_or([0.0, 0.0, 0.0, 1.0]);

    let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
    let x2 = x + x;
    let y2 = y + y;
    let z2 = z + z;
    let xx = x * x2;
    let xy = x * y2;
    let xz = x * z2;
    let yy = y * y2;
    let yz = y * z2;
    let zz = z * z2;
    let wx = w * x2;
    let wy = w * y2;
    let wz = w * z2;

    // Column-major glTF matrix
    [
        (1.0 - (yy + zz)) * s[0],
        (xy + wz) * s[0],
        (xz - wy) * s[0],
        0.0,
        (xy - wz) * s[1],
        (1.0 - (xx + zz)) * s[1],
        (yz + wx) * s[1],
        0.0,
        (xz + wy) * s[2],
        (yz - wx) * s[2],
        (1.0 - (xx + yy)) * s[2],
        0.0,
        t[0],
        t[1],
        t[2],
        1.0,
    ]
}

fn mat4_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut out = [0.0; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

fn mat4_transform_pt(m: &[f64; 16], p: Vec3) -> Vec3 {
    Vec3::new(
        m[0] * p.x + m[4] * p.y + m[8] * p.z + m[12],
        m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13],
        m[2] * p.x + m[6] * p.y + m[10] * p.z + m[14],
    )
}

/// Extract per-part Z-up `PolyMesh` solids (in millimeters if `scale_to_mm` is true) + full GLB metadata stats.
pub fn read_glb_parts_and_stats(
    bytes: &[u8],
    scale_to_mm: bool,
) -> Result<(Vec<(String, PolyMesh)>, GlbAssetStats), String> {
    let (gltf, bin) = parse_glb_chunks(bytes)?;
    let stamp = gltf
        .get("asset")
        .and_then(|a| a.get("extras"))
        .and_then(|e| e.get("forma_stamp"))
        .and_then(|s| serde_json::from_value::<FormaStamp>(s.clone()).ok());

    let accessors = gltf
        .get("accessors")
        .and_then(Value::as_array)
        .ok_or("GLB missing accessors")?;
    let buffer_views = gltf
        .get("bufferViews")
        .and_then(Value::as_array)
        .ok_or("GLB missing bufferViews")?;
    let meshes = gltf
        .get("meshes")
        .and_then(Value::as_array)
        .ok_or("GLB missing meshes")?;
    let nodes = gltf.get("nodes").and_then(Value::as_array);
    let materials = gltf.get("materials").and_then(Value::as_array);

    let material_names: Vec<String> = materials
        .map(|ms| {
            ms.iter()
                .enumerate()
                .map(|(i, m)| {
                    m.get("name")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("material_{i}"))
                })
                .collect()
        })
        .unwrap_or_default();

    let extensions_used: Vec<String> = gltf
        .get("extensionsUsed")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let scale_factor = if scale_to_mm { 1000.0 } else { 1.0 };

    // Build world matrices for nodes
    let mut node_list: Vec<(String, usize, [f64; 16])> = Vec::new();
    let ident = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    if let Some(ns) = nodes {
        let mut has_parent = vec![false; ns.len()];
        for n in ns {
            if let Some(ch) = n.get("children").and_then(Value::as_array) {
                for c in ch {
                    if let Some(ci) = c.as_u64() {
                        if (ci as usize) < has_parent.len() {
                            has_parent[ci as usize] = true;
                        }
                    }
                }
            }
        }
        let mut stack: Vec<(usize, [f64; 16])> = Vec::new();
        for (idx, &hp) in has_parent.iter().enumerate() {
            if !hp {
                stack.push((idx, ident));
            }
        }
        while let Some((ni, parent_m)) = stack.pop() {
            let n = &ns[ni];
            let local_m = mat4_from_node(n);
            let world_m = mat4_mul(&parent_m, &local_m);
            if let Some(mi) = n.get("mesh").and_then(Value::as_u64) {
                let name = n
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| meshes.get(mi as usize).and_then(|m| m.get("name")).and_then(Value::as_str))
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("part_{ni}"));
                node_list.push((name, mi as usize, world_m));
            }
            if let Some(ch) = n.get("children").and_then(Value::as_array) {
                for c in ch {
                    if let Some(ci) = c.as_u64() {
                        if (ci as usize) < ns.len() {
                            stack.push((ci as usize, world_m));
                        }
                    }
                }
            }
        }
    } else {
        for (mi, m) in meshes.iter().enumerate() {
            let name = m
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("part_{mi}"));
            node_list.push((name, mi, ident));
        }
    }

    let mut out_parts: Vec<(String, PolyMesh)> = Vec::new();
    let mut part_summaries: Vec<PartSummary> = Vec::new();
    let mut total_tris = 0usize;
    let mut total_verts = 0usize;
    let mut g_min = [f64::INFINITY; 3];
    let mut g_max = [f64::NEG_INFINITY; 3];

    for (name, mi, world_m) in node_list {
        let Some(mesh_obj) = meshes.get(mi) else { continue };
        let Some(prims) = mesh_obj.get("primitives").and_then(Value::as_array) else {
            continue;
        };
        let mut poly = PolyMesh::new();
        let mut p_min = [f64::INFINITY; 3];
        let mut p_max = [f64::NEG_INFINITY; 3];
        let mut p_mat = String::from("default");
        let mut p_tris = 0usize;

        for prim in prims {
            if let Some(mat_idx) = prim.get("material").and_then(Value::as_u64) {
                if let Some(mn) = material_names.get(mat_idx as usize) {
                    p_mat = mn.clone();
                }
            }
            let Some(pos_acc_idx) = prim
                .get("attributes")
                .and_then(|a| a.get("POSITION"))
                .and_then(Value::as_u64)
            else {
                continue;
            };
            let Some(pos_acc) = accessors.get(pos_acc_idx as usize) else { continue };
            let Some(bv_idx) = pos_acc.get("bufferView").and_then(Value::as_u64) else { continue };
            let Some(bv) = buffer_views.get(bv_idx as usize) else { continue };
            let count = pos_acc.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
            let bv_off = bv.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let acc_off = pos_acc.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let stride = bv.get("byteStride").and_then(Value::as_u64).unwrap_or(12) as usize;
            let base = bv_off + acc_off;

            let v_offset = poly.verts.len();
            for i in 0..count {
                let off = base + i * stride;
                let (Some(x), Some(y), Some(z)) =
                    (read_f32_le(bin, off), read_f32_le(bin, off + 4), read_f32_le(bin, off + 8))
                else {
                    break;
                };
                // Transform in glTF Y-up space, then convert back to CAD Z-up: (x, -z, y)
                let wp = mat4_transform_pt(&world_m, Vec3::new(f64::from(x), f64::from(y), f64::from(z)));
                let zup = Vec3::new(wp.x * scale_factor, -wp.z * scale_factor, wp.y * scale_factor);
                let arr = zup.to_array();
                for k in 0..3 {
                    p_min[k] = p_min[k].min(arr[k]);
                    p_max[k] = p_max[k].max(arr[k]);
                    g_min[k] = g_min[k].min(arr[k]);
                    g_max[k] = g_max[k].max(arr[k]);
                }
                poly.verts.push(zup);
            }

            let indices: Vec<usize> = if let Some(idx_acc_i) = prim.get("indices").and_then(Value::as_u64) {
                let Some(ia) = accessors.get(idx_acc_i as usize) else { continue };
                let Some(ibv_i) = ia.get("bufferView").and_then(Value::as_u64) else { continue };
                let Some(ibv) = buffer_views.get(ibv_i as usize) else { continue };
                let icount = ia.get("count").and_then(Value::as_u64).unwrap_or(0) as usize;
                let ctype = ia.get("componentType").and_then(Value::as_u64).unwrap_or(5123);
                let ibase = ibv.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize
                    + ia.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
                let mut v = Vec::with_capacity(icount);
                for i in 0..icount {
                    let idx_val = match ctype {
                        5121 => bin.get(ibase + i).map(|&b| b as usize),
                        5123 => read_u16_le(bin, ibase + i * 2).map(|x| x as usize),
                        5125 => read_u32_le(bin, ibase + i * 4).map(|x| x as usize),
                        _ => None,
                    };
                    if let Some(iv) = idx_val {
                        v.push(v_offset + iv);
                    }
                }
                v
            } else {
                (0..count).map(|i| v_offset + i).collect()
            };

            for tri in indices.chunks_exact(3) {
                if tri[0] < poly.verts.len() && tri[1] < poly.verts.len() && tri[2] < poly.verts.len() {
                    poly.add_face(vec![tri[0], tri[1], tri[2]], 0, None);
                    p_tris += 1;
                }
            }
        }

        if !poly.verts.is_empty() && p_tris > 0 {
            total_tris += p_tris;
            total_verts += poly.verts.len();
            part_summaries.push(PartSummary {
                name: name.clone(),
                triangles: p_tris,
                vertices: poly.verts.len(),
                material: p_mat,
                bbox_min: p_min,
                bbox_max: p_max,
            });
            out_parts.push((name, poly));
        }
    }

    if !g_min[0].is_finite() {
        g_min = [0.0; 3];
        g_max = [0.0; 3];
    }

    let mesh_count = out_parts.len();
    let stats = GlbAssetStats {
        stamp,
        total_triangles: total_tris,
        total_vertices: total_verts,
        mesh_count,
        material_names,
        extensions_used,
        bbox_min: g_min,
        bbox_max: g_max,
        parts: part_summaries,
    };
    Ok((out_parts, stats))
}
