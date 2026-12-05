//! Electro-mechanical drivetrain solver: DC Motors (ODE), Gear Trains, Leadscrews/Threads,
//! and Spring Hinges.

use crate::electrical::{MotorBridgeMode, MotorDriveCommand};
use crate::schema::{DcMotorSpec, JointSpec, LeadscrewSpec, MechanicsConfig};
use std::collections::HashMap;
use std::f64::consts::PI;

#[derive(Debug, Clone)]
pub struct JointRuntime {
    pub id: String,
    pub node: String,
    /// Angle in radians (for Revolute / SpringHinge) or displacement in mm (for Prismatic).
    pub pos: f64,
    /// Velocity in rad/s (for Revolute / SpringHinge) or mm/s (for Prismatic).
    pub vel: f64,
    /// External torque (N·m) or axial force (N) currently acting on this joint.
    pub load: f64,
}

#[derive(Debug, Clone)]
pub struct MotorRuntime {
    pub spec: DcMotorSpec,
    /// Armature current Ia (Amperes).
    pub current_a: f64,
    /// Output shaft angular velocity omega (rad/s).
    pub omega_rads: f64,
    /// Output shaft torque (N·m).
    pub torque_nm: f64,
    /// Applied armature voltage (V).
    pub v_applied: f64,
    /// Effective stall / blocked flag.
    pub stalled: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LeadscrewMetrics {
    pub id: String,
    pub lead_angle_deg: f64,
    pub friction_angle_deg: f64,
    pub efficiency: f64,
    pub self_locking: bool,
    pub axial_force_n: f64,
    pub linear_vel_mms: f64,
    pub locked_by_solenoid: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct MechanicsSnapshot {
    pub joint_pos: HashMap<String, f64>,
    pub joint_vel: HashMap<String, f64>,
    pub motor_current_a: HashMap<String, f64>,
    pub motor_rpm: HashMap<String, f64>,
    pub motor_torque_nm: HashMap<String, f64>,
    pub motor_voltage_v: HashMap<String, f64>,
    pub motor_stalled: HashMap<String, bool>,
    pub leadscrews: HashMap<String, LeadscrewMetrics>,
}

pub struct MechanicsSubsystem {
    pub config: MechanicsConfig,
    pub joints: HashMap<String, JointRuntime>,
    pub motors: HashMap<String, MotorRuntime>,
    /// Live runtime override for leadscrew efficiency (e.g. test dry 0.35 vs lubricated 0.45).
    pub leadscrew_eff_override: HashMap<String, f64>,
    pub snapshot: MechanicsSnapshot,
}

impl MechanicsSubsystem {
    pub fn new(config: MechanicsConfig) -> Self {
        let mut joints = HashMap::new();
        for j in &config.joints {
            match j {
                JointSpec::Revolute {
                    id,
                    node,
                    initial_deg,
                    ..
                } => {
                    joints.insert(
                        id.clone(),
                        JointRuntime {
                            id: id.clone(),
                            node: node.clone(),
                            pos: initial_deg.to_radians(),
                            vel: 0.0,
                            load: 0.0,
                        },
                    );
                }
                JointSpec::Prismatic {
                    id,
                    node,
                    initial_mm,
                    ..
                } => {
                    joints.insert(
                        id.clone(),
                        JointRuntime {
                            id: id.clone(),
                            node: node.clone(),
                            pos: *initial_mm,
                            vel: 0.0,
                            load: 0.0,
                        },
                    );
                }
                JointSpec::SpringHinge {
                    id,
                    node,
                    rest_deg,
                    ..
                } => {
                    joints.insert(
                        id.clone(),
                        JointRuntime {
                            id: id.clone(),
                            node: node.clone(),
                            pos: rest_deg.to_radians(),
                            vel: 0.0,
                            load: 0.0,
                        },
                    );
                }
            }
        }

        let mut motors = HashMap::new();
        for m in &config.motors {
            motors.insert(
                m.id.clone(),
                MotorRuntime {
                    spec: m.clone(),
                    current_a: 0.0,
                    omega_rads: 0.0,
                    torque_nm: 0.0,
                    v_applied: 0.0,
                    stalled: false,
                },
            );
        }

        let mut s = Self {
            config,
            joints,
            motors,
            leadscrew_eff_override: HashMap::new(),
            snapshot: MechanicsSnapshot::default(),
        };
        s.refresh_snapshot(&HashMap::new());
        s
    }

    pub fn reset(&mut self) {
        for j in &self.config.joints {
            match j {
                JointSpec::Revolute {
                    id, initial_deg, ..
                } => {
                    if let Some(rt) = self.joints.get_mut(id) {
                        rt.pos = initial_deg.to_radians();
                        rt.vel = 0.0;
                        rt.load = 0.0;
                    }
                }
                JointSpec::Prismatic { id, initial_mm, .. } => {
                    if let Some(rt) = self.joints.get_mut(id) {
                        rt.pos = *initial_mm;
                        rt.vel = 0.0;
                        rt.load = 0.0;
                    }
                }
                JointSpec::SpringHinge { id, rest_deg, .. } => {
                    if let Some(rt) = self.joints.get_mut(id) {
                        rt.pos = rest_deg.to_radians();
                        rt.vel = 0.0;
                        rt.load = 0.0;
                    }
                }
            }
        }
        for m in self.motors.values_mut() {
            m.current_a = 0.0;
            m.omega_rads = 0.0;
            m.torque_nm = 0.0;
            m.v_applied = 0.0;
            m.stalled = false;
        }
        self.refresh_snapshot(&HashMap::new());
    }

    /// Compute geometric & tribological properties of a leadscrew.
    pub fn leadscrew_properties(&self, ls: &LeadscrewSpec) -> (f64, f64, f64, bool) {
        let lam_rad = (ls.lead_mm / (PI * ls.pitch_dia_mm.max(1e-3))).atan();
        let phi_rad = ls.friction_mu.max(1e-4).atan();
        let self_locking = lam_rad < phi_rad;
        let theoretical_eff = (lam_rad.tan() / (lam_rad + phi_rad).tan()).clamp(0.05, 0.98);
        let eff = self
            .leadscrew_eff_override
            .get(&ls.id)
            .copied()
            .or(ls.efficiency_override)
            .unwrap_or(theoretical_eff)
            .clamp(0.05, 0.98);
        (lam_rad.to_degrees(), phi_rad.to_degrees(), eff, self_locking)
    }

    /// Set a revolute/spring-hinge joint angle directly (e.g. user opens/closes intake door).
    pub fn set_joint_deg(&mut self, joint_id: &str, deg: f64) {
        if let Some(rt) = self.joints.get_mut(joint_id) {
            rt.pos = deg.to_radians();
            rt.vel = 0.0;
        }
    }

    /// Advance mechanical drivetrain by `dt_s` given electrical motor commands, solenoid lock
    /// states, and external axial forces on prismatic joints (e.g. from can crushing) + external
    /// torques on hinges (e.g. from trapdoor weight/push).
    ///
    /// `axial_resist_n`: map `prismatic_joint_id -> (force_magnitude_n, opposes_dir_sign, is_rigid_barrier)`
    /// where `opposes_dir_sign` is `+1.0` if opposing positive motion, `-1.0` if opposing negative motion.
    pub fn step(
        &mut self,
        dt_s: f64,
        motor_cmds: &HashMap<String, MotorDriveCommand>,
        solenoid_locked: &HashMap<String, bool>,
        axial_resist_n: &HashMap<String, (f64, f64, bool)>,
        hinge_ext_torque_nm: &HashMap<String, f64>,
    ) {
        let mut ls_metrics: HashMap<String, LeadscrewMetrics> = HashMap::new();

        // 1. Pre-compute reflected load torque & barrier constraints on each motor shaft.
        // Supports direct Motor -> Leadscrew AND Motor -> GearPair(s) -> Leadscrew.
        let mut joint_reflected_load_nm: HashMap<String, f64> = HashMap::new();
        let mut joint_blocked_dir: HashMap<String, (bool, bool)> = HashMap::new(); // (block_pos_w, block_neg_w)

        // Check leadscrews first
        for ls in &self.config.leadscrews {
            let (lam_deg, phi_deg, eff, self_locking) = self.leadscrew_properties(ls);
            let locked = ls
                .lock_solenoid_id
                .as_ref()
                .and_then(|sid| solenoid_locked.get(sid).copied())
                .unwrap_or(false);

            let lead_m = ls.lead_mm * 0.001;
            let (f_resist, opp_dir, is_barrier) = axial_resist_n
                .get(&ls.linear_joint)
                .copied()
                .unwrap_or((0.0, 0.0, false));

            // Check prismatic travel limits
            let (at_min, at_max) = self.prismatic_limit_flags(&ls.linear_joint);
            let mut block_pos_w = locked;
            let mut block_neg_w = locked;
            if at_max {
                if ls.direction_sign > 0.0 {
                    block_pos_w = true;
                } else {
                    block_neg_w = true;
                }
            }
            if at_min {
                if ls.direction_sign > 0.0 {
                    block_neg_w = true;
                } else {
                    block_pos_w = true;
                }
            }

            // Convert axial resisting force to shaft torque magnitude: T = F * L / (2 * pi * eta)
            let tau_resist = (f_resist.abs() * lead_m) / (2.0 * PI * eff);
            if is_barrier {
                // Rigid barrier blocks shaft rotation in the pushing direction unless motor torque exceeds tau_resist
                let push_w_sign = opp_dir * ls.direction_sign;
                if push_w_sign > 0.0 {
                    // Track needed stall torque via reflected load
                    *joint_reflected_load_nm.entry(ls.rot_joint.clone()).or_insert(0.0) += tau_resist;
                } else if push_w_sign < 0.0 {
                    *joint_reflected_load_nm.entry(ls.rot_joint.clone()).or_insert(0.0) += tau_resist;
                }
            } else {
                *joint_reflected_load_nm.entry(ls.rot_joint.clone()).or_insert(0.0) += tau_resist;
            }

            let entry = joint_blocked_dir
                .entry(ls.rot_joint.clone())
                .or_insert((false, false));
            entry.0 |= block_pos_w;
            entry.1 |= block_neg_w;

            ls_metrics.insert(
                ls.id.clone(),
                LeadscrewMetrics {
                    id: ls.id.clone(),
                    lead_angle_deg: lam_deg,
                    friction_angle_deg: phi_deg,
                    efficiency: eff,
                    self_locking,
                    axial_force_n: f_resist,
                    linear_vel_mms: 0.0,
                    locked_by_solenoid: locked,
                },
            );
        }

        // Reflect loads & block flags backward through gear pairs (reverse order supports multi-stage chains)
        for gp in self.config.gear_pairs.iter().rev() {
            let ratio = (gp.z_driven as f64) / (gp.z_driver.max(1) as f64);
            let eff = gp.efficiency.clamp(0.1, 1.0);
            if let Some(&t_driven) = joint_reflected_load_nm.get(&gp.driven_joint) {
                let t_driver = t_driven / (ratio * eff);
                *joint_reflected_load_nm.entry(gp.driver_joint.clone()).or_insert(0.0) += t_driver;
            }
            if let Some(&(bp, bn)) = joint_blocked_dir.get(&gp.driven_joint) {
                let e = joint_blocked_dir
                    .entry(gp.driver_joint.clone())
                    .or_insert((false, false));
                if gp.direction >= 0.0 {
                    e.0 |= bp;
                    e.1 |= bn;
                } else {
                    e.0 |= bn;
                    e.1 |= bp;
                }
            }
        }

        // 2. Integrate each DC Motor electro-mechanical ODE using small internal substeps
        let substeps = 4;
        let sub_dt = dt_s / (substeps as f64);

        for (motor_id, motor) in self.motors.iter_mut() {
            let cmd = motor_cmds.get(motor_id).cloned().unwrap_or(MotorDriveCommand {
                mode: MotorBridgeMode::Coast,
                v_applied: 0.0,
                duty: 0.0,
                v_drop: 0.0,
            });
            let v_in = cmd.v_applied * motor.spec.direction_sign;
            motor.v_applied = cmd.v_applied;

            let load_mag = joint_reflected_load_nm
                .get(&motor.spec.drive_joint)
                .copied()
                .unwrap_or(0.0);
            let (block_pos, block_neg) = joint_blocked_dir
                .get(&motor.spec.drive_joint)
                .copied()
                .unwrap_or((false, false));

            let ra = motor.spec.r_a_ohm.max(0.05);
            let la = motor.spec.l_a_h.max(1e-4);
            let kt = motor.spec.k_t_nm_per_a;
            let ke = motor.spec.k_e_v_per_rads;
            let j = motor.spec.inertia_kgm2.max(1e-5);
            let b = motor.spec.damping_nms;
            let tc = motor.spec.coulomb_friction_nm;

            let mut stalled_flag = false;

            for _ in 0..substeps {
                // Electrical equation
                match cmd.mode {
                    MotorBridgeMode::Coast => {
                        motor.current_a = 0.0;
                    }
                    MotorBridgeMode::ActiveBrake => {
                        // Shorted armature terminals: Va = 0, strong opposing braking current
                        let di = (-motor.current_a * ra - ke * motor.omega_rads) / la;
                        motor.current_a = (motor.current_a + di * sub_dt)
                            .clamp(-motor.spec.v_nom / ra, motor.spec.v_nom / ra);
                    }
                    MotorBridgeMode::Forward | MotorBridgeMode::Reverse => {
                        // Semi-implicit Euler on L_a dI/dt + R_a I = V_a - K_e w (unconditionally stable!)
                        let denom = la + ra * sub_dt;
                        motor.current_a =
                            (la * motor.current_a + sub_dt * (v_in - ke * motor.omega_rads)) / denom;
                    }
                }

                let t_elec = kt * motor.current_a;
                motor.torque_nm = t_elec;

                // Mechanical resistance (Coulomb + external reflected load opposes motion / impending motion)
                let total_resist = tc + load_mag;

                let is_blocked = (block_pos && (motor.omega_rads > 0.0 || t_elec > 0.0))
                    || (block_neg && (motor.omega_rads < 0.0 || t_elec < 0.0));

                if is_blocked {
                    motor.omega_rads = 0.0;
                    if t_elec.abs() > tc {
                        stalled_flag = true;
                    }
                } else if motor.omega_rads.abs() < 1e-3 && t_elec.abs() <= total_resist {
                    // Static friction / unyielding load holds rotor at zero speed (true physical stall!)
                    motor.omega_rads = 0.0;
                    if load_mag > 1e-3 && t_elec.abs() > tc {
                        stalled_flag = true;
                    }
                } else {
                    let dir = if motor.omega_rads.abs() >= 1e-3 {
                        motor.omega_rads.signum()
                    } else {
                        t_elec.signum()
                    };
                    let t_net = t_elec - dir * total_resist - b * motor.omega_rads;
                    let next_w = motor.omega_rads + (t_net / j) * sub_dt;
                    // Prevent friction overshoot across zero when coasting/braking
                    if motor.omega_rads != 0.0
                        && next_w.signum() != motor.omega_rads.signum()
                        && t_elec.abs() <= total_resist
                    {
                        motor.omega_rads = 0.0;
                    } else {
                        motor.omega_rads = next_w;
                    }
                }
            }

            motor.stalled = stalled_flag;

            // Update the motor's driven joint
            if let Some(jrt) = self.joints.get_mut(&motor.spec.drive_joint) {
                jrt.vel = motor.omega_rads;
                jrt.pos += motor.omega_rads * dt_s;
                jrt.load = load_mag;
            }
        }

        // 3. Forward-propagate GearPairs
        for gp in &self.config.gear_pairs {
            let ratio = (gp.z_driven as f64) / (gp.z_driver.max(1) as f64);
            let driver_vel = self
                .joints
                .get(&gp.driver_joint)
                .map(|j| j.vel)
                .unwrap_or(0.0);
            let driven_vel = gp.direction * driver_vel / ratio;
            if let Some(jrt) = self.joints.get_mut(&gp.driven_joint) {
                jrt.vel = driven_vel;
                jrt.pos += driven_vel * dt_s;
            }
        }

        // 4. Forward-propagate Leadscrews (rotation -> linear prismatic travel)
        for ls in &self.config.leadscrews {
            let (_, _, eff, _) = self.leadscrew_properties(ls);
            let rot_vel = self.joints.get(&ls.rot_joint).map(|j| j.vel).unwrap_or(0.0);
            let lin_vel_mms = ls.direction_sign * (rot_vel / (2.0 * PI)) * ls.lead_mm;

            let (min_mm, max_mm) = self.prismatic_bounds(&ls.linear_joint);
            if let Some(jrt) = self.joints.get_mut(&ls.linear_joint) {
                let next_pos = (jrt.pos + lin_vel_mms * dt_s).clamp(min_mm, max_mm);
                jrt.vel = if (next_pos - jrt.pos).abs() < 1e-9 && lin_vel_mms.abs() > 1e-6 {
                    0.0
                } else {
                    lin_vel_mms
                };
                jrt.pos = next_pos;
            }

            // Compute instantaneous axial output force from driving motor/gear torque
            let rot_torque = self
                .find_torque_at_joint(&ls.rot_joint)
                .abs();
            let lead_m = ls.lead_mm * 0.001;
            let f_axial = (2.0 * PI * eff * rot_torque) / lead_m.max(1e-6);

            if let Some(m) = ls_metrics.get_mut(&ls.id) {
                m.linear_vel_mms = lin_vel_mms;
                m.axial_force_n = f_axial;
            }
        }

        // 5. Integrate SpringHinges (e.g. spring-return trapdoor)
        for spec in &self.config.joints {
            if let JointSpec::SpringHinge {
                id,
                rest_deg,
                max_open_deg,
                stiffness_nm_per_rad,
                damping_nms_per_rad,
                inertia_kgm2,
                ..
            } = spec
            {
                let ext_t = hinge_ext_torque_nm.get(id).copied().unwrap_or(0.0);
                let rest_rad = rest_deg.to_radians();
                let open_rad = max_open_deg.to_radians();
                let (lo, hi) = if rest_rad <= open_rad {
                    (rest_rad, open_rad)
                } else {
                    (open_rad, rest_rad)
                };
                if let Some(rt) = self.joints.get_mut(id) {
                    let spring_t = -(*stiffness_nm_per_rad) * (rt.pos - rest_rad);
                    let damp_t = -(*damping_nms_per_rad) * rt.vel;
                    let acc = (ext_t + spring_t + damp_t) / (*inertia_kgm2).max(1e-5);
                    rt.vel += acc * dt_s;
                    let next = rt.pos + rt.vel * dt_s;
                    if next <= lo {
                        rt.pos = lo;
                        if rt.vel < 0.0 {
                            rt.vel = 0.0;
                        }
                    } else if next >= hi {
                        rt.pos = hi;
                        if rt.vel > 0.0 {
                            rt.vel = 0.0;
                        }
                    } else {
                        rt.pos = next;
                    }
                    rt.load = ext_t;
                }
            }
        }

        self.refresh_snapshot(&ls_metrics);
    }

    fn prismatic_bounds(&self, joint_id: &str) -> (f64, f64) {
        for j in &self.config.joints {
            if let JointSpec::Prismatic {
                id, min_mm, max_mm, ..
            } = j
            {
                if id == joint_id {
                    return (*min_mm, *max_mm);
                }
            }
        }
        (-1e6, 1e6)
    }

    fn prismatic_limit_flags(&self, joint_id: &str) -> (bool, bool) {
        let (min_mm, max_mm) = self.prismatic_bounds(joint_id);
        let pos = self.joints.get(joint_id).map(|j| j.pos).unwrap_or(0.0);
        (pos <= min_mm + 1e-4, pos >= max_mm - 1e-4)
    }

    fn find_torque_at_joint(&self, joint_id: &str) -> f64 {
        for m in self.motors.values() {
            if m.spec.drive_joint == joint_id {
                return m.torque_nm;
            }
        }
        for gp in &self.config.gear_pairs {
            if gp.driven_joint == joint_id {
                let ratio = (gp.z_driven as f64) / (gp.z_driver.max(1) as f64);
                return self.find_torque_at_joint(&gp.driver_joint) * ratio * gp.efficiency;
            }
        }
        0.0
    }

    pub fn motor_currents(&self) -> HashMap<String, f64> {
        self.motors
            .iter()
            .map(|(k, v)| (k.clone(), v.current_a))
            .collect()
    }

    fn refresh_snapshot(&mut self, ls_metrics: &HashMap<String, LeadscrewMetrics>) {
        self.snapshot.joint_pos = self
            .joints
            .iter()
            .map(|(k, v)| (k.clone(), v.pos))
            .collect();
        self.snapshot.joint_vel = self
            .joints
            .iter()
            .map(|(k, v)| (k.clone(), v.vel))
            .collect();
        self.snapshot.motor_current_a = self
            .motors
            .iter()
            .map(|(k, v)| (k.clone(), v.current_a))
            .collect();
        self.snapshot.motor_rpm = self
            .motors
            .iter()
            .map(|(k, v)| (k.clone(), v.omega_rads * 60.0 / (2.0 * PI)))
            .collect();
        self.snapshot.motor_torque_nm = self
            .motors
            .iter()
            .map(|(k, v)| (k.clone(), v.torque_nm))
            .collect();
        self.snapshot.motor_voltage_v = self
            .motors
            .iter()
            .map(|(k, v)| (k.clone(), v.v_applied))
            .collect();
        self.snapshot.motor_stalled = self
            .motors
            .iter()
            .map(|(k, v)| (k.clone(), v.stalled))
            .collect();
        if !ls_metrics.is_empty() {
            self.snapshot.leadscrews = ls_metrics.clone();
        }
    }
}
