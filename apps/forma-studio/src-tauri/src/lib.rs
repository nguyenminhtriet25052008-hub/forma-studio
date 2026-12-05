use base64::Engine as _;
use forma_core::{PolyMesh, Scene, Unit};
use forma_drawing::{
    BomItem, DrawingConfig, DrawingOutput, FormaStamp, GlbAssetStats, TrackMode,
    compose_tcvn_drawing, export_tcvn_dxf, export_tcvn_pdf, export_tcvn_svg,
    parse_forma_header, read_glb_parts_and_stats, write_glb_stamp,
};
use forma_lang::{Dialect, eval_script};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::State;

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

struct LoadedDoc {
    parts: Vec<(String, PolyMesh)>,
    glb_bytes: Vec<u8>,
    unit: Unit,
}

struct AppState {
    docs: Mutex<HashMap<String, LoadedDoc>>,
    launch_files: Vec<String>,
}

#[derive(Serialize)]
struct OpenModelResponse {
    tab_id: String,
    file_name: String,
    file_path: String,
    ext: String,
    track: TrackMode,
    stamp_detected: bool,
    stamp: FormaStamp,
    stats: GlbAssetStats,
    glb_base64: String,
}

#[derive(Serialize)]
struct HdriEntry {
    name: String,
    path: String,
}

fn default_bom_from_parts(parts: &[(String, PolyMesh)]) -> Vec<BomItem> {
    parts
        .iter()
        .enumerate()
        .take(24)
        .map(|(i, (name, _))| BomItem {
            id: (i + 1) as u32,
            name: name.clone(),
            qty: 1,
            material: "Thep hop kim".to_owned(),
            note: String::new(),
        })
        .collect()
}

#[tauri::command]
fn get_launch_files(state: State<'_, AppState>) -> Vec<String> {
    state.launch_files.clone()
}

#[tauri::command]
fn open_model(path: String, state: State<'_, AppState>) -> Result<OpenModelResponse, String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err(format!("Khong tim thay tep: {path}"));
    }
    let file_name = p
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("model")
        .to_owned();
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("MODEL")
        .to_owned();
    let ext = p
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let (parts, glb_bytes, stamp_opt, stats, unit) = match ext.as_str() {
        "forma" => {
            let src = std::fs::read_to_string(p).map_err(|e| format!("Loi doc .forma: {e}"))?;
            let hdr_stamp = parse_forma_header(&src);
            let mut scene = Scene::new();
            eval_script(&mut scene, Dialect::Pipe, &src)?;
            let raw_glb = scene
                .export_scene_glb_bytes(true)
                .map_err(|e| format!("Loi xuat GLB tu .forma: {e}"))?;
            let unit = scene.unit;
            let scale_to_mm = matches!(unit, Unit::Millimeter);
            let (parts, mut stats) = read_glb_parts_and_stats(&raw_glb, scale_to_mm)?;
            stats.stamp = hdr_stamp.clone();
            let stamped_glb = if let Some(ref st) = hdr_stamp {
                write_glb_stamp(&raw_glb, st).unwrap_or(raw_glb)
            } else {
                raw_glb
            };
            (parts, stamped_glb, hdr_stamp, stats, unit)
        }
        "glb" => {
            let raw_glb = std::fs::read(p).map_err(|e| format!("Loi doc .glb: {e}"))?;
            // Detect mm vs m from stamp (default mm for CAD, m for Game)
            let pre_stamp = forma_drawing::read_glb_stamp(&raw_glb);
            let is_mm = pre_stamp
                .as_ref()
                .map(|s| s.units.eq_ignore_ascii_case("mm"))
                .unwrap_or(true);
            let (parts, stats) = read_glb_parts_and_stats(&raw_glb, is_mm)?;
            let unit = if is_mm { Unit::Millimeter } else { Unit::Meter };
            (parts, raw_glb, pre_stamp, stats, unit)
        }
        "stl" | "obj" => {
            let mesh = forma_core::import::import_mesh(p)?;
            let glb = forma_core::export::write_glb_bytes_with_unit(&mesh, true, Unit::Millimeter)?;
            let (parts, stats) = read_glb_parts_and_stats(&glb, true)?;
            (parts, glb, None, stats, Unit::Millimeter)
        }
        _ => return Err(format!("Dinh dang .{ext} chua duoc ho tro (ho tro: .glb, .forma, .stl, .obj)")),
    };

    let stamp_detected = stamp_opt.is_some();
    let mut stamp = stamp_opt.unwrap_or_else(|| {
        // Heuristic fallback when external GLB has no forma_stamp:
        // if it uses glTF PBR extensions or has many textures, still default to CAD unless user switches,
        // preserving clean manual override.
        FormaStamp {
            track: if !stats.extensions_used.is_empty() {
                TrackMode::Game
            } else {
                TrackMode::Cad
            },
            title: stem.to_uppercase(),
            drawing_no: format!("FM-{}", stem.chars().take(8).collect::<String>().to_uppercase()),
            ..FormaStamp::default()
        }
    });
    if stamp.title.is_empty() {
        stamp.title = stem.to_uppercase();
    }
    if stamp.bom.is_empty() {
        stamp.bom = default_bom_from_parts(&parts);
    }

    let glb_base64 = base64::engine::general_purpose::STANDARD.encode(&glb_bytes);
    let tab_id = format!("tab_{}", NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed));

    let mut guard = state
        .docs
        .lock()
        .map_err(|_| "State lock poisoned".to_owned())?;
    guard.insert(tab_id.clone(), LoadedDoc { parts, glb_bytes, unit });

    Ok(OpenModelResponse {
        tab_id,
        file_name,
        file_path: path,
        ext,
        track: stamp.track,
        stamp_detected,
        stamp,
        stats,
        glb_base64,
    })
}

