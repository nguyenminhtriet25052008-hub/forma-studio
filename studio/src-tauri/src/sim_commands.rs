use base64::Engine as _;
use forma_core::{audit_cad_overlaps_posed, CadInterferenceReport, CadPoseTransform, PolyMesh, Scene};
use forma_drawing::read_glb_parts_and_stats;
use forma_lang::{eval_script, Dialect};
use forma_sim::builtin_mcu::{BuiltinMcu, CompactorFsmMcu, GearBenchMcu};
use forma_sim::schema::{JointSpec, PinBusOut, SimProject};
use forma_sim::{SimEngine, SimInteraction, SimStepOutput};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::State;

static NEXT_SIM_ID: AtomicU64 = AtomicU64::new(1);

pub struct SimSession {
    pub engine: SimEngine,
    pub project_dir: PathBuf,
    pub parts: Vec<(String, PolyMesh)>,
    pub last_overlap_check_s: f64,
    pub last_cad_interference: CadInterferenceReport,
}

#[derive(Serialize)]
pub struct SimStepResponse {
    #[serde(flatten)]
    pub step: SimStepOutput,
    pub cad_interference: CadInterferenceReport,
}

fn build_cad_poses(engine: &SimEngine) -> HashMap<String, CadPoseTransform> {
    let mut poses = HashMap::new();
    for j in &engine.project.mechanics.joints {
        match j {
            JointSpec::Revolute {
                id,
                node,
                pivot_mm,
                axis,
                ..
            }
            | JointSpec::SpringHinge {
                id,
                node,
                pivot_mm,
                axis,
                ..
            } => {
                let angle_rad = engine
                    .mechanics
                    .joints
                    .get(id)
                    .map(|r| r.pos)
                    .unwrap_or(0.0);
                poses.insert(
                    node.clone(),
                    CadPoseTransform {
                        pivot: *pivot_mm,
                        axis: *axis,
                        angle_rad,
                        translation: [0.0, 0.0, 0.0],
                    },
                );
            }
            JointSpec::Prismatic { id, node, axis, .. } => {
                let disp = engine
                    .mechanics
                    .joints
                    .get(id)
                    .map(|r| r.pos)
                    .unwrap_or(0.0);
                poses.insert(
                    node.clone(),
                    CadPoseTransform {
                        pivot: [0.0, 0.0, 0.0],
                        axis: [0.0, 0.0, 1.0],
                        angle_rad: 0.0,
                        translation: [axis[0] * disp, axis[1] * disp, axis[2] * disp],
                    },
                );
            }
        }
    }
    poses
}

