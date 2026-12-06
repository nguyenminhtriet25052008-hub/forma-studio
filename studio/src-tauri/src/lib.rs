mod sim_commands;

use base64::Engine as _;
use forma_core::{audit_cad_overlaps, CadInterferenceReport, PolyMesh, Scene, Unit};
use forma_drawing::{
    BomItem, DrawingConfig, DrawingLang, DrawingOutput, FormaStamp, GlbAssetStats, PaperSize,
    SectionAxis, TrackMode, compose_tcvn_drawing, export_tcvn_dxf, export_tcvn_pdf,
    export_tcvn_svg, parse_forma_header, read_glb_parts_and_stats, write_glb_stamp,
};
use forma_lang::{Dialect, eval_script};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, State};

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Serialize, Deserialize)]
struct SnapshotJob {
    file_path: String,
    out_dir: String,
    views: Vec<String>,
    light_bg: bool,
}

struct LoadedDoc {
    parts: Vec<(String, PolyMesh)>,
    glb_bytes: Vec<u8>,
    unit: Unit,
    track: TrackMode,
    cad_interference: CadInterferenceReport,
}

fn ensure_cad_overlap_free(doc: &LoadedDoc) -> Result<(), String> {
    if doc.track == TrackMode::Cad && !doc.cad_interference.passed {
        let details = doc
            .cad_interference
            .violations
            .iter()
            .take(5)
            .map(|v| v.message.as_str())
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(format!(
            "CAM XUAT CAD DO CHONG CHAT LAYER / GIAO CAT KHOI ({} loi): {details}",
            doc.cad_interference.violations.len()
        ));
    }
    Ok(())
}