#[tauri::command]
fn generate_drawing(
    tab_id: String,
    config: DrawingConfig,
    state: State<'_, AppState>,
) -> Result<DrawingOutput, String> {
    let guard = state
        .docs
        .lock()
        .map_err(|_| "State lock poisoned".to_owned())?;
    let doc = guard.get(&tab_id).ok_or("Tab khong ton tai")?;
    Ok(compose_tcvn_drawing(&doc.parts, &config))
}

#[tauri::command]
fn export_drawing(
    tab_id: String,
    config: DrawingConfig,
    format: String,
    save_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let guard = state
        .docs
        .lock()
        .map_err(|_| "State lock poisoned".to_owned())?;
    let doc = guard.get(&tab_id).ok_or("Tab khong ton tai")?;
    let sheet = forma_drawing::export_tcvn::compose_sheet(&doc.parts, &config);

    match format.to_ascii_lowercase().as_str() {
        "svg" => {
            let svg = export_tcvn_svg(&sheet);
            std::fs::write(&save_path, svg.as_bytes()).map_err(|e| format!("Loi ghi SVG: {e}"))?;
        }
        "pdf" => {
            let pdf = export_tcvn_pdf(&sheet);
            std::fs::write(&save_path, &pdf).map_err(|e| format!("Loi ghi PDF: {e}"))?;
        }
        "dxf" => {
            let dxf = export_tcvn_dxf(&sheet);
            std::fs::write(&save_path, dxf.as_bytes()).map_err(|e| format!("Loi ghi DXF: {e}"))?;
        }
        other => return Err(format!("Dinh dang xuat khong ho tro: {other}")),
    }
    Ok(save_path)
}

