//! Schema definitions for `.forma-sim.json` mechatronics co-simulation projects.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Top-level `.forma-sim.json` project bundle connecting CAD 3D geometry,
/// mechanical joints/drivetrains, electrical circuits, sensors, and MCU firmware.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimProject {
    #[serde(default = "default_schema_version")]
    pub schema: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub model: ModelConfig,
    pub mcu: McuConfig,
    #[serde(default)]
    pub circuit: CircuitConfig,
    #[serde(default)]
    pub mechanics: MechanicsConfig,
    #[serde(default)]
    pub sensors: Vec<SensorSpec>,
    #[serde(default)]
    pub physics3d: Physics3dConfig,
    #[serde(default)]
    pub spawnables: Vec<SpawnableSpec>,
    #[serde(default)]
    pub ui_panels: Vec<UiPanelBinding>,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    /// Path to `.glb` or `.forma` file (relative to project file or absolute).
    pub path: String,
    /// Unit of CAD coordinates in this project file ("mm" or "m").
    #[serde(default = "default_units")]
    pub units: String,
}

fn default_units() -> String {
    "mm".to_owned()
}

/// Extensible microcontroller configuration.
/// Phase 1 ships with `avr_atmega328p` (Arduino Uno/Nano via `avr8js` + `arduino-cli`),
/// plus `script_fsm` for fast headless tests; the PinBus contract supports future
/// `esp32`, `stm32`, and `hil_serial` adapters without changing `forma-sim`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McuConfig {
    #[serde(default = "default_mcu_family")]
    pub family: String,
    #[serde(default = "default_board")]
    pub board: String,
    #[serde(default = "default_clock_hz")]
    pub clock_hz: u32,
    /// Optional `.ino` source file path.
    #[serde(default)]
    pub sketch_path: Option<String>,
    /// Optional precompiled Intel `.hex` file path.
    #[serde(default)]
    pub hex_path: Option<String>,
    /// Optional Wokwi `diagram.json` path for metadata/pin import.
    #[serde(default)]
    pub wokwi_diagram: Option<String>,
    /// Optional built-in deterministic firmware profile for headless tests without avr8js.
    #[serde(default)]
    pub builtin_firmware: Option<String>,
}