struct AppState {
    docs: Mutex<HashMap<String, LoadedDoc>>,
    launch_files: Vec<String>,
    snapshot_job: Option<SnapshotJob>,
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
    cad_interference: CadInterferenceReport,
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
fn get_snapshot_job(state: State<'_, AppState>) -> Option<SnapshotJob> {
    state.snapshot_job.clone()
}

#[tauri::command]
fn save_snapshot_png(out_dir: String, filename: String, data_url: String) -> Result<String, String> {
    let dir = Path::new(&out_dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Loi tao thu muc: {e}"))?;
    let b64 = data_url
        .split_once(',')
        .map(|(_, rest)| rest)
        .unwrap_or(data_url.as_str());
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("Loi giai ma PNG base64: {e}"))?;
    let out_path = dir.join(&filename);
    std::fs::write(&out_path, &bytes).map_err(|e| format!("Loi ghi PNG: {e}"))?;
    Ok(out_path.display().to_string())
}

#[tauri::command]
fn finish_snapshot(app: AppHandle, out_dir: String, manifest_json: String) -> Result<(), String> {
    let dir = Path::new(&out_dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Loi tao thu muc: {e}"))?;
    let manifest_path = dir.join("snapshot_manifest.json");
    let _ = std::fs::write(&manifest_path, manifest_json.as_bytes());
    app.exit(0);
    Ok(())
}

struct LoadedModelBundle {
    file_name: String,
    ext: String,
    parts: Vec<(String, PolyMesh)>,
    glb_bytes: Vec<u8>,
    stamp_detected: bool,
    stamp: FormaStamp,
    stats: GlbAssetStats,
    unit: Unit,
    cad_interference: CadInterferenceReport,
}

fn load_model_from_disk(path: &str) -> Result<LoadedModelBundle, String> {
    let p = Path::new(path);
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
    let mut stamp = stamp_opt.unwrap_or_else(|| FormaStamp {
        track: if !stats.extensions_used.is_empty() {
            TrackMode::Game
        } else {
            TrackMode::Cad
        },
        title: stem.to_uppercase(),
        drawing_no: format!(
            "FM-{}",
            stem.chars().take(8).collect::<String>().to_uppercase()
        ),
        ..FormaStamp::default()
    });
    if stamp.title.is_empty() {
        stamp.title = stem.to_uppercase();
    }
    if stamp.bom.is_empty() {
        stamp.bom = default_bom_from_parts(&parts);
    }

    let cad_interference = if stamp.track == TrackMode::Cad {
        audit_cad_overlaps(&parts)
    } else {
        CadInterferenceReport {
            passed: true,
            total_pairs_checked: 0,
            violations: Vec::new(),
            summary: "Game Track: CAD overlap gate bypassed".to_owned(),
        }
    };

    Ok(LoadedModelBundle {
        file_name,
        ext,
        parts,
        glb_bytes,
        stamp_detected,
        stamp,
        stats,
        unit,
        cad_interference,
    })
}

#[tauri::command]
fn open_model(path: String, state: State<'_, AppState>) -> Result<OpenModelResponse, String> {
    let loaded = load_model_from_disk(&path)?;
    let glb_base64 = base64::engine::general_purpose::STANDARD.encode(&loaded.glb_bytes);
    let tab_id = format!("tab_{}", NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed));

    let mut guard = state
        .docs
        .lock()
        .map_err(|_| "State lock poisoned".to_owned())?;
    guard.insert(
        tab_id.clone(),
        LoadedDoc {
            parts: loaded.parts,
            glb_bytes: loaded.glb_bytes,
            unit: loaded.unit,
            track: loaded.stamp.track,
            cad_interference: loaded.cad_interference.clone(),
        },
    );

    Ok(OpenModelResponse {
        tab_id,
        file_name: loaded.file_name,
        file_path: path,
        ext: loaded.ext,
        track: loaded.stamp.track,
        stamp_detected: loaded.stamp_detected,
        stamp: loaded.stamp,
        stats: loaded.stats,
        glb_base64,
        cad_interference: loaded.cad_interference,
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
    ensure_cad_overlap_free(doc)?;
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
    ensure_cad_overlap_free(doc)?;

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
    ensure_cad_overlap_free(doc)?;
    let refs: Vec<(&str, &PolyMesh)> = doc.parts.iter().map(|(n, m)| (n.as_str(), m)).collect();
    let step_bytes = forma_core::export::write_scene_step_bytes_with_unit(&refs, doc.unit)?;
    std::fs::write(&save_path, &step_bytes).map_err(|e| format!("Loi ghi STEP: {e}"))?;
    Ok(save_path)
}

#[derive(Serialize)]
struct LoadedAssetResponse {
    file_name: String,
    file_path: String,
    ext: String,
    stats: GlbAssetStats,
    glb_base64: String,
}

#[tauri::command]
fn load_asset_glb(path: String) -> Result<LoadedAssetResponse, String> {
    let loaded = load_model_from_disk(&path)?;
    let glb_base64 = base64::engine::general_purpose::STANDARD.encode(&loaded.glb_bytes);
    Ok(LoadedAssetResponse {
        file_name: loaded.file_name,
        file_path: path,
        ext: loaded.ext,
        stats: loaded.stats,
        glb_base64,
    })
}

#[tauri::command]
fn save_assembled_glb(
    glb_base64: String,
    mut stamp: FormaStamp,
    save_path: String,
) -> Result<String, String> {
    let raw_bytes = base64::engine::general_purpose::STANDARD
        .decode(glb_base64.as_bytes())
        .map_err(|e| format!("Loi giai ma GLB base64: {e}"))?;
    if raw_bytes.len() < 12 || &raw_bytes[0..4] != b"glTF" {
        return Err("Du lieu GLB xuat ra khong hop le (thieu header glTF)".to_owned());
    }
    stamp.track = TrackMode::Game;
    let out = write_glb_stamp(&raw_bytes, &stamp)?;
    std::fs::write(&save_path, &out).map_err(|e| format!("Loi ghi GLB: {e}"))?;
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
    if stamp.track == TrackMode::Cad {
        ensure_cad_overlap_free(doc)?;
    }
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
    candidates.push(PathBuf::from(r"C:\FormaStudio\assets\pbr_library\_hdri"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets/pbr_library/_hdri"));
            candidates.push(dir.join("forma_pbr_library/_hdri"));
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        candidates.push(PathBuf::from(home).join(".gemini/antigravity/scratch/forma_pbr_library/_hdri"));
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

fn write_tcvn_sheet(parts: &[(String, PolyMesh)], cfg: &DrawingConfig, ext: &str, path: &Path) -> Result<(), String> {
    let sheet = forma_drawing::export_tcvn::compose_sheet(parts, cfg);
    match ext {
        "svg" => std::fs::write(path, export_tcvn_svg(&sheet).as_bytes()).map_err(|e| format!("Loi ghi SVG: {e}")),
        "pdf" => std::fs::write(path, &export_tcvn_pdf(&sheet)).map_err(|e| format!("Loi ghi PDF: {e}")),
        "dxf" => std::fs::write(path, export_tcvn_dxf(&sheet).as_bytes()).map_err(|e| format!("Loi ghi DXF: {e}")),
        other => Err(format!("Dinh dang xuat khong ho tro: {other}")),
    }
}

fn run_headless_tcvn_batch(args: &[String]) -> Result<(), String> {
    let mut file_path = String::new();
    let mut out_dir = String::from("./tcvn_out");
    let mut formats: Vec<String> = vec!["svg".to_owned(), "pdf".to_owned()];
    let mut paper = PaperSize::A3;
    let mut scale = String::from("auto");
    let mut section_enabled = false;
    let mut section_axis = SectionAxis::Y;
    let mut section_ratio = 0.5_f64;
    let mut lang = DrawingLang::Vi;
    let mut designer = String::from("Nguyen Minh Triet");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--tcvn-batch" if i + 1 < args.len() => { file_path = args[i + 1].clone(); i += 2; }
            "--out-dir" | "-o" if i + 1 < args.len() => { out_dir = args[i + 1].clone(); i += 2; }
            "--format" | "-f" if i + 1 < args.len() => {
                formats = args[i + 1].split(',').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
                i += 2;
            }
            "--paper" if i + 1 < args.len() => {
                paper = match args[i + 1].to_ascii_uppercase().as_str() {
                    "A4" => PaperSize::A4,
                    "A2" => PaperSize::A2,
                    "A1" => PaperSize::A1,
                    _ => PaperSize::A3,
                };
                i += 2;
            }
            "--scale" if i + 1 < args.len() => { scale = args[i + 1].clone(); i += 2; }
            "--section" if i + 1 < args.len() => {
                let s = args[i + 1].to_ascii_lowercase();
                let mut sp = s.split(':');
                section_axis = match sp.next().unwrap_or("y") {
                    "x" => SectionAxis::X,
                    "z" => SectionAxis::Z,
                    _ => SectionAxis::Y,
                };
                if let Some(r) = sp.next().and_then(|v| v.parse::<f64>().ok()) {
                    section_ratio = r.clamp(0.05, 0.95);
                }
                section_enabled = true;
                i += 2;
            }
            "--lang" if i + 1 < args.len() => {
                lang = if args[i + 1].eq_ignore_ascii_case("en") { DrawingLang::En } else { DrawingLang::Vi };
                i += 2;
            }
            "--designer" if i + 1 < args.len() => { designer = args[i + 1].clone(); i += 2; }
            _ => { i += 1; }
        }
    }
    if file_path.is_empty() {
        return Err("Thieu duong dan tep cho --tcvn-batch".to_owned());
    }

    let loaded = load_model_from_disk(&file_path)?;
    if loaded.stamp.track == TrackMode::Cad && !loaded.cad_interference.passed {
        let details = loaded
            .cad_interference
            .violations
            .iter()
            .map(|v| v.message.as_str())
            .collect::<Vec<_>>()
            .join("\n  - ");
        return Err(format!(
            "CRITICAL CAD OVERLAP BLOCKED (--tcvn-batch aborted, {} violation(s)):\n  - {details}",
            loaded.cad_interference.violations.len()
        ));
    }
    let dir = Path::new(&out_dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Loi tao thu muc: {e}"))?;

    let mut custom_parts: Vec<String> = Vec::new();
    for (name, _) in &loaded.parts {
        let low = name.to_ascii_lowercase();
        let is_fastener = low.starts_with("bolt") || low.starts_with("screw") || low.starts_with("nut_") || low.starts_with("washer");
        if !is_fastener && !custom_parts.contains(name) {
            custom_parts.push(name.clone());
        }
    }

    let total_sheets = 1 + custom_parts.len();
    let base_cfg = DrawingConfig {
        paper,
        scale: if scale == "auto" && !loaded.stamp.scale.is_empty() { loaded.stamp.scale.clone() } else { scale },
        show_hidden: true,
        show_iso: true,
        section_enabled,
        section_axis,
        section_ratio,
        show_bom: true,
        part_filter: None,
        sheet_label: format!("1/{total_sheets}"),
        title: loaded.stamp.title.clone(),
        drawing_no: if loaded.stamp.drawing_no.is_empty() { "FM-00-00".to_owned() } else { loaded.stamp.drawing_no.clone() },
        material: if loaded.stamp.material.is_empty() { "Thep hop kim".to_owned() } else { loaded.stamp.material.clone() },
        mass_text: loaded.stamp.mass_kg.map(|m| format!("{m:.2} kg")).unwrap_or_else(|| "-".to_owned()),
        designer,
        bom: loaded.stamp.bom.clone(),
        user_dims: vec![],
        datums: vec![],
        gdts: vec![],
        features: vec![],
        balloons: vec![],
        spec_tables: loaded.stamp.spec_tables.clone(),
        lang,
    };

    let mut written = Vec::new();
    for ext in &formats {
        let asm_path = dir.join(format!("01_ASSEMBLY.{ext}"));
        write_tcvn_sheet(&loaded.parts, &base_cfg, ext, &asm_path)?;
        written.push(asm_path.display().to_string());

        for (idx, part_name) in custom_parts.iter().enumerate() {
            let safe: String = part_name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect();
            let mut p_cfg = base_cfg.clone();
            p_cfg.part_filter = Some(part_name.clone());
            p_cfg.show_bom = false;
            p_cfg.scale = "auto".to_owned();
            p_cfg.section_enabled = false;
            p_cfg.sheet_label = format!("{}/{total_sheets}", idx + 2);
            p_cfg.title = format!("{}: {}", if lang == DrawingLang::En { "PART" } else { "CHI TIET" }, part_name.to_uppercase());
            p_cfg.drawing_no = format!("{}-{:02}", base_cfg.drawing_no, idx + 1);
            let p_path = dir.join(format!("{:02}_{safe}.{ext}", idx + 2));
            write_tcvn_sheet(&loaded.parts, &p_cfg, ext, &p_path)?;
            written.push(p_path.display().to_string());
        }
    }

    let report = serde_json::json!({
        "status": "OK",
        "file": file_path,
        "track": loaded.stamp.track,
        "stamp_detected": loaded.stamp_detected,
        "parts_count": loaded.parts.len(),
        "custom_detail_sheets": custom_parts.len(),
        "bom_count": loaded.stamp.bom.len(),
        "stats": loaded.stats,
        "exported_files": written,
    });
    let rep_path = dir.join("qa_report.json");
    std::fs::write(&rep_path, serde_json::to_string_pretty(&report).unwrap_or_default().as_bytes())
        .map_err(|e| format!("Loi ghi qa_report.json: {e}"))?;
    Ok(())
}

#[cfg(windows)]
fn acquire_webview2_profile_guard() -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;

    if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_some() {
        return None;
    }

    let lock_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let lock_path = lock_dir.join("forma-studio-webview.lock");

    match std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&lock_path)
    {
        Ok(file) => Some(file),
        Err(_) => {
            // Another instance holds the default WebView2 profile: isolate this instance's
            // WebView2 user data folder so it launches cleanly instead of panicking with 0x800700AA.
            let isolated = std::env::temp_dir()
                .join(format!("forma-studio-wv2-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&isolated);
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &isolated);
            None
        }
    }
}

#[cfg(not(windows))]
fn acquire_webview2_profile_guard() -> Option<std::fs::File> {
    None
}

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Headless pure-Rust Mechatronics simulation test
    if args.iter().any(|a| a == "--sim-test") {
        if let Err(err) = sim_commands::run_headless_sim_test(&args) {
            eprintln!("SIM TEST ERROR: {err}");
            std::process::exit(1);
        }
        return;
    }

    // Headless pure-Rust TCVN batch export & QA report (zero GUI overhead)
    if args.iter().any(|a| a == "--tcvn-batch") {
        if let Err(err) = run_headless_tcvn_batch(&args) {
            let err_dir = args
                .windows(2)
                .find(|w| w[0] == "--out-dir" || w[0] == "-o")
                .map(|w| w[1].clone())
                .unwrap_or_else(|| ".".to_owned());
            let _ = std::fs::create_dir_all(&err_dir);
            let _ = std::fs::write(
                Path::new(&err_dir).join("qa_report.json"),
                serde_json::json!({ "status": "ERR", "error": err }).to_string(),
            );
            std::process::exit(1);
        }
        return;
    }

    // Parse optional --snapshot job for real WebView2 GPU screenshot inspection
    let mut snapshot_job: Option<SnapshotJob> = None;
    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        if let Some(file_path) = args.get(pos + 1) {
            let out_dir = args
                .windows(2)
                .find(|w| w[0] == "--out-dir" || w[0] == "-o")
                .map(|w| w[1].clone())
                .unwrap_or_else(|| "./forma_snapshots".to_owned());
            let views: Vec<String> = args
                .windows(2)
                .find(|w| w[0] == "--views")
                .map(|w| {
                    w[1].split(',')
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let light_bg = args.iter().any(|a| a == "--light-bg");
            snapshot_job = Some(SnapshotJob {
                file_path: file_path.clone(),
                out_dir,
                views,
                light_bg,
            });
        }
    }

    let launch_files: Vec<String> = if snapshot_job.is_some() {
        vec![]
    } else {
        args.into_iter().filter(|a| !a.starts_with('-')).collect()
    };

    // Guard against WebView2 HRESULT(0x800700AA) "The requested resource is in use."
    // when another forma-studio.exe GUI instance is still open or shutting down.
    let _webview_lock_guard = acquire_webview2_profile_guard();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            docs: Mutex::new(HashMap::new()),
            launch_files,
            snapshot_job,
        })
        .manage(sim_commands::SimState::default())
        .invoke_handler(tauri::generate_handler![
            get_launch_files,
            get_snapshot_job,
            save_snapshot_png,
            finish_snapshot,
            open_model,
            load_asset_glb,
            save_assembled_glb,
            generate_drawing,
            export_drawing,
            batch_export_parts,
            export_step,
            save_stamped_glb,
            close_tab,
            list_local_hdris,
            read_hdri_b64,
            sim_commands::sim_load_project,
            sim_commands::sim_compile_ino,
            sim_commands::sim_step,
            sim_commands::sim_interact,
            sim_commands::sim_reset,
            sim_commands::sim_list_examples,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Forma Studio");
}