#[tauri::command]
fn batch_export_parts(
    tab_id: String,
    base_config: DrawingConfig,
    format: String,
    out_dir: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let guard = state
        .docs
        .lock()
        .map_err(|_| "State lock poisoned".to_owned())?;
    let doc = guard.get(&tab_id).ok_or("Tab khong ton tai")?;

    let dir = Path::new(&out_dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Loi tao thu muc: {e}"))?;

    let ext = format.to_ascii_lowercase();
    if !matches!(ext.as_str(), "svg" | "pdf" | "dxf") {
        return Err(format!("Dinh dang xuat khong ho tro: {ext}"));
    }

    // Collect distinct non-fastener custom parts for detail sheets
    let mut custom_parts: Vec<String> = Vec::new();
    for (name, _) in &doc.parts {
        let low = name.to_ascii_lowercase();
        let is_fastener = low.starts_with("bolt")
            || low.starts_with("screw")
            || low.starts_with("nut_")
            || low.starts_with("washer");
        if !is_fastener && !custom_parts.contains(name) {
            custom_parts.push(name.clone());
        }
    }
    let total_sheets = 1 + custom_parts.len();
    let mut written = Vec::with_capacity(total_sheets);

    let write_one = |cfg: &DrawingConfig, path: &Path| -> Result<(), String> {
        let sheet = forma_drawing::export_tcvn::compose_sheet(&doc.parts, cfg);
        match ext.as_str() {
            "svg" => {
                let s = export_tcvn_svg(&sheet);
                std::fs::write(path, s.as_bytes()).map_err(|e| format!("Loi ghi SVG: {e}"))
            }
            "pdf" => {
                let b = export_tcvn_pdf(&sheet);
                std::fs::write(path, &b).map_err(|e| format!("Loi ghi PDF: {e}"))
            }
            "dxf" => {
                let d = export_tcvn_dxf(&sheet);
                std::fs::write(path, d.as_bytes()).map_err(|e| format!("Loi ghi DXF: {e}"))
            }
            _ => unreachable!(),
        }
    };

    // Sheet 1: Full Assembly
    let mut asm_cfg = base_config.clone();
    asm_cfg.part_filter = None;
    asm_cfg.sheet_label = format!("1/{total_sheets}");
    let asm_path = dir.join(format!("01_ASSEMBLY.{ext}"));
    write_one(&asm_cfg, &asm_path)?;
    written.push(asm_path.display().to_string());

    // Sheets 2..N: Isolated Detail Part Drawings
    for (idx, part_name) in custom_parts.iter().enumerate() {
        let safe: String = part_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        let mut p_cfg = base_config.clone();
        p_cfg.part_filter = Some(part_name.clone());
        p_cfg.show_bom = false;
        p_cfg.balloons.clear();
        p_cfg.sheet_label = format!("{}/{total_sheets}", idx + 2);
        let en = base_config.lang == forma_drawing::DrawingLang::En;
        p_cfg.title = format!("{}: {}", if en { "PART" } else { "CHI TIET" }, part_name.to_uppercase());
        p_cfg.drawing_no = format!("{}-{:02}", base_config.drawing_no, idx + 1);
        let p_path = dir.join(format!("{:02}_{safe}.{ext}", idx + 2));
        write_one(&p_cfg, &p_path)?;
        written.push(p_path.display().to_string());
    }

    Ok(written)
}

#[tauri::command]
fn export_step(
    tab_id: String,
    save_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let guard = state
        .docs
        .lock()
        .map_err(|_| "State lock poisoned".to_owned())?;
    let doc = guard.get(&tab_id).ok_or("Tab khong ton tai")?;
    let refs: Vec<(&str, &PolyMesh)> = doc.parts.iter().map(|(n, m)| (n.as_str(), m)).collect();
    let step_bytes = forma_core::export::write_scene_step_bytes_with_unit(&refs, doc.unit)?;
    std::fs::write(&save_path, &step_bytes).map_err(|e| format!("Loi ghi STEP: {e}"))?;
    Ok(save_path)
}

#[tauri::command]
fn save_stamped_glb(
    tab_id: String,
    stamp: FormaStamp,
    save_path: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let guard = state
        .docs
        .lock()
        .map_err(|_| "State lock poisoned".to_owned())?;
    let doc = guard.get(&tab_id).ok_or("Tab khong ton tai")?;
    let out = write_glb_stamp(&doc.glb_bytes, &stamp)?;
    std::fs::write(&save_path, &out).map_err(|e| format!("Loi ghi GLB: {e}"))?;
    Ok(save_path)
}

#[tauri::command]
fn close_tab(tab_id: String, state: State<'_, AppState>) {
    if let Ok(mut guard) = state.docs.lock() {
        guard.remove(&tab_id);
    }
}

#[tauri::command]
fn list_local_hdris() -> Vec<HdriEntry> {
    let mut out = Vec::new();
    let mut candidates = Vec::new();
    if let Ok(lib) = std::env::var("FORMA_PBR_LIB") {
        candidates.push(PathBuf::from(lib).join("_hdri"));
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        candidates.push(PathBuf::from(home).join(".gemini/antigravity/scratch/forma_pbr_library/_hdri"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("forma_pbr_library/_hdri"));
        }
    }
    for dir in candidates {
        if dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for ent in entries.flatten() {
                    let p = ent.path();
                    if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("hdr")) {
                        if let (Some(name), Some(ps)) = (p.file_stem().and_then(|s| s.to_str()), p.to_str()) {
                            if !out.iter().any(|x: &HdriEntry| x.path == ps) {
                                out.push(HdriEntry { name: name.to_owned(), path: ps.to_owned() });
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[tauri::command]
fn read_hdri_b64(path: String) -> Result<String, String> {
    let bytes = std::fs::read(&path).map_err(|e| format!("Loi doc HDRI: {e}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

pub fn run() {
    let launch_files: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            docs: Mutex::new(HashMap::new()),
            launch_files,
        })
        .invoke_handler(tauri::generate_handler![
            get_launch_files,
            open_model,
            generate_drawing,
            export_drawing,
            batch_export_parts,
            export_step,
            save_stamped_glb,
            close_tab,
            list_local_hdris,
            read_hdri_b64,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Forma Studio");
}