fn default_mcu_family() -> String {
    "avr_atmega328p".to_owned()
}
fn default_board() -> String {
    "arduino:avr:uno".to_owned()
}
fn default_clock_hz() -> u32 {
    16_000_000
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CircuitConfig {
    #[serde(default)]
    pub power_rails: Vec<PowerRailSpec>,
    #[serde(default)]
    pub components: Vec<CircuitComponentSpec>,
    #[serde(default)]
    pub mna_resistors: Vec<MnaResistorSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerRailSpec {
    pub id: String,
    pub voltage: f64,
    #[serde(default = "default_max_current")]
    pub max_current_a: f64,
    #[serde(default = "default_r_internal")]
    pub r_internal_ohm: f64,
}

fn default_max_current() -> f64 {
    5.0
}
fn default_r_internal() -> f64 {
    0.05
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MnaResistorSpec {
    pub id: String,
    pub node_a: String,
    pub node_b: String,
    pub resistance_ohm: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CircuitComponentSpec {
    L298n {
        id: String,
        rail: String,
        pin_in1: String,
        pin_in2: String,
        pin_ena: String,
        motor_id: String,
        #[serde(default = "default_l298n_vdrop_base")]
        v_drop_base: f64,
        #[serde(default = "default_l298n_vdrop_slope")]
        v_drop_per_amp: f64,
    },
    MosfetBridge {
        id: String,
        rail: String,
        pin_in1: String,
        pin_in2: String,
        pin_ena: String,
        motor_id: String,
        #[serde(default = "default_rds_on")]
        r_ds_on_ohm: f64,
    },
    Solenoid {
        id: String,
        rail: String,
        pin_ctrl: String,
        #[serde(default = "default_solenoid_current")]
        rated_current_a: f64,
        #[serde(default = "default_solenoid_delay_ms")]
        unlock_time_ms: f64,
        #[serde(default)]
        node_3d: Option<String>,
        #[serde(default)]
        stroke_mm: [f64; 3],
    },
    ShuntOpAmp {
        id: String,
        source_motor_id: String,
        pin_adc: String,
        #[serde(default = "default_shunt_ohm")]
        r_shunt_ohm: f64,
        #[serde(default = "default_opamp_gain")]
        gain: f64,
        #[serde(default = "default_vref")]
        v_ref: f64,
    },
    Led {
        id: String,
        pin: String,
        color: String,
        #[serde(default)]
        label: String,
        #[serde(default)]
        node_3d: Option<String>,
    },
    Buzzer {
        id: String,
        pin: String,
    },
    Lcd1602I2c {
        id: String,
        #[serde(default = "default_i2c_addr")]
        address: u8,
        #[serde(default)]
        node_3d: Option<String>,
    },
}

fn default_l298n_vdrop_base() -> f64 {
    1.8
}
fn default_l298n_vdrop_slope() -> f64 {
    0.35
}
fn default_rds_on() -> f64 {
    0.08
}
fn default_solenoid_current() -> f64 {
    0.50
}
fn default_solenoid_delay_ms() -> f64 {
    65.0
}
fn default_shunt_ohm() -> f64 {
    0.1
}
fn default_opamp_gain() -> f64 {
    10.0
}
fn default_vref() -> f64 {
    5.0
}
fn default_i2c_addr() -> u8 {
    0x27
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MechanicsConfig {
    #[serde(default)]
    pub joints: Vec<JointSpec>,
    #[serde(default)]
    pub motors: Vec<DcMotorSpec>,
    #[serde(default)]
    pub gear_pairs: Vec<GearPairSpec>,
    #[serde(default)]
    pub leadscrews: Vec<LeadscrewSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JointSpec {
    Revolute {
        id: String,
        node: String,
        /// Pivot point in CAD coordinates (mm, Z-up).
        pivot_mm: [f64; 3],
        /// Unit rotation axis in CAD coordinates (Z-up).
        axis: [f64; 3],
        #[serde(default)]
        min_deg: Option<f64>,
        #[serde(default)]
        max_deg: Option<f64>,
        #[serde(default)]
        initial_deg: f64,
    },
    Prismatic {
        id: String,
        node: String,
        /// Unit translation axis in CAD coordinates (Z-up).
        axis: [f64; 3],
        /// Nominal reference CAD coordinate along axis (mm) corresponding to position = 0.
        #[serde(default)]
        origin_mm: f64,
        /// Travel range relative to `origin_mm` in mm.
        min_mm: f64,
        max_mm: f64,
        #[serde(default)]
        initial_mm: f64,
    },
    SpringHinge {
        id: String,
        node: String,
        pivot_mm: [f64; 3],
        axis: [f64; 3],
        rest_deg: f64,
        max_open_deg: f64,
        #[serde(default = "default_spring_stiffness")]
        stiffness_nm_per_rad: f64,
        #[serde(default = "default_spring_damping")]
        damping_nms_per_rad: f64,
        #[serde(default = "default_hinge_inertia")]
        inertia_kgm2: f64,
    },
}

fn default_spring_stiffness() -> f64 {
    0.35
}
fn default_spring_damping() -> f64 {
    0.04
}
fn default_hinge_inertia() -> f64 {
    0.002
}

/// Physical DC motor + optional integrated gearbox model.
/// All electrical/mechanical parameters are expressed at the motor output shaft
/// (after internal gearbox if `gearbox_ratio > 1` is baked into `k_t`/`k_e`,
/// or raw armature + explicit `gearbox_ratio` & `gearbox_eff`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DcMotorSpec {
    pub id: String,
    pub drive_joint: String,
    pub v_nom: f64,
    /// Armature resistance in Ohms.
    pub r_a_ohm: f64,
    /// Armature inductance in Henrys.
    #[serde(default = "default_l_a")]
    pub l_a_h: f64,
    /// Torque constant at the output shaft (N·m / A).
    pub k_t_nm_per_a: f64,
    /// Back-EMF constant at the output shaft (V / (rad/s)).
    pub k_e_v_per_rads: f64,
    /// Equivalent rotor + gearbox inertia reflected to output shaft (kg·m²).
    #[serde(default = "default_inertia")]
    pub inertia_kgm2: f64,
    /// Viscous damping at output shaft (N·m / (rad/s)).
    #[serde(default = "default_damping")]
    pub damping_nms: f64,
    /// Coulomb no-load friction torque at output shaft (N·m).
    #[serde(default = "default_coulomb")]
    pub coulomb_friction_nm: f64,
    /// Sign multiplier (+1 or -1) for shaft direction vs positive voltage.
    #[serde(default = "default_sign")]
    pub direction_sign: f64,
}

fn default_l_a() -> f64 {
    0.005
}
fn default_inertia() -> f64 {
    0.004
}
fn default_damping() -> f64 {
    0.008
}
fn default_coulomb() -> f64 {
    0.12
}
fn default_sign() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GearPairSpec {
    pub id: String,
    pub driver_joint: String,
    pub driven_joint: String,
    pub z_driver: u32,
    pub z_driven: u32,
    #[serde(default = "default_gear_eff")]
    pub efficiency: f64,
    /// External gears reverse rotation (`-1.0`); internal/belt keep direction (`+1.0`).
    #[serde(default = "default_gear_dir")]
    pub direction: f64,
}

fn default_gear_eff() -> f64 {
    0.95
}
fn default_gear_dir() -> f64 {
    -1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeadscrewSpec {
    pub id: String,
    pub rot_joint: String,
    pub linear_joint: String,
    /// Axial travel per revolution in mm (e.g. T8x8 -> 8.0 mm/rev).
    pub lead_mm: f64,
    /// Pitch diameter d2 in mm (e.g. T8x8 -> 7.0 mm).
    pub pitch_dia_mm: f64,
    /// Thread coefficient of friction (e.g. steel/bronze 0.15..0.25).
    #[serde(default = "default_screw_mu")]
    pub friction_mu: f64,
    /// Optional direct efficiency override (e.g. 0.45 lubricated or 0.35 dry).
    #[serde(default)]
    pub efficiency_override: Option<f64>,
    /// Sign mapping positive rotation to +axis or -axis translation (`+1.0` or `-1.0`).
    #[serde(default = "default_sign")]
    pub direction_sign: f64,
    /// Optional Solenoid component id that mechanically locks the leadscrew when de-energized.
    #[serde(default)]
    pub lock_solenoid_id: Option<String>,
}

fn default_screw_mu() -> f64 {
    0.18
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SensorSpec {
    Endstop {
        id: String,
        pin: String,
        joint_id: String,
        /// Trigger when joint position (mm or deg) is `<=` or `>=` threshold.
        compare: String,
        threshold: f64,
        #[serde(default = "default_true")]
        active_low: bool,
    },
    DoorSwitch {
        id: String,
        pin: String,
        joint_id: String,
        open_threshold_deg: f64,
        /// If true, open door outputs HIGH (matches `sketch.ino`: LOW = Closed, HIGH = Open).
        #[serde(default = "default_true")]
        open_is_high: bool,
    },
    IrBeam {
        id: String,
        pin: String,
        /// AABB trigger zone in CAD mm (Z-up) for object detection.
        zone_min_mm: [f64; 3],
        zone_max_mm: [f64; 3],
        #[serde(default = "default_true")]
        active_low: bool,
    },
    UltrasonicCone {
        id: String,
        pin_trig: String,
        pin_echo: String,
        /// Sensor origin in CAD mm (Z-up).
        origin_mm: [f64; 3],
        /// Unit aim vector in CAD coordinates (Z-up).
        direction: [f64; 3],
        /// Total cone angle in degrees (HC-SR04 = 15 deg).
        #[serde(default = "default_cone_deg")]
        cone_angle_deg: f64,
        #[serde(default = "default_ultra_max_cm")]
        max_range_cm: f64,
        #[serde(default = "default_ultra_min_cm")]
        min_range_cm: f64,
    },
    PushButton {
        id: String,
        pin: String,
        #[serde(default = "default_true")]
        active_low: bool,
        #[serde(default)]
        label: String,
    },
}

fn default_true() -> bool {
    true
}
fn default_cone_deg() -> f64 {
    15.0
}
fn default_ultra_max_cm() -> f64 {
    400.0
}
fn default_ultra_min_cm() -> f64 {
    2.0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Physics3dConfig {
    #[serde(default = "default_gravity")]
    pub gravity_z: f64,
    /// Optional chamber + bin geometry parameters for accurate 3D rigid body colliders.
    #[serde(default)]
    pub compactor_bin: Option<CompactorBinPhysicsSpec>,
}

fn default_gravity() -> f64 {
    -9.81
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactorBinPhysicsSpec {
    pub chamber_center_xy_mm: [f64; 2],
    pub chamber_radius_mm: f64,
    pub chamber_z_min_mm: f64,
    pub chamber_z_max_mm: f64,
    pub bin_inner_min_mm: [f64; 3],
    pub bin_inner_max_mm: [f64; 3],
    pub pressing_plate_joint: String,
    pub plate_radius_mm: f64,
    pub plate_bottom_offset_mm: f64,
    pub trapdoor_joint: Option<String>,
    pub trapdoor_z_mm: f64,
    pub trapdoor_release_z_mm: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnableSpec {
    pub id: String,
    pub label: String,
    pub kind: String,
    /// Initial diameter and height in mm (e.g. 66 x 115 mm).
    pub diameter_mm: f64,
    pub height_mm: f64,
    /// Crushed target diameter and height in mm (e.g. 72 x 35 mm).
    pub crushed_diameter_mm: f64,
    pub crushed_height_mm: f64,
    pub mass_kg: f64,
    /// Peak axial initiation/buckling force in N (Intact ALF = 1100 N, Pre-dented = 420 N).
    pub peak_force_n: f64,
    /// Steady plastic folding crush force in N after buckling (Pre-dented = 200 N).
    pub crush_plateau_n: f64,
    /// Spawn position in CAD mm (Z-up).
    pub spawn_pos_mm: [f64; 3],
    /// Optional 3D mesh paths for intact & crushed visuals.
    #[serde(default)]
    pub intact_mesh_path: Option<String>,
    #[serde(default)]
    pub crushed_mesh_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiPanelBinding {
    pub id: String,
    pub node: String,
    pub kind: String,
}

/// Bidirectional pin state sent FROM MCU -> SimEngine each step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PinBusOut {
    #[serde(default)]
    pub digital: HashMap<String, bool>,
    #[serde(default)]
    pub pwm_duty: HashMap<String, f64>,
    #[serde(default)]
    pub pwm_freq_hz: HashMap<String, f64>,
    #[serde(default)]
    pub buzzer_hz: f64,
    #[serde(default)]
    pub lcd_lines: [String; 2],
}

/// Bidirectional pin state sent FROM SimEngine -> MCU each step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PinBusIn {
    pub digital: HashMap<String, bool>,
    pub analog_v: HashMap<String, f64>,
    pub adc_10bit: HashMap<String, u16>,
    pub ultrasonic_cm: HashMap<String, f64>,
}
