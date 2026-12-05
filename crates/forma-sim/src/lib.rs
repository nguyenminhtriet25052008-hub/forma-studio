//! `forma-sim` — Pure-Rust electro-mechanical, circuit (MNA), drivetrain (Motor/Gear/Leadscrew),
//! and 3D rigid-body/deformable physics co-simulation engine for Forma Studio.

pub mod drivetrain;
pub mod electrical;
pub mod physics3d;
pub mod schema;

use drivetrain::{MechanicsSnapshot, MechanicsSubsystem};
use electrical::{ElectricalSnapshot, ElectricalSubsystem};
use physics3d::{
    cad_axis_to_gltf, cad_mm_to_gltf, DynamicBodyPose, Physics3dWorld, UltrasonicRaySample,
};
use schema::{
    CircuitComponentSpec, JointSpec, PinBusIn, PinBusOut, SensorSpec, SimProject,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Per-node transform emitted in glTF Y-up metres so Three.js can animate any CAD part
/// around its exact CAD pivot without geometry drift.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodePose {
    pub node: String,
    pub joint_id: String,
    /// Delta translation in glTF Y-up metres.
    pub translation_gltf_m: [f32; 3],
    /// Pivot point in glTF Y-up metres.
    pub pivot_gltf_m: [f32; 3],
    /// Unit rotation axis in glTF Y-up space.
    pub axis_gltf: [f32; 3],
    /// Rotation angle in radians around `axis_gltf` passing through `pivot_gltf_m`.
    pub angle_rad: f32,
}