fn load_glb_or_forma_parts_and_b64(
    path: &Path,
    units_mm: bool,
) -> Result<(Vec<(String, PolyMesh)>, String), String> {
    if !path.exists() {
        return Err(format!("Khong tim thay tep 3D: {}", path.display()));
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = if ext == "forma" {
        let src = std::fs::read_to_string(path).map_err(|e| format!("Loi doc .forma: {e}"))?;
        let mut scene = Scene::new();
        eval_script(&mut scene, Dialect::Pipe, &src)?;
        scene
            .export_scene_glb_bytes(true)
            .map_err(|e| format!("Loi xuat GLB tu .forma: {e}"))?
    } else {
        std::fs::read(path).map_err(|e| format!("Loi doc GLB: {e}"))?
    };
    let (parts, _) = read_glb_parts_and_stats(&bytes, units_mm)?;
    Ok((parts, base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

pub struct SimState {
    pub sessions: Mutex<HashMap<String, SimSession>>,
}

impl Default for SimState {
    fn default() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }
}

#[derive(Serialize)]
pub struct SpawnableMeshBundle {
    pub intact_glb_b64: Option<String>,
    pub crushed_glb_b64: Option<String>,
}

#[derive(Serialize)]
pub struct SimLoadedProject {
    pub session_id: String,
    pub project_path: String,
    pub project: SimProject,
    pub model_glb_base64: String,
    pub spawnable_meshes: HashMap<String, SpawnableMeshBundle>,
    pub sketch_source: String,
    pub hex_text: Option<String>,
    pub wokwi_diagram_text: Option<String>,
    pub initial_step: SimStepResponse,
    pub cad_interference: CadInterferenceReport,
}

#[derive(Serialize)]
pub struct CompileResult {
    pub ok: bool,
    pub hex: Option<String>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Serialize)]
pub struct SimExampleEntry {
    pub name: String,
    pub path: String,
    pub description: String,
}

fn resolve_rel(base_dir: &Path, rel_or_abs: &str) -> PathBuf {
    let p = PathBuf::from(rel_or_abs);
    if p.is_absolute() {
        p
    } else {
        base_dir.join(p)
    }
}

fn load_glb_or_forma_b64(path: &Path) -> Result<String, String> {
    if !path.exists() {
        return Err(format!("Khong tim thay tep 3D: {}", path.display()));
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = if ext == "forma" {
        let src = std::fs::read_to_string(path).map_err(|e| format!("Loi doc .forma: {e}"))?;
        let mut scene = Scene::new();
        eval_script(&mut scene, Dialect::Pipe, &src)?;
        scene
            .export_scene_glb_bytes(true)
            .map_err(|e| format!("Loi xuat GLB tu .forma: {e}"))?
    } else {
        std::fs::read(path).map_err(|e| format!("Loi doc GLB: {e}"))?
    };
    Ok(base64::engine::general_purpose::STANDARD.encode(&bytes))
}

fn find_arduino_cli() -> (PathBuf, Option<PathBuf>) {
    let candidates = [
        PathBuf::from(r"C:\FormaStudio\toolchains\arduino-cli\arduino-cli.exe"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(r"toolchains\arduino-cli\arduino-cli.exe")))
            .unwrap_or_default(),
    ];
    for c in candidates {
        if c.is_file() {
            let cfg = c.parent().map(|d| d.join("arduino-cli.yaml")).filter(|p| p.is_file());
            return (c, cfg);
        }
    }
    (PathBuf::from("arduino-cli"), None)
}

#[tauri::command]
pub fn sim_load_project(path: String, sim_state: State<'_, SimState>) -> Result<SimLoadedProject, String> {
    let proj_path = PathBuf::from(&path);
    let text = std::fs::read_to_string(&proj_path)
        .map_err(|e| format!("Loi doc du an .forma-sim.json ({path}): {e}"))?;
    let project: SimProject = serde_json::from_str(&text)
        .map_err(|e| format!("Loi phan tich JSON du an mo phong: {e}"))?;
    let base_dir = proj_path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();

    let model_path = resolve_rel(&base_dir, &project.model.path);
    let units_mm = project.model.units.eq_ignore_ascii_case("mm");
    let (parts, model_glb_base64) = load_glb_or_forma_parts_and_b64(&model_path, units_mm)?;

    let mut spawnable_meshes = HashMap::new();
    for sp in &project.spawnables {
        let intact_glb_b64 = sp
            .intact_mesh_path
            .as_ref()
            .and_then(|p| load_glb_or_forma_b64(&resolve_rel(&base_dir, p)).ok());
        let crushed_glb_b64 = sp
            .crushed_mesh_path
            .as_ref()
            .and_then(|p| load_glb_or_forma_b64(&resolve_rel(&base_dir, p)).ok());
        spawnable_meshes.insert(
            sp.id.clone(),
            SpawnableMeshBundle {
                intact_glb_b64,
                crushed_glb_b64,
            },
        );
    }

    let sketch_source = project
        .mcu
        .sketch_path
        .as_ref()
        .and_then(|p| std::fs::read_to_string(resolve_rel(&base_dir, p)).ok())
        .unwrap_or_default();

    let hex_text = project
        .mcu
        .hex_path
        .as_ref()
        .and_then(|p| std::fs::read_to_string(resolve_rel(&base_dir, p)).ok());

    let wokwi_diagram_text = project
        .mcu
        .wokwi_diagram
        .as_ref()
        .and_then(|p| std::fs::read_to_string(resolve_rel(&base_dir, p)).ok());

    let mut engine = SimEngine::new(project.clone());
    let initial_raw = engine.step(0.002, &PinBusOut::default());
    let init_poses = build_cad_poses(&engine);
    let cad_interference = audit_cad_overlaps_posed(&parts, &init_poses);
    let initial_step = SimStepResponse {
        step: initial_raw,
        cad_interference: cad_interference.clone(),
    };

    let session_id = format!("sim-{}", NEXT_SIM_ID.fetch_add(1, Ordering::Relaxed));
    let mut guard = sim_state
        .sessions
        .lock()
        .map_err(|_| "Sim state lock poisoned".to_owned())?;
    guard.insert(
        session_id.clone(),
        SimSession {
            engine,
            project_dir: base_dir,
            parts,
            last_overlap_check_s: 0.0,
            last_cad_interference: cad_interference.clone(),
        },
    );

    Ok(SimLoadedProject {
        session_id,
        project_path: path,
        project,
        model_glb_base64,
        spawnable_meshes,
        sketch_source,
        hex_text,
        wokwi_diagram_text,
        initial_step,
        cad_interference,
    })
}

#[tauri::command]
pub fn sim_compile_ino(source: String, board: Option<String>) -> Result<CompileResult, String> {
    let fqbn = board.unwrap_or_else(|| "arduino:avr:uno".to_owned());
    let (cli, cfg) = find_arduino_cli();

    let tmp_root = PathBuf::from(r"C:\FormaStudio\toolchains\arduino-cli\_build_cache");
    let sketch_dir = tmp_root.join("forma_sketch");
    let build_dir = tmp_root.join("out");
    std::fs::create_dir_all(&sketch_dir).map_err(|e| format!("Loi tao thu muc build: {e}"))?;
    std::fs::create_dir_all(&build_dir).map_err(|e| format!("Loi tao thu muc out: {e}"))?;
    let ino_path = sketch_dir.join("forma_sketch.ino");
    std::fs::write(&ino_path, source.as_bytes()).map_err(|e| format!("Loi ghi sketch: {e}"))?;

    let mut cmd = Command::new(&cli);
    if let Some(cfg_path) = cfg {
        cmd.arg("--config-file").arg(cfg_path);
    }
    cmd.arg("compile")
        .arg("--fqbn")
        .arg(&fqbn)
        .arg("--output-dir")
        .arg(&build_dir)
        .arg(&sketch_dir);

    let output = cmd
        .output()
        .map_err(|e| format!("Khong chay duoc arduino-cli ({}): {e}", cli.display()))?;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        return Ok(CompileResult {
            ok: false,
            hex: None,
            stdout,
            stderr,
        });
    }

    let hex_path = build_dir.join("forma_sketch.ino.hex");
    let hex = std::fs::read_to_string(&hex_path)
        .map_err(|e| format!("Bien dich xong nhung khong doc duoc .hex: {e}"))?;

    Ok(CompileResult {
        ok: true,
        hex: Some(hex),
        stdout,
        stderr,
    })
}

#[tauri::command]
pub fn sim_step(
    session_id: String,
    dt_s: f64,
    pin_out: PinBusOut,
    sim_state: State<'_, SimState>,
) -> Result<SimStepResponse, String> {
    let mut guard = sim_state
        .sessions
        .lock()
        .map_err(|_| "Sim state lock poisoned".to_owned())?;
    let sess = guard
        .get_mut(&session_id)
        .ok_or_else(|| "Phien mo phong khong ton tai".to_owned())?;
    let step = sess.engine.step(dt_s, &pin_out);
    if (sess.engine.sim_time_s - sess.last_overlap_check_s).abs() >= 0.05 {
        let poses = build_cad_poses(&sess.engine);
        sess.last_cad_interference = audit_cad_overlaps_posed(&sess.parts, &poses);
        sess.last_overlap_check_s = sess.engine.sim_time_s;
    }
    Ok(SimStepResponse {
        step,
        cad_interference: sess.last_cad_interference.clone(),
    })
}

#[tauri::command]
pub fn sim_interact(
    session_id: String,
    action: SimInteraction,
    sim_state: State<'_, SimState>,
) -> Result<SimStepResponse, String> {
    let mut guard = sim_state
        .sessions
        .lock()
        .map_err(|_| "Sim state lock poisoned".to_owned())?;
    let sess = guard
        .get_mut(&session_id)
        .ok_or_else(|| "Phien mo phong khong ton tai".to_owned())?;
    sess.engine.apply_interaction(action);
    let step = sess.engine.step(0.002, &PinBusOut::default());
    let poses = build_cad_poses(&sess.engine);
    sess.last_cad_interference = audit_cad_overlaps_posed(&sess.parts, &poses);
    sess.last_overlap_check_s = sess.engine.sim_time_s;
    Ok(SimStepResponse {
        step,
        cad_interference: sess.last_cad_interference.clone(),
    })
}

#[tauri::command]
pub fn sim_reset(
    session_id: String,
    sim_state: State<'_, SimState>,
) -> Result<SimStepResponse, String> {
    let mut guard = sim_state
        .sessions
        .lock()
        .map_err(|_| "Sim state lock poisoned".to_owned())?;
    let sess = guard
        .get_mut(&session_id)
        .ok_or_else(|| "Phien mo phong khong ton tai".to_owned())?;
    sess.engine.reset();
    let step = sess.engine.step(0.002, &PinBusOut::default());
    let poses = build_cad_poses(&sess.engine);
    sess.last_cad_interference = audit_cad_overlaps_posed(&sess.parts, &poses);
    sess.last_overlap_check_s = 0.0;
    Ok(SimStepResponse {
        step,
        cad_interference: sess.last_cad_interference.clone(),
    })
}

#[tauri::command]
pub fn sim_list_examples() -> Vec<SimExampleEntry> {
    let mut out = Vec::new();
    let root = PathBuf::from(r"C:\FormaStudio\examples");
    if let Ok(dirs) = std::fs::read_dir(&root) {
        for ent in dirs.flatten() {
            let p = ent.path();
            if p.is_dir() {
                if let Ok(files) = std::fs::read_dir(&p) {
                    for f in files.flatten() {
                        let fp = f.path();
                        if fp
                            .file_name()
                            .and_then(|s| s.to_str())
                            .is_some_and(|n| n.ends_with(".forma-sim.json"))
                        {
                            if let Ok(txt) = std::fs::read_to_string(&fp) {
                                if let Ok(proj) = serde_json::from_str::<SimProject>(&txt) {
                                    out.push(SimExampleEntry {
                                        name: proj.name,
                                        path: fp.display().to_string(),
                                        description: proj.description,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Headless CLI simulation runner (`forma-studio.exe --sim-test <proj.forma-sim.json> --scenario <name> --out-json <report.json>`).
pub fn run_headless_sim_test(args: &[String]) -> Result<(), String> {
    let mut proj_path = String::new();
    let mut scenario = String::from("default");
    let mut out_json = String::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sim-test" if i + 1 < args.len() => {
                proj_path = args[i + 1].clone();
                i += 2;
            }
            "--scenario" if i + 1 < args.len() => {
                scenario = args[i + 1].clone();
                i += 2;
            }
            "--out-json" if i + 1 < args.len() => {
                out_json = args[i + 1].clone();
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }

    if proj_path.is_empty() {
        return Err("Thieu duong dan du an cho --sim-test".to_owned());
    }

    let text = std::fs::read_to_string(&proj_path)
        .map_err(|e| format!("Loi doc {proj_path}: {e}"))?;
    let project: SimProject = serde_json::from_str(&text)
        .map_err(|e| format!("Loi parse .forma-sim.json: {e}"))?;
    let base_dir = Path::new(&proj_path)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let model_path = resolve_rel(&base_dir, &project.model.path);
    let units_mm = project.model.units.eq_ignore_ascii_case("mm");
    let (cad_parts, _) = load_glb_or_forma_parts_and_b64(&model_path, units_mm)?;

    let mut engine = SimEngine::new(project.clone());
    let mut pin_in = engine.step(0.01, &PinBusOut::default()).pin_in;
    let mut worst_overlap: CadInterferenceReport =
        audit_cad_overlaps_posed(&cad_parts, &build_cad_poses(&engine));
    let mut overlap_time_s: Option<f64> = if worst_overlap.passed { None } else { Some(0.0) };

    let mut peak_current_a = 0.0_f64;
    let mut peak_crush_n = 0.0_f64;
    let mut peak_rpm = 0.0_f64;
    let mut min_plate_z = f64::INFINITY;
    let mut max_plate_z = f64::NEG_INFINITY;
    let mut final_state = String::new();
    let mut passed = false;

    if project.mcu.builtin_firmware.as_deref() == Some("gear_bench") || scenario == "bench" {
        let mut mcu = GearBenchMcu::default();
        let mut reversals = 0_u32;
        let mut last_dir = mcu.dir_forward;
        let mut gear_ratio_measured = 0.0_f64;
        let expected_ratio = project
            .mechanics
            .gear_pairs
            .first()
            .map(|gp| gp.direction * (gp.z_driver as f64) / (gp.z_driven.max(1) as f64))
            .unwrap_or(-0.5);
        let pair_joints = project
            .mechanics
            .gear_pairs
            .first()
            .map(|gp| (gp.driver_joint.clone(), gp.driven_joint.clone()))
            .unwrap_or_else(|| ("j_pinion".to_owned(), "j_wheel".to_owned()));

        for step_idx in 0..800 {
            let mcu_out = mcu.step(engine.sim_time_s, &pin_in);
            let out = engine.step(0.02, &mcu_out);
            pin_in = out.pin_in;
            if mcu.dir_forward != last_dir {
                reversals += 1;
                last_dir = mcu.dir_forward;
            }
            peak_current_a = peak_current_a.max(out.telemetry.motor_current_a.abs());
            peak_rpm = peak_rpm.max(out.telemetry.motor_rpm.abs());
            min_plate_z = min_plate_z.min(out.telemetry.plate_z_mm);
            max_plate_z = max_plate_z.max(out.telemetry.plate_z_mm);
            if let (Some(&w1), Some(&w2)) = (
                out.mechanics.joint_vel.get(&pair_joints.0),
                out.mechanics.joint_vel.get(&pair_joints.1),
            ) {
                if w1.abs() > 0.05 {
                    gear_ratio_measured = w2 / w1;
                }
            }
            if step_idx % 10 == 0 && worst_overlap.passed {
                let rep = audit_cad_overlaps_posed(&cad_parts, &build_cad_poses(&engine));
                if !rep.passed {
                    worst_overlap = rep;
                    overlap_time_s = Some(engine.sim_time_s);
                }
            }
        }
        final_state = format!(
            "{} (reversals={}, ratio={:.3})",
            mcu.state_name(),
            reversals,
            gear_ratio_measured
        );
        passed = worst_overlap.passed
            && reversals >= 1
            && (gear_ratio_measured - expected_ratio).abs() < 0.01;
    } else {
        let mut mcu = CompactorFsmMcu::default();
        match scenario.as_str() {
            "intact" => {
                engine.apply_interaction(SimInteraction::SpawnCan {
                    spec_id: "can_intact".to_owned(),
                });
            }
            "door_open" => {
                engine.apply_interaction(SimInteraction::SpawnCan {
                    spec_id: "can_predented".to_owned(),
                });
            }
            _ => {
                engine.apply_interaction(SimInteraction::SpawnCan {
                    spec_id: "can_predented".to_owned(),
                });
            }
        }

        for step_idx in 0..1300 {
            if scenario == "door_open" && step_idx == 80 {
                engine.apply_interaction(SimInteraction::SetDoorOpen {
                    joint_id: "j_door".to_owned(),
                    open: true,
                    open_deg: 45.0,
                    closed_deg: 0.0,
                });
            }
            let mcu_out = mcu.step(engine.sim_time_s, &pin_in);
            let out = engine.step(0.02, &mcu_out);
            pin_in = out.pin_in;
            peak_current_a = peak_current_a.max(out.telemetry.motor_current_a.abs());
            peak_crush_n = peak_crush_n.max(out.telemetry.crush_force_n);
            peak_rpm = peak_rpm.max(out.telemetry.motor_rpm.abs());
            min_plate_z = min_plate_z.min(out.telemetry.plate_z_mm);
            max_plate_z = max_plate_z.max(out.telemetry.plate_z_mm);

            if scenario == "intact" && mcu.state == "SAFETY_ERROR" {
                passed = true;
                break;
            }
            if scenario == "door_open" && mcu.state == "DOOR_OPEN" {
                passed = true;
                break;
            }
            if (scenario == "predented" || scenario == "default")
                && mcu.crush_count >= 1
                && mcu.state == "IDLE"
            {
                passed = true;
                break;
            }
        }
        final_state = format!("{} (crushed={})", mcu.state_name(), mcu.crush_count);
    }

    let report = serde_json::json!({
        "status": if passed { "PASS" } else { "FAIL" },
        "project": project.name,
        "scenario": scenario,
        "sim_time_s": (engine.sim_time_s * 100.0).round() / 100.0,
        "final_state": final_state,
        "peak_current_a": (peak_current_a * 1000.0).round() / 1000.0,
        "peak_crush_force_n": (peak_crush_n * 10.0).round() / 10.0,
        "peak_rpm": (peak_rpm * 10.0).round() / 10.0,
        "min_plate_z_mm": (min_plate_z * 10.0).round() / 10.0,
        "max_plate_z_mm": (max_plate_z * 10.0).round() / 10.0,
        "dropped_cans": engine.physics.dropped_can_count,
        "ultrasonic_cm": pin_in.ultrasonic_cm,
        "cad_overlap_passed": worst_overlap.passed,
        "cad_overlap_time_s": overlap_time_s,
        "cad_overlaps": worst_overlap.violations,
    });
    let pretty = serde_json::to_string_pretty(&report).unwrap_or_default();
    if !out_json.is_empty() {
        std::fs::write(&out_json, pretty.as_bytes())
            .map_err(|e| format!("Loi ghi {out_json}: {e}"))?;
    } else {
        println!("{pretty}");
    }
    if passed {
        Ok(())
    } else {
        Err(format!("Sim scenario '{scenario}' did not pass: {pretty}"))
    }
}