/// Compact scalar telemetry frame for real-time Oscilloscope plotting.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelemetrySample {
    pub time_s: f64,
    pub motor_current_a: f64,
    pub motor_voltage_v: f64,
    pub motor_rpm: f64,
    pub motor_torque_nm: f64,
    pub crush_force_n: f64,
    pub plate_z_mm: f64,
    pub ultrasonic_cm: f64,
    pub adc_a0: u16,
    pub l298n_loss_w: f64,
    pub solenoid_locked: bool,
    pub dropped_cans: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimStepOutput {
    pub sim_time_s: f64,
    pub pin_in: PinBusIn,
    pub node_poses: Vec<NodePose>,
    pub dynamic_bodies: Vec<DynamicBodyPose>,
    pub ultrasonic_rays: Vec<UltrasonicRaySample>,
    pub electrical: ElectricalSnapshot,
    pub mechanics: MechanicsSnapshot,
    pub telemetry: TelemetrySample,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SimInteraction {
    SpawnCan {
        spec_id: String,
    },
    SetDoorOpen {
        joint_id: String,
        open: bool,
        #[serde(default = "default_open_deg")]
        open_deg: f64,
        #[serde(default)]
        closed_deg: f64,
    },
    SetButton {
        id: String,
        pressed: bool,
    },
    SetLeadscrewEfficiency {
        leadscrew_id: String,
        efficiency: f64,
    },
    FillBin {
        spec_id: String,
        count: usize,
    },
    ClearBin,
    ClearChamber,
}

fn default_open_deg() -> f64 {
    45.0
}

pub struct SimEngine {
    pub project: SimProject,
    pub electrical: ElectricalSubsystem,
    pub mechanics: MechanicsSubsystem,
    pub physics: Physics3dWorld,
    pub sim_time_s: f64,
    pressed_buttons: HashMap<String, bool>,
    plate_origin_z_mm: f64,
}

impl SimEngine {
    pub fn new(project: SimProject) -> Self {
        let plate_origin_z_mm = project
            .physics3d
            .compactor_bin
            .as_ref()
            .and_then(|bin| {
                project.mechanics.joints.iter().find_map(|j| match j {
                    JointSpec::Prismatic { id, origin_mm, .. }
                        if id == &bin.pressing_plate_joint =>
                    {
                        Some(*origin_mm)
                    }
                    _ => None,
                })
            })
            .unwrap_or(550.0);

        let electrical = ElectricalSubsystem::new(project.circuit.clone());
        let mechanics = MechanicsSubsystem::new(project.mechanics.clone());
        let physics = Physics3dWorld::new(project.physics3d.clone());
        Self {
            project,
            electrical,
            mechanics,
            physics,
            sim_time_s: 0.0,
            pressed_buttons: HashMap::new(),
            plate_origin_z_mm,
        }
    }

    pub fn reset(&mut self) {
        self.electrical.reset();
        self.mechanics.reset();
        self.physics.reset();
        self.pressed_buttons.clear();
        self.sim_time_s = 0.0;
    }

    pub fn apply_interaction(&mut self, action: SimInteraction) {
        match action {
            SimInteraction::SpawnCan { spec_id } => {
                if let Some(spec) = self
                    .project
                    .spawnables
                    .iter()
                    .find(|s| s.id == spec_id)
                    .cloned()
                {
                    self.physics.spawn_can(&spec);
                }
            }
            SimInteraction::SetDoorOpen {
                joint_id,
                open,
                open_deg,
                closed_deg,
            } => {
                self.mechanics
                    .set_joint_deg(&joint_id, if open { open_deg } else { closed_deg });
            }
            SimInteraction::SetButton { id, pressed } => {
                self.pressed_buttons.insert(id, pressed);
            }
            SimInteraction::SetLeadscrewEfficiency {
                leadscrew_id,
                efficiency,
            } => {
                self.mechanics
                    .leadscrew_eff_override
                    .insert(leadscrew_id, efficiency.clamp(0.05, 0.98));
            }
            SimInteraction::FillBin { spec_id, count } => {
                if let Some(spec) = self
                    .project
                    .spawnables
                    .iter()
                    .find(|s| s.id == spec_id)
                    .cloned()
                {
                    self.physics.fill_bin_with_cans(&spec, count);
                }
            }
            SimInteraction::ClearBin => {
                self.physics.clear_bin();
            }
            SimInteraction::ClearChamber => {
                self.physics.clear_chamber();
            }
        }
    }

    /// Advance the coupled electrical + mechanical + 3D physics world by `dt_s`.
    pub fn step(&mut self, dt_s: f64, mcu_out: &PinBusOut) -> SimStepOutput {
        let clamped_dt = dt_s.clamp(1e-5, 0.1);
        let substeps = ((clamped_dt / 0.002).ceil() as usize).clamp(1, 50);
        let sub_dt = clamped_dt / (substeps as f64);

        for _ in 0..substeps {
            let motor_currents = self.mechanics.motor_currents();
            let motor_cmds =
                self.electrical
                    .evaluate_actuators(sub_dt, mcu_out, &motor_currents);

            let (axial_resist, hinge_torque) = self.physics.step(
                sub_dt,
                &self.mechanics.snapshot.joint_pos,
                &self.mechanics.snapshot.joint_vel,
                self.plate_origin_z_mm,
            );

            self.mechanics.step(
                sub_dt,
                &motor_cmds,
                &self.electrical.snapshot.solenoid_locked,
                &axial_resist,
                &hinge_torque,
            );

            let updated_currents = self.mechanics.motor_currents();
            self.electrical.evaluate_current_sensors(&updated_currents);
            self.sim_time_s += sub_dt;
        }

        let pin_in = self.build_pin_bus_in();
        let node_poses = self.build_node_poses();
        let dynamic_bodies = self.physics.dynamic_body_poses();
        let ultrasonic_rays: Vec<UltrasonicRaySample> =
            self.physics.last_ultrasonic.values().cloned().collect();
        let telemetry = self.build_telemetry(&pin_in);

        SimStepOutput {
            sim_time_s: self.sim_time_s,
            pin_in,
            node_poses,
            dynamic_bodies,
            ultrasonic_rays,
            electrical: self.electrical.snapshot.clone(),
            mechanics: self.mechanics.snapshot.clone(),
            telemetry,
        }
    }

    fn build_pin_bus_in(&mut self) -> PinBusIn {
        let (mut digital, ultrasonic_cm) = self.physics.evaluate_sensors(&self.project.sensors);

        for s in &self.project.sensors {
            match s {
                SensorSpec::Endstop {
                    pin,
                    joint_id,
                    compare,
                    threshold,
                    active_low,
                    ..
                } => {
                    let val = self
                        .mechanics
                        .joints
                        .get(joint_id)
                        .map(|j| j.pos)
                        .unwrap_or(0.0);
                    let triggered = if compare == "<=" {
                        val <= *threshold
                    } else {
                        val >= *threshold
                    };
                    let pin_high = if *active_low { !triggered } else { triggered };
                    digital.insert(pin.clone(), pin_high);
                }
                SensorSpec::DoorSwitch {
                    pin,
                    joint_id,
                    open_threshold_deg,
                    open_is_high,
                    ..
                } => {
                    let deg = self
                        .mechanics
                        .joints
                        .get(joint_id)
                        .map(|j| j.pos.to_degrees().abs())
                        .unwrap_or(0.0);
                    let is_open = deg >= *open_threshold_deg;
                    let pin_high = if *open_is_high { is_open } else { !is_open };
                    digital.insert(pin.clone(), pin_high);
                }
                SensorSpec::PushButton {
                    id,
                    pin,
                    active_low,
                    ..
                } => {
                    let pressed = self.pressed_buttons.get(id).copied().unwrap_or(false);
                    let pin_high = if *active_low { !pressed } else { pressed };
                    digital.insert(pin.clone(), pin_high);
                }
                SensorSpec::IrBeam { .. } | SensorSpec::UltrasonicCone { .. } => {}
            }
        }

        PinBusIn {
            digital,
            analog_v: self.electrical.snapshot.adc_volts.clone(),
            adc_10bit: self.electrical.snapshot.adc_10bit.clone(),
            ultrasonic_cm,
        }
    }

    fn build_node_poses(&self) -> Vec<NodePose> {
        let mut out = Vec::new();
        for j in &self.project.mechanics.joints {
            match j {
                JointSpec::Revolute {
                    id,
                    node,
                    pivot_mm,
                    axis,
                    ..
                } => {
                    let angle = self.mechanics.joints.get(id).map(|r| r.pos).unwrap_or(0.0);
                    out.push(NodePose {
                        node: node.clone(),
                        joint_id: id.clone(),
                        translation_gltf_m: [0.0, 0.0, 0.0],
                        pivot_gltf_m: cad_mm_to_gltf(*pivot_mm),
                        axis_gltf: cad_axis_to_gltf(*axis),
                        angle_rad: angle as f32,
                    });
                }
                JointSpec::Prismatic { id, node, axis, .. } => {
                    let disp_mm = self.mechanics.joints.get(id).map(|r| r.pos).unwrap_or(0.0);
                    let delta_mm = [axis[0] * disp_mm, axis[1] * disp_mm, axis[2] * disp_mm];
                    out.push(NodePose {
                        node: node.clone(),
                        joint_id: id.clone(),
                        translation_gltf_m: cad_mm_to_gltf(delta_mm),
                        pivot_gltf_m: [0.0, 0.0, 0.0],
                        axis_gltf: [0.0, 1.0, 0.0],
                        angle_rad: 0.0,
                    });
                }
                JointSpec::SpringHinge {
                    id,
                    node,
                    pivot_mm,
                    axis,
                    ..
                } => {
                    let angle = self.mechanics.joints.get(id).map(|r| r.pos).unwrap_or(0.0);
                    out.push(NodePose {
                        node: node.clone(),
                        joint_id: id.clone(),
                        translation_gltf_m: [0.0, 0.0, 0.0],
                        pivot_gltf_m: cad_mm_to_gltf(*pivot_mm),
                        axis_gltf: cad_axis_to_gltf(*axis),
                        angle_rad: angle as f32,
                    });
                }
            }
        }

        // Also animate solenoid lock pin if bound to a 3D node
        for comp in &self.project.circuit.components {
            if let CircuitComponentSpec::Solenoid {
                id,
                node_3d: Some(node),
                stroke_mm,
                ..
            } = comp
            {
                let prog = self
                    .electrical
                    .snapshot
                    .solenoid_progress
                    .get(id)
                    .copied()
                    .unwrap_or(0.0);
                let delta_mm = [
                    stroke_mm[0] * prog,
                    stroke_mm[1] * prog,
                    stroke_mm[2] * prog,
                ];
                out.push(NodePose {
                    node: node.clone(),
                    joint_id: id.clone(),
                    translation_gltf_m: cad_mm_to_gltf(delta_mm),
                    pivot_gltf_m: [0.0, 0.0, 0.0],
                    axis_gltf: [0.0, 1.0, 0.0],
                    angle_rad: 0.0,
                });
            }
        }
        out
    }

    fn build_telemetry(&self, pin_in: &PinBusIn) -> TelemetrySample {
        let first_motor = self.project.mechanics.motors.first().map(|m| m.id.as_str());
        let (motor_current_a, motor_voltage_v, motor_rpm, motor_torque_nm) =
            if let Some(mid) = first_motor {
                (
                    self.mechanics
                        .snapshot
                        .motor_current_a
                        .get(mid)
                        .copied()
                        .unwrap_or(0.0),
                    self.mechanics
                        .snapshot
                        .motor_voltage_v
                        .get(mid)
                        .copied()
                        .unwrap_or(0.0),
                    self.mechanics
                        .snapshot
                        .motor_rpm
                        .get(mid)
                        .copied()
                        .unwrap_or(0.0),
                    self.mechanics
                        .snapshot
                        .motor_torque_nm
                        .get(mid)
                        .copied()
                        .unwrap_or(0.0),
                )
            } else {
                (0.0, 0.0, 0.0, 0.0)
            };

        let plate_z_mm = self
            .project
            .physics3d
            .compactor_bin
            .as_ref()
            .and_then(|bin| {
                self.mechanics
                    .joints
                    .get(&bin.pressing_plate_joint)
                    .map(|j| self.plate_origin_z_mm + j.pos)
            })
            .or_else(|| {
                self.project.mechanics.joints.iter().find_map(|j| match j {
                    JointSpec::Prismatic { id, origin_mm, .. } => {
                        self.mechanics.joints.get(id).map(|rt| origin_mm + rt.pos)
                    }
                    _ => None,
                })
            })
            .unwrap_or(0.0);

        let ultrasonic_cm = pin_in.ultrasonic_cm.values().next().copied().unwrap_or(0.0);
        let adc_a0 = pin_in.adc_10bit.get("A0").copied().unwrap_or(0);
        let l298n_loss_w = self
            .electrical
            .snapshot
            .driver_power_loss_w
            .values()
            .copied()
            .sum();
        let solenoid_locked = self
            .electrical
            .snapshot
            .solenoid_locked
            .values()
            .next()
            .copied()
            .unwrap_or(false);

        TelemetrySample {
            time_s: self.sim_time_s,
            motor_current_a,
            motor_voltage_v,
            motor_rpm,
            motor_torque_nm,
            crush_force_n: self.physics.last_crush_force_n,
            plate_z_mm,
            ultrasonic_cm,
            adc_a0,
            l298n_loss_w,
            solenoid_locked,
            dropped_cans: self.physics.dropped_can_count,
        }
    }
}

/// Built-in deterministic MCU controllers for fast pure-Rust headless verification
/// (`cargo test` and `--sim-test`), mirroring the real Arduino firmware logic.
pub mod builtin_mcu {
    use crate::schema::{PinBusIn, PinBusOut};

    pub trait BuiltinMcu {
        fn step(&mut self, sim_time_s: f64, input: &PinBusIn) -> PinBusOut;
        fn state_name(&self) -> &'static str;
    }

    /// Mirrors `NOP_BAI_EE1001_L01_Nhom06/Wokwi_MoPhong/sketch.ino` (8-state FSM).
    pub struct CompactorFsmMcu {
        pub state: &'static str,
        state_enter_s: f64,
        overcurrent_start_s: Option<f64>,
        pub crush_count: u32,
        adc_buf: [u16; 5],
        adc_idx: usize,
    }

    impl Default for CompactorFsmMcu {
        fn default() -> Self {
            Self {
                state: "IDLE",
                state_enter_s: 0.0,
                overcurrent_start_s: None,
                crush_count: 0,
                adc_buf: [0; 5],
                adc_idx: 0,
            }
        }
    }

    impl BuiltinMcu for CompactorFsmMcu {
        fn state_name(&self) -> &'static str {
            self.state
        }

        fn step(&mut self, t: f64, input: &PinBusIn) -> PinBusOut {
            let mut out = PinBusOut::default();
            let prox_detected = !input.digital.get("D2").copied().unwrap_or(true);
            let top_hit = !input.digital.get("D3").copied().unwrap_or(true);
            let bot_hit = !input.digital.get("D4").copied().unwrap_or(true);
            let reset_pressed = !input.digital.get("D10").copied().unwrap_or(true);
            let door_open = input.digital.get("A1").copied().unwrap_or(false);
            let adc = input.adc_10bit.get("A0").copied().unwrap_or(0);
            let dist_cm = input.ultrasonic_cm.values().next().copied().unwrap_or(35.0);

            self.adc_buf[self.adc_idx] = adc;
            self.adc_idx = (self.adc_idx + 1) % 5;
            let avg_adc: u32 = self.adc_buf.iter().map(|&v| v as u32).sum::<u32>() / 5;

            if door_open && self.state != "DOOR_OPEN" {
                self.state = "DOOR_OPEN";
                self.state_enter_s = t;
                self.overcurrent_start_s = None;
            }

            match self.state {
                "DOOR_OPEN" => {
                    out.digital.insert("D5".to_owned(), true);
                    out.digital.insert("D7".to_owned(), true);
                    out.pwm_duty.insert("D6".to_owned(), 1.0);
                    out.digital.insert("A2".to_owned(), false);
                    out.digital.insert("D12".to_owned(), true);
                    out.lcd_lines = ["CUA NAP DANG MO!".to_owned(), "NGAT DONG CO!".to_owned()];
                    if !door_open {
                        self.state = "IDLE";
                        self.state_enter_s = t;
                    }
                }
                "IDLE" => {
                    out.digital.insert("D11".to_owned(), true);
                    out.digital.insert("A2".to_owned(), false);
                    out.lcd_lines = [
                        format!("SAN SANG  L:{:<3}", self.crush_count),
                        format!("Khoang trong {:>2.0}cm", dist_cm),
                    ];
                    if dist_cm < 10.0 {
                        self.state = "FULL_ALERT";
                        self.state_enter_s = t;
                    } else if prox_detected {
                        self.state = "DETECTED";
                        self.state_enter_s = t;
                    }
                }
                "DETECTED" => {
                    out.digital.insert("D12".to_owned(), true);
                    out.lcd_lines = ["PHAT HIEN LON!".to_owned(), "CHUAN BI EP...".to_owned()];
                    if t - self.state_enter_s >= 1.0 {
                        self.state = "CRUSHING";
                        self.state_enter_s = t;
                        self.overcurrent_start_s = None;
                    }
                }
                "CRUSHING" => {
                    out.digital.insert("A2".to_owned(), true); // Solenoid unlock
                    out.digital.insert("D12".to_owned(), true);
                    let elapsed = t - self.state_enter_s;
                    if elapsed >= 0.08 {
                        let duty = (0.35 + ((elapsed - 0.08) / 0.12).clamp(0.0, 1.0) * 0.65).min(1.0);
                        out.digital.insert("D5".to_owned(), true);
                        out.digital.insert("D7".to_owned(), false);
                        out.pwm_duty.insert("D6".to_owned(), duty);
                    }
                    out.lcd_lines = ["DANG NEN LON...".to_owned(), format!("ADC A0: {:>4}", avg_adc)];

                    if avg_adc >= 368 {
                        let start = *self.overcurrent_start_s.get_or_insert(t);
                        if t - start >= 0.20 {
                            self.state = "SAFETY_ERROR";
                            self.state_enter_s = t;
                        }
                    } else {
                        self.overcurrent_start_s = None;
                    }

                    if self.state == "CRUSHING" && bot_hit {
                        self.state = "RETRACTING";
                        self.state_enter_s = t;
                        self.overcurrent_start_s = None;
                    } else if self.state == "CRUSHING" && elapsed >= 15.0 {
                        self.state = "SAFETY_ERROR";
                        self.state_enter_s = t;
                    }
                }
                "RETRACTING" => {
                    out.digital.insert("A2".to_owned(), true);
                    out.digital.insert("D12".to_owned(), true);
                    let elapsed = t - self.state_enter_s;
                    if elapsed >= 0.08 {
                        out.digital.insert("D5".to_owned(), false);
                        out.digital.insert("D7".to_owned(), true);
                        out.pwm_duty.insert("D6".to_owned(), 1.0);
                    }
                    out.lcd_lines = ["DANG RUT BAN EP".to_owned(), "VUI LONG CHO...".to_owned()];
                    if top_hit {
                        self.crush_count += 1;
                        self.state = "IDLE";
                        self.state_enter_s = t;
                    } else if elapsed >= 15.0 {
                        self.state = "SAFETY_ERROR";
                        self.state_enter_s = t;
                    }
                }
                "FULL_ALERT" => {
                    out.digital.insert("D12".to_owned(), true);
                    out.buzzer_hz = 1200.0;
                    out.lcd_lines = ["THUNG RAC DAY!".to_owned(), "HAY DON RAC!".to_owned()];
                    if dist_cm >= 25.0 {
                        self.state = "IDLE";
                        self.state_enter_s = t;
                    }
                }
                "SAFETY_ERROR" => {
                    // Active brake + lock solenoid
                    out.digital.insert("D5".to_owned(), true);
                    out.digital.insert("D7".to_owned(), true);
                    out.pwm_duty.insert("D6".to_owned(), 1.0);
                    out.digital.insert("A2".to_owned(), false);
                    out.digital.insert("D12".to_owned(), true);
                    out.buzzer_hz = 2000.0;
                    out.lcd_lines = ["LOI QUA DONG/KET".to_owned(), "NHAN RESET D10".to_owned()];
                    if reset_pressed {
                        self.state = "RETRACTING";
                        self.state_enter_s = t;
                        self.overcurrent_start_s = None;
                    }
                }
                _ => {}
            }

            out
        }
    }

    /// Reversing controller for Benchmark 1 (`bench_gear_leadscrew`).
    pub struct GearBenchMcu {
        pub dir_forward: bool,
    }

    impl Default for GearBenchMcu {
        fn default() -> Self {
            Self { dir_forward: true }
        }
    }

    impl BuiltinMcu for GearBenchMcu {
        fn state_name(&self) -> &'static str {
            if self.dir_forward { "FORWARD" } else { "REVERSE" }
        }

        fn step(&mut self, _t: f64, input: &PinBusIn) -> PinBusOut {
            let mut out = PinBusOut::default();
            let lim_max = !input.digital.get("D3").copied().unwrap_or(true);
            let lim_min = !input.digital.get("D4").copied().unwrap_or(true);
            if self.dir_forward && lim_max {
                self.dir_forward = false;
            } else if !self.dir_forward && lim_min {
                self.dir_forward = true;
            }
            out.digital.insert("D5".to_owned(), self.dir_forward);
            out.digital.insert("D7".to_owned(), !self.dir_forward);
            out.pwm_duty.insert("D6".to_owned(), 1.0);
            out.digital.insert("D11".to_owned(), self.dir_forward);
            out.digital.insert("D12".to_owned(), !self.dir_forward);
            out.lcd_lines = [
                if self.dir_forward { "BENCH: FWD >>>".to_owned() } else { "BENCH: <<< REV".to_owned() },
                format!("ADC A0: {}", input.adc_10bit.get("A0").copied().unwrap_or(0)),
            ];
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::builtin_mcu::{BuiltinMcu, CompactorFsmMcu};
    use super::electrical::MnaNetwork;
    use super::schema::*;
    use super::*;

    fn sample_compactor_project() -> SimProject {
        SimProject {
            schema: 1,
            name: "Thung nen lon 40L Test".to_owned(),
            description: "EE1001 Nhom 06 verification".to_owned(),
            model: ModelConfig {
                path: "thung_nen_lon_full.glb".to_owned(),
                units: "mm".to_owned(),
            },
            mcu: McuConfig {
                family: "avr_atmega328p".to_owned(),
                board: "arduino:avr:uno".to_owned(),
                clock_hz: 16_000_000,
                sketch_path: None,
                hex_path: None,
                wokwi_diagram: None,
                builtin_firmware: Some("compactor_fsm".to_owned()),
            },
            circuit: CircuitConfig {
                power_rails: vec![PowerRailSpec {
                    id: "V12".to_owned(),
                    voltage: 12.0,
                    max_current_a: 5.0,
                    r_internal_ohm: 0.04,
                }],
                components: vec![
                    CircuitComponentSpec::L298n {
                        id: "l298n".to_owned(),
                        rail: "V12".to_owned(),
                        pin_in1: "D5".to_owned(),
                        pin_in2: "D7".to_owned(),
                        pin_ena: "D6".to_owned(),
                        motor_id: "motor_555".to_owned(),
                        v_drop_base: 1.8,
                        v_drop_per_amp: 0.34,
                    },
                    CircuitComponentSpec::Solenoid {
                        id: "solenoid_lock".to_owned(),
                        rail: "V12".to_owned(),
                        pin_ctrl: "A2".to_owned(),
                        rated_current_a: 0.5,
                        unlock_time_ms: 60.0,
                        node_3d: Some("part10_solenoid_lock".to_owned()),
                        stroke_mm: [6.0, 0.0, 0.0],
                    },
                    CircuitComponentSpec::ShuntOpAmp {
                        id: "shunt_a0".to_owned(),
                        source_motor_id: "motor_555".to_owned(),
                        pin_adc: "A0".to_owned(),
                        r_shunt_ohm: 0.1,
                        gain: 10.0,
                        v_ref: 5.0,
                    },
                ],
                mna_resistors: vec![],
            },
            mechanics: MechanicsConfig {
                joints: vec![
                    JointSpec::Revolute {
                        id: "j_screw".to_owned(),
                        node: "part06_leadscrew_t8x8".to_owned(),
                        pivot_mm: [-50.0, 0.0, 560.0],
                        axis: [0.0, 0.0, 1.0],
                        min_deg: None,
                        max_deg: None,
                        initial_deg: 0.0,
                    },
                    JointSpec::Prismatic {
                        id: "j_plate".to_owned(),
                        node: "part05_pressing_plate".to_owned(),
                        axis: [0.0, 0.0, 1.0],
                        origin_mm: 550.0,
                        min_mm: -80.0,
                        max_mm: 0.0,
                        initial_mm: 0.0,
                    },
                    JointSpec::SpringHinge {
                        id: "j_trapdoor".to_owned(),
                        node: "part04_trapdoor_assembly".to_owned(),
                        pivot_mm: [-50.0, 42.0, 435.0],
                        axis: [1.0, 0.0, 0.0],
                        rest_deg: 0.0,
                        max_open_deg: -75.0,
                        stiffness_nm_per_rad: 0.35,
                        damping_nms_per_rad: 0.04,
                        inertia_kgm2: 0.002,
                    },
                    JointSpec::Revolute {
                        id: "j_door".to_owned(),
                        node: "part11_rocker_intake".to_owned(),
                        pivot_mm: [-50.0, -165.0, 535.0],
                        axis: [1.0, 0.0, 0.0],
                        min_deg: Some(0.0),
                        max_deg: Some(75.0),
                        initial_deg: 0.0,
                    },
                ],
                motors: vec![DcMotorSpec {
                    id: "motor_555".to_owned(),
                    drive_joint: "j_screw".to_owned(),
                    v_nom: 12.0,
                    r_a_ohm: 3.1,
                    l_a_h: 0.006,
                    k_t_nm_per_a: 1.02,
                    k_e_v_per_rads: 1.38,
                    inertia_kgm2: 0.004,
                    damping_nms: 0.008,
                    coulomb_friction_nm: 0.12,
                    direction_sign: 1.0,
                }],
                gear_pairs: vec![],
                leadscrews: vec![LeadscrewSpec {
                    id: "ls_t8x8".to_owned(),
                    rot_joint: "j_screw".to_owned(),
                    linear_joint: "j_plate".to_owned(),
                    lead_mm: 8.0,
                    pitch_dia_mm: 7.0,
                    friction_mu: 0.18,
                    efficiency_override: Some(0.45),
                    direction_sign: -1.0, // Positive rotation moves plate downward (-Z)
                    lock_solenoid_id: Some("solenoid_lock".to_owned()),
                }],
            },
            sensors: vec![
                SensorSpec::Endstop {
                    id: "top_limit".to_owned(),
                    pin: "D3".to_owned(),
                    joint_id: "j_plate".to_owned(),
                    compare: ">=".to_owned(),
                    threshold: -0.5,
                    active_low: true,
                },
                SensorSpec::Endstop {
                    id: "bot_limit".to_owned(),
                    pin: "D4".to_owned(),
                    joint_id: "j_plate".to_owned(),
                    compare: "<=".to_owned(),
                    threshold: -79.5,
                    active_low: true,
                },
                SensorSpec::DoorSwitch {
                    id: "door_sw".to_owned(),
                    pin: "A1".to_owned(),
                    joint_id: "j_door".to_owned(),
                    open_threshold_deg: 10.0,
                    open_is_high: true,
                },
                SensorSpec::IrBeam {
                    id: "ir_throat".to_owned(),
                    pin: "D2".to_owned(),
                    zone_min_mm: [-95.0, -45.0, 440.0],
                    zone_max_mm: [-5.0, 45.0, 560.0],
                    active_low: true,
                },
                SensorSpec::UltrasonicCone {
                    id: "hcsr04".to_owned(),
                    pin_trig: "D9".to_owned(),
                    pin_echo: "D13".to_owned(),
                    origin_mm: [69.0, 0.0, 400.0],
                    direction: [-0.173648, 0.0, -0.984808], // tilted 10 deg toward -X
                    cone_angle_deg: 15.0,
                    max_range_cm: 400.0,
                    min_range_cm: 2.0,
                },
            ],
            physics3d: Physics3dConfig {
                gravity_z: -9.81,
                compactor_bin: Some(CompactorBinPhysicsSpec {
                    chamber_center_xy_mm: [-50.0, 0.0],
                    chamber_radius_mm: 42.0,
                    chamber_z_min_mm: 435.0,
                    chamber_z_max_mm: 565.0,
                    bin_inner_min_mm: [-150.0, -166.5, 0.0],
                    bin_inner_max_mm: [150.0, 166.5, 400.0],
                    pressing_plate_joint: "j_plate".to_owned(),
                    plate_radius_mm: 39.0,
                    plate_bottom_offset_mm: 0.0,
                    trapdoor_joint: Some("j_trapdoor".to_owned()),
                    trapdoor_z_mm: 435.0,
                    trapdoor_release_z_mm: 472.0,
                }),
            },
            spawnables: vec![
                SpawnableSpec {
                    id: "can_predented".to_owned(),
                    label: "Lon 330ml bóp mồi (<=450N)".to_owned(),
                    kind: "can".to_owned(),
                    diameter_mm: 66.0,
                    height_mm: 115.0,
                    crushed_diameter_mm: 72.0,
                    crushed_height_mm: 35.0,
                    mass_kg: 0.015,
                    peak_force_n: 420.0,
                    crush_plateau_n: 200.0,
                    spawn_pos_mm: [-50.0, 0.0, 500.0],
                    intact_mesh_path: None,
                    crushed_mesh_path: None,
                },
                SpawnableSpec {
                    id: "can_intact".to_owned(),
                    label: "Lon 330ml nguyên vẹn (ALF 1100N)".to_owned(),
                    kind: "can".to_owned(),
                    diameter_mm: 66.0,
                    height_mm: 115.0,
                    crushed_diameter_mm: 72.0,
                    crushed_height_mm: 35.0,
                    mass_kg: 0.015,
                    peak_force_n: 1100.0,
                    crush_plateau_n: 260.0,
                    spawn_pos_mm: [-50.0, 0.0, 500.0],
                    intact_mesh_path: None,
                    crushed_mesh_path: None,
                },
            ],
            ui_panels: vec![],
        }
    }

    #[test]
    fn test_mna_voltage_divider() {
        let mut net = MnaNetwork::new();
        net.add_voltage_source("VIN", "GND", 12.0);
        net.add_resistor("VIN", "VMID", 1000.0);
        net.add_resistor("VMID", "GND", 3000.0);
        let v = net.solve().expect("MNA solve");
        let vmid = v["VMID"];
        assert!((vmid - 9.0).abs() < 1e-6, "Expected 9.0V, got {vmid}");
    }

    #[test]
    fn test_gear_pair_ratio_and_direction() {
        let proj = SimProject {
            schema: 1,
            name: "Gear Test".to_owned(),
            description: String::new(),
            model: ModelConfig {
                path: "bench.glb".to_owned(),
                units: "mm".to_owned(),
            },
            mcu: McuConfig {
                family: "script".to_owned(),
                board: "uno".to_owned(),
                clock_hz: 16_000_000,
                sketch_path: None,
                hex_path: None,
                wokwi_diagram: None,
                builtin_firmware: None,
            },
            circuit: CircuitConfig {
                power_rails: vec![PowerRailSpec {
                    id: "V12".to_owned(),
                    voltage: 12.0,
                    max_current_a: 5.0,
                    r_internal_ohm: 0.01,
                }],
                components: vec![CircuitComponentSpec::MosfetBridge {
                    id: "drv".to_owned(),
                    rail: "V12".to_owned(),
                    pin_in1: "D5".to_owned(),
                    pin_in2: "D7".to_owned(),
                    pin_ena: "D6".to_owned(),
                    motor_id: "m1".to_owned(),
                    r_ds_on_ohm: 0.05,
                }],
                mna_resistors: vec![],
            },
            mechanics: MechanicsConfig {
                joints: vec![
                    JointSpec::Revolute {
                        id: "j_pinion".to_owned(),
                        node: "pinion".to_owned(),
                        pivot_mm: [0.0, 0.0, 0.0],
                        axis: [0.0, 0.0, 1.0],
                        min_deg: None,
                        max_deg: None,
                        initial_deg: 0.0,
                    },
                    JointSpec::Revolute {
                        id: "j_wheel".to_owned(),
                        node: "wheel".to_owned(),
                        pivot_mm: [36.0, 0.0, 0.0],
                        axis: [0.0, 0.0, 1.0],
                        min_deg: None,
                        max_deg: None,
                        initial_deg: 0.0,
                    },
                ],
                motors: vec![DcMotorSpec {
                    id: "m1".to_owned(),
                    drive_joint: "j_pinion".to_owned(),
                    v_nom: 12.0,
                    r_a_ohm: 2.0,
                    l_a_h: 0.004,
                    k_t_nm_per_a: 0.5,
                    k_e_v_per_rads: 0.5,
                    inertia_kgm2: 0.002,
                    damping_nms: 0.002,
                    coulomb_friction_nm: 0.02,
                    direction_sign: 1.0,
                }],
                gear_pairs: vec![GearPairSpec {
                    id: "gp1".to_owned(),
                    driver_joint: "j_pinion".to_owned(),
                    driven_joint: "j_wheel".to_owned(),
                    z_driver: 12,
                    z_driven: 24,
                    efficiency: 0.95,
                    direction: -1.0,
                }],
                leadscrews: vec![],
            },
            sensors: vec![],
            physics3d: Physics3dConfig::default(),
            spawnables: vec![],
            ui_panels: vec![],
        };

        let mut eng = SimEngine::new(proj);
        let mut pins = PinBusOut::default();
        pins.digital.insert("D5".to_owned(), true);
        pins.pwm_duty.insert("D6".to_owned(), 1.0);
        for _ in 0..50 {
            eng.step(0.02, &pins);
        }
        let w1 = eng.mechanics.snapshot.joint_vel["j_pinion"];
        let w2 = eng.mechanics.snapshot.joint_vel["j_wheel"];
        assert!(w1 > 5.0, "Pinion should spin forward: {w1}");
        assert!(
            ((w2 / w1) - (-0.5)).abs() < 1e-6,
            "24T driven by 12T must rotate at -0.5x speed, got {}",
            w2 / w1
        );
    }

    #[test]
    fn test_leadscrew_t8x8_properties() {
        let proj = sample_compactor_project();
        let eng = SimEngine::new(proj);
        let (lam_deg, _phi_deg, eff, self_locking) =
            eng.mechanics.leadscrew_properties(&eng.project.mechanics.leadscrews[0]);
        assert!((lam_deg - 19.99).abs() < 0.1, "T8x8 lead angle ~20 deg, got {lam_deg}");
        assert!(!self_locking, "T8x8 is NOT self-locking (requires Solenoid)");
        assert!((eff - 0.45).abs() < 1e-6);
    }

    #[test]
    fn test_compactor_predented_can_full_cycle() {
        let mut eng = SimEngine::new(sample_compactor_project());
        let mut mcu = CompactorFsmMcu::default();
        let mut pin_in = eng.step(0.01, &PinBusOut::default()).pin_in;

        // Spawn pre-dented can (<= 450N peak, 200N plateau)
        eng.apply_interaction(SimInteraction::SpawnCan {
            spec_id: "can_predented".to_owned(),
        });

        let mut saw_crushing = false;
        let mut saw_retracting = false;
        let mut max_crush_force = 0.0_f64;

        // Run up to 25 seconds of simulated time
        for _ in 0..1250 {
            let mcu_out = mcu.step(eng.sim_time_s, &pin_in);
            let out = eng.step(0.02, &mcu_out);
            pin_in = out.pin_in;
            if mcu.state == "CRUSHING" {
                saw_crushing = true;
            }
            if mcu.state == "RETRACTING" {
                saw_retracting = true;
            }
            max_crush_force = max_crush_force.max(out.telemetry.crush_force_n);
            if mcu.crush_count >= 1 && mcu.state == "IDLE" {
                break;
            }
        }

        assert!(saw_crushing, "Must enter CRUSHING state");
        assert!(saw_retracting, "Must reach bottom endstop and RETRACT");
        assert_eq!(mcu.crush_count, 1, "Must complete 1 full crush cycle");
        assert_eq!(mcu.state, "IDLE", "Must return cleanly to IDLE");
        assert!(
            max_crush_force >= 180.0 && max_crush_force <= 460.0,
            "Pre-dented crush force should be in [180, 460] N, got {max_crush_force}"
        );
        assert_eq!(
            eng.physics.dropped_can_count, 1,
            "Crushed can must drop through trapdoor into lower 40L bin"
        );
    }

    #[test]
    fn test_compactor_intact_can_triggers_overcurrent_safety_error() {
        let mut eng = SimEngine::new(sample_compactor_project());
        let mut mcu = CompactorFsmMcu::default();
        let mut pin_in = eng.step(0.01, &PinBusOut::default()).pin_in;

        // Spawn intact can (ALF = 1100 N > 519.9 N motor max force -> must stall & trip A0 >= 368!)
        eng.apply_interaction(SimInteraction::SpawnCan {
            spec_id: "can_intact".to_owned(),
        });

        let mut peak_current = 0.0_f64;
        let mut peak_adc = 0_u16;

        for _ in 0..400 {
            let mcu_out = mcu.step(eng.sim_time_s, &pin_in);
            let out = eng.step(0.02, &mcu_out);
            pin_in = out.pin_in;
            peak_current = peak_current.max(out.telemetry.motor_current_a.abs());
            peak_adc = peak_adc.max(out.telemetry.adc_a0);
            if mcu.state == "SAFETY_ERROR" {
                break;
            }
        }

        assert_eq!(
            mcu.state, "SAFETY_ERROR",
            "Intact can (1100N ALF) MUST stall motor and trigger SAFETY_ERROR (peak I={peak_current:.2}A, ADC={peak_adc})"
        );
        assert!(
            peak_current >= 1.8 && peak_adc >= 368,
            "Expected overcurrent >= 1.8A (ADC >= 368), got {peak_current:.2}A (ADC={peak_adc})"
        );
    }

    #[test]
    fn test_compactor_door_interlock_halts_immediately() {
        let mut eng = SimEngine::new(sample_compactor_project());
        let mut mcu = CompactorFsmMcu::default();
        let mut pin_in = eng.step(0.01, &PinBusOut::default()).pin_in;

        eng.apply_interaction(SimInteraction::SpawnCan {
            spec_id: "can_predented".to_owned(),
        });

        // Advance until CRUSHING starts (~1.3s)
        for _ in 0..80 {
            let mcu_out = mcu.step(eng.sim_time_s, &pin_in);
            pin_in = eng.step(0.02, &mcu_out).pin_in;
        }
        assert_eq!(mcu.state, "CRUSHING");

        // User opens intake door mid-crush
        eng.apply_interaction(SimInteraction::SetDoorOpen {
            joint_id: "j_door".to_owned(),
            open: true,
            open_deg: 45.0,
            closed_deg: 0.0,
        });
        let out = eng.step(0.02, &mcu.step(eng.sim_time_s, &pin_in));
        let mcu_out = mcu.step(eng.sim_time_s, &out.pin_in);
        let out2 = eng.step(0.05, &mcu_out);

        assert_eq!(mcu.state, "DOOR_OPEN");
        assert!(out2.telemetry.solenoid_locked || !mcu_out.digital.get("A2").copied().unwrap_or(false));
    }
}
