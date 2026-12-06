//! 3D rigid-body physics (Rapier3D), deformable aluminum can crushing physics,
//! and 3D geometric sensor queries (Ultrasonic HC-SR04 15° cone, IR beam).
//!
//! Internal coordinates are Forma CAD Z-up in metres (1 mm = 0.001 m).
//! Visual poses exported to Three.js convert Z-up -> glTF Y-up via `(x, z, -y)`.

use crate::schema::{Physics3dConfig, SensorSpec, SpawnableSpec};
use rapier3d::prelude::*;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanPhase {
    /// Falling into or resting inside the compaction chamber above the trapdoor.
    InChamber,
    /// Being actively compressed by the pressing plate.
    Crushing,
    /// Released through the spring trapdoor, falling/resting inside the lower 40L storage bin.
    InBin,
}

#[derive(Debug, Clone)]
pub struct ActiveCan {
    pub id: u32,
    pub spec_id: String,
    pub spec: SpawnableSpec,
    pub phase: CanPhase,
    /// Current center position in CAD mm (Z-up) when in chamber/crushing.
    pub pos_mm: [f64; 3],
    /// Current vertical compression delta in mm (`0.0` .. `height - crushed_height`).
    pub crush_mm: f64,
    /// Normalized crush progress `0.0` (intact) .. `1.0` (fully crushed).
    pub crush_ratio: f64,
    /// Whether this can has passed its axial buckling initiation peak.
    pub buckled: bool,
    /// Rapier3D dynamic rigid body handle (created once released into the lower bin).
    pub rb_handle: Option<RigidBodyHandle>,
}

impl ActiveCan {
    pub fn current_height_mm(&self) -> f64 {
        (self.spec.height_mm - self.crush_mm).max(self.spec.crushed_height_mm)
    }

    pub fn current_diameter_mm(&self) -> f64 {
        self.spec.diameter_mm
            + (self.spec.crushed_diameter_mm - self.spec.diameter_mm) * self.crush_ratio
    }

    /// Evaluate physical axial reaction force F(delta) in Newtons matching the EE1001 report:
    /// - Intact can (AA 3004/3104-H19): steep elastic rise up to ALF = 1100 N (1031-1178 N).
    /// - Pre-dented can: initiation peak <= 450 N (default 420 N) in first ~6 mm, then steady
    ///   plastic accordion folding plateau ~200 N (180-220 N) across the 80 mm stroke.
    pub fn axial_reaction_force_n(&self, target_crush_mm: f64) -> (f64, bool) {
        let max_crush = (self.spec.height_mm - self.spec.crushed_height_mm).max(1.0);
        if target_crush_mm <= 0.0 {
            return (0.0, false);
        }
        if target_crush_mm >= max_crush {
            // Solidly bottomed out at 35 mm crushed stack height
            return (2500.0, true);
        }

        let peak_zone_mm = 6.0;
        if !self.buckled && target_crush_mm < peak_zone_mm {
            // Elastic ramp toward buckling initiation peak
            let frac = (target_crush_mm / 2.0).clamp(0.25, 1.0);
            let f = self.spec.peak_force_n * frac;
            // High ALF intact can acts as a rigid barrier if peak > motor max force
            let is_barrier = self.spec.peak_force_n > 600.0;
            return (f, is_barrier);
        }

        // Post-buckling accordion folding plateau with slight wave undulation (+/- 8%)
        let progress = (target_crush_mm / max_crush).clamp(0.0, 1.0);
        let wave = 1.0 + 0.08 * (progress * std::f64::consts::TAU * 3.0).sin();
        let f = self.spec.crush_plateau_n * wave;
        (f, false)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DynamicBodyPose {
    pub id: u32,
    pub spec_id: String,
    pub phase: CanPhase,
    /// Position in glTF Y-up metres for Three.js.
    pub position_gltf_m: [f32; 3],
    /// Quaternion `[x, y, z, w]` in glTF Y-up space.
    pub quaternion_gltf: [f32; 4],
    pub diameter_mm: f64,
    pub height_mm: f64,
    pub crush_ratio: f64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UltrasonicRaySample {
    pub sensor_id: String,
    pub distance_cm: f64,
    pub origin_gltf_m: [f32; 3],
    pub hit_gltf_m: [f32; 3],
}

pub struct Physics3dWorld {
    pub config: Physics3dConfig,
    gravity: Vector<Real>,
    integration_parameters: IntegrationParameters,
    physics_pipeline: PhysicsPipeline,
    island_manager: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    rigid_body_set: RigidBodySet,
    collider_set: ColliderSet,
    impulse_joint_set: ImpulseJointSet,
    multibody_joint_set: MultibodyJointSet,
    ccd_solver: CCDSolver,
    query_pipeline: QueryPipeline,
    pub cans: Vec<ActiveCan>,
    next_can_id: u32,
    pub last_crush_force_n: f64,
    pub last_ultrasonic: HashMap<String, UltrasonicRaySample>,
    pub dropped_can_count: u32,
}

impl Physics3dWorld {
    pub fn new(config: Physics3dConfig) -> Self {
        let mut world = Self {
            gravity: vector![0.0, 0.0, config.gravity_z as Real],
            integration_parameters: IntegrationParameters::default(),
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
            query_pipeline: QueryPipeline::new(),
            cans: Vec::new(),
            next_can_id: 1,
            last_crush_force_n: 0.0,
            last_ultrasonic: HashMap::new(),
            dropped_can_count: 0,
            config,
        };
        world.build_static_colliders();
        world
    }

    pub fn reset(&mut self) {
        let cfg = self.config.clone();
        *self = Self::new(cfg);
    }

    /// Clear all cans sitting in the lower bin (simulates user emptying the bin).
    pub fn clear_bin(&mut self) {
        let mut kept = Vec::new();
        for can in self.cans.drain(..) {
            if can.phase == CanPhase::InBin {
                if let Some(h) = can.rb_handle {
                    self.rigid_body_set.remove(
                        h,
                        &mut self.island_manager,
                        &mut self.collider_set,
                        &mut self.impulse_joint_set,
                        &mut self.multibody_joint_set,
                        true,
                    );
                }
            } else {
                kept.push(can);
            }
        }
        self.cans = kept;
        self.dropped_can_count = 0;
        self.query_pipeline.update(&self.collider_set);
    }

    /// Remove any stuck can currently inside the compaction chamber (simulates manual jam clearing).
    pub fn clear_chamber(&mut self) {
        self.cans.retain(|c| c.phase == CanPhase::InBin);
        self.last_crush_force_n = 0.0;
    }

    fn build_static_colliders(&mut self) {
        let Some(bin) = &self.config.compactor_bin else {
            return;
        };
        let min = [
            (bin.bin_inner_min_mm[0] * 0.001) as Real,
            (bin.bin_inner_min_mm[1] * 0.001) as Real,
            (bin.bin_inner_min_mm[2] * 0.001) as Real,
        ];
        let max = [
            (bin.bin_inner_max_mm[0] * 0.001) as Real,
            (bin.bin_inner_max_mm[1] * 0.001) as Real,
            (bin.bin_inner_max_mm[2] * 0.001) as Real,
        ];
        let cx = 0.5 * (min[0] + max[0]);
        let cy = 0.5 * (min[1] + max[1]);
        let cz = 0.5 * (min[2] + max[2]);
        let hx = 0.5 * (max[0] - min[0]);
        let hy = 0.5 * (max[1] - min[1]);
        let hz = 0.5 * (max[2] - min[2]);
        let t: Real = 0.015; // 15 mm thick collision walls

        // Floor
        self.collider_set.insert(
            ColliderBuilder::cuboid(hx + t, hy + t, t)
                .translation(vector![cx, cy, min[2] - t])
                .friction(0.6)
                .restitution(0.1)
                .build(),
        );
        // -X and +X walls
        self.collider_set.insert(
            ColliderBuilder::cuboid(t, hy + t, hz + t)
                .translation(vector![min[0] - t, cy, cz])
                .friction(0.5)
                .build(),
        );
        self.collider_set.insert(
            ColliderBuilder::cuboid(t, hy + t, hz + t)
                .translation(vector![max[0] + t, cy, cz])
                .friction(0.5)
                .build(),
        );
        // -Y and +Y walls
        self.collider_set.insert(
            ColliderBuilder::cuboid(hx + t, t, hz + t)
                .translation(vector![cx, min[1] - t, cz])
                .friction(0.5)
                .build(),
        );
        self.collider_set.insert(
            ColliderBuilder::cuboid(hx + t, t, hz + t)
                .translation(vector![cx, max[1] + t, cz])
                .friction(0.5)
                .build(),
        );
        self.query_pipeline.update(&self.collider_set);
    }

    /// Spawn a new aluminum can (intact or pre-dented) at its spawn coordinates.
    pub fn spawn_can(&mut self, spec: &SpawnableSpec) -> u32 {
        let id = self.next_can_id;
        self.next_can_id += 1;
        let can = ActiveCan {
            id,
            spec_id: spec.id.clone(),
            spec: spec.clone(),
            phase: CanPhase::InChamber,
            pos_mm: spec.spawn_pos_mm,
            crush_mm: 0.0,
            crush_ratio: 0.0,
            buckled: false,
            rb_handle: None,
        };
        self.cans.push(can);
        id
    }

    /// Drop a stack of pre-crushed cans directly into the lower bin (helper for testing FULL_ALERT!).
    pub fn fill_bin_with_cans(&mut self, spec: &SpawnableSpec, count: usize) {
        let Some(bin) = self.config.compactor_bin.clone() else {
            return;
        };
        for i in 0..count {
            let id = self.next_can_id;
            self.next_can_id += 1;
            // Distribute across the bin floor + under ultrasonic beam X = +69mm
            let layer = i / 9;
            let idx = i % 9;
            let col = idx % 3;
            let row = idx / 3;
            let x_mm = -70.0 + (col as f64) * 75.0; // covers -70, +5, +80 (right under HC-SR04!)
            let y_mm = -85.0 + (row as f64) * 85.0;
            let z_mm = bin.bin_inner_min_mm[2]
                + spec.crushed_height_mm * 0.5
                + (layer as f64) * (spec.crushed_height_mm + 2.0);
            let rb_h = self.insert_bin_can_body(spec, [x_mm, y_mm, z_mm]);
            self.cans.push(ActiveCan {
                id,
                spec_id: spec.id.clone(),
                spec: spec.clone(),
                phase: CanPhase::InBin,
                pos_mm: [x_mm, y_mm, z_mm],
                crush_mm: (spec.height_mm - spec.crushed_height_mm).max(0.0),
                crush_ratio: 1.0,
                buckled: true,
                rb_handle: Some(rb_h),
            });
            self.dropped_can_count += 1;
        }
        self.query_pipeline.update(&self.collider_set);
    }

    fn insert_bin_can_body(&mut self, spec: &SpawnableSpec, pos_mm: [f64; 3]) -> RigidBodyHandle {
        let half_h = (spec.crushed_height_mm * 0.5 * 0.001) as Real;
        let rad = (spec.crushed_diameter_mm * 0.5 * 0.001) as Real;
        let rb = RigidBodyBuilder::dynamic()
            .translation(vector![
                (pos_mm[0] * 0.001) as Real,
                (pos_mm[1] * 0.001) as Real,
                (pos_mm[2] * 0.001) as Real
            ])
            .linear_damping(0.8)
            .angular_damping(1.2)
            .build();
        let rb_handle = self.rigid_body_set.insert(rb);
        // Cylinder in Rapier3D is along Y axis by default; rotate 90° around X to align with Z-up!
        let rot = Rotation::from_axis_angle(&Vector::x_axis(), std::f32::consts::FRAC_PI_2);
        let col = ColliderBuilder::cylinder(half_h, rad)
            .rotation(rot.scaled_axis())
            .density(220.0)
            .friction(0.65)
            .restitution(0.08)
            .build();
        self.collider_set
            .insert_with_parent(col, rb_handle, &mut self.rigid_body_set);
        rb_handle
    }

    /// Evaluate chamber crushing contact, compute axial reaction force on the pressing plate
    /// and external torque on the spring-return trapdoor, then step Rapier3D.
    ///
    /// Returns:
    /// - `axial_resist`: map `prismatic_joint_id -> (force_n, opposes_dir_sign, is_barrier)`
    /// - `hinge_torque`: map `spring_hinge_id -> torque_nm`
    #[expect(clippy::type_complexity, reason = "returns (axial_resist_map, hinge_torque_map)")]
    pub fn step(
        &mut self,
        dt_s: f64,
        joint_pos: &HashMap<String, f64>,
        joint_vel: &HashMap<String, f64>,
        plate_origin_z_mm: f64,
    ) -> (HashMap<String, (f64, f64, bool)>, HashMap<String, f64>) {
        let mut axial_resist = HashMap::new();
        let mut hinge_torque = HashMap::new();
        self.last_crush_force_n = 0.0;

        if let Some(bin) = self.config.compactor_bin.clone() {
            let plate_disp_mm = joint_pos
                .get(&bin.pressing_plate_joint)
                .copied()
                .unwrap_or(0.0);
            let plate_vel_mms = joint_vel
                .get(&bin.pressing_plate_joint)
                .copied()
                .unwrap_or(0.0);
            let plate_bottom_z = plate_origin_z_mm + plate_disp_mm + bin.plate_bottom_offset_mm;

            let mut to_release: Vec<usize> = Vec::new();

            for (idx, can) in self.cans.iter_mut().enumerate() {
                if can.phase == CanPhase::InBin {
                    continue;
                }
                // Gravity pulls can gently down onto trapdoor top (Z = bin.trapdoor_z_mm)
                let min_center_z = bin.trapdoor_z_mm + can.current_height_mm() * 0.5;
                if can.pos_mm[2] > min_center_z + 0.5 {
                    can.pos_mm[2] = (can.pos_mm[2] - 420.0 * dt_s).max(min_center_z);
                } else {
                    can.pos_mm[2] = min_center_z;
                }

                // Check contact between pressing plate bottom and top of the can
                let can_top_nominal = bin.trapdoor_z_mm + can.spec.height_mm;
                let max_crush = (can.spec.height_mm - can.spec.crushed_height_mm).max(1.0);
                let target_crush = (can_top_nominal - plate_bottom_z).max(0.0);

                if target_crush > 0.0 {
                    can.phase = CanPhase::Crushing;
                    let (force_n, is_barrier) = can.axial_reaction_force_n(target_crush);
                    self.last_crush_force_n = force_n;

                    // Only compress plastically if moving downward & not blocked by unyielding ALF barrier
                    if plate_vel_mms < -0.05 {
                        if (!is_barrier || target_crush <= 2.2) && target_crush > can.crush_mm {
                            can.crush_mm = target_crush.min(max_crush);
                            can.crush_ratio = (can.crush_mm / max_crush).clamp(0.0, 1.0);
                            if can.crush_mm >= 5.0 && !is_barrier {
                                can.buckled = true;
                            }
                        }
                        // Opposes downward (-Z) motion
                        axial_resist.insert(
                            bin.pressing_plate_joint.clone(),
                            (force_n, -1.0, is_barrier),
                        );
                    } else if is_barrier && target_crush >= 1.5 {
                        // Still pressing against rigid intact can at stall!
                        axial_resist.insert(
                            bin.pressing_plate_joint.clone(),
                            (force_n, -1.0, true),
                        );
                    }

                    // Keep can resting cleanly on trapdoor while shrinking
                    can.pos_mm[2] = bin.trapdoor_z_mm + can.current_height_mm() * 0.5;
                }

                // Release condition: once crushed >= 92% and plate reaches release stroke (bottom),
                // push open spring-return trapdoor and drop can into lower 40L bin!
                if can.crush_ratio >= 0.92 && plate_bottom_z <= bin.trapdoor_release_z_mm + 2.0 {
                    if let Some(tj) = &bin.trapdoor_joint {
                        hinge_torque.insert(tj.clone(), 1.6);
                    }
                    to_release.push(idx);
                }
            }

            // Convert released cans into real Rapier3D dynamic rigid bodies falling into the lower bin
            for idx in to_release {
                let spec = self.cans[idx].spec.clone();
                let drop_x = bin.chamber_center_xy_mm[0]
                    + (((self.dropped_can_count % 3) as f64) - 1.0) * 18.0;
                let drop_y = bin.chamber_center_xy_mm[1]
                    + ((((self.dropped_can_count / 3) % 3) as f64) - 1.0) * 18.0;
                let drop_z = bin.trapdoor_z_mm - spec.crushed_height_mm * 0.6;
                let rb_h = self.insert_bin_can_body(&spec, [drop_x, drop_y, drop_z]);
                if let Some(rb) = self.rigid_body_set.get_mut(rb_h) {
                    // Slight kick toward the +X bin center so cans spread naturally under HC-SR04
                    rb.set_linvel(vector![0.32, 0.05, -0.45], true);
                }
                self.cans[idx].phase = CanPhase::InBin;
                self.cans[idx].rb_handle = Some(rb_h);
                self.cans[idx].pos_mm = [drop_x, drop_y, drop_z];
                self.dropped_can_count += 1;
            }
        }

        // Step Rapier3D world
        self.integration_parameters.dt = dt_s as Real;
        self.physics_pipeline.step(
            &self.gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.rigid_body_set,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.ccd_solver,
            Some(&mut self.query_pipeline),
            &(),
            &(),
        );

        // Sync dynamic rigid-body positions back to ActiveCan records
        for can in &mut self.cans {
            if let Some(h) = can.rb_handle {
                if let Some(rb) = self.rigid_body_set.get(h) {
                    let t = rb.translation();
                    can.pos_mm = [(t.x as f64) * 1000.0, (t.y as f64) * 1000.0, (t.z as f64) * 1000.0];
                }
            }
        }

        (axial_resist, hinge_torque)
    }

    /// Evaluate 3D geometric sensors (IR beam & Ultrasonic 15° multi-ray cone).
    pub fn evaluate_sensors(
        &mut self,
        sensors: &[SensorSpec],
    ) -> (HashMap<String, bool>, HashMap<String, f64>) {
        let mut ir_digital = HashMap::new();
        let mut ultra_cm = HashMap::new();

        for s in sensors {
            match s {
                SensorSpec::IrBeam {
                    pin,
                    zone_min_mm,
                    zone_max_mm,
                    active_low,
                    ..
                } => {
                    let mut detected = false;
                    for can in &self.cans {
                        if can.phase == CanPhase::InBin {
                            continue;
                        }
                        let r = can.current_diameter_mm() * 0.5;
                        let hh = can.current_height_mm() * 0.5;
                        let overlap_x = can.pos_mm[0] + r >= zone_min_mm[0]
                            && can.pos_mm[0] - r <= zone_max_mm[0];
                        let overlap_y = can.pos_mm[1] + r >= zone_min_mm[1]
                            && can.pos_mm[1] - r <= zone_max_mm[1];
                        let overlap_z = can.pos_mm[2] + hh >= zone_min_mm[2]
                            && can.pos_mm[2] - hh <= zone_max_mm[2];
                        if overlap_x && overlap_y && overlap_z {
                            detected = true;
                            break;
                        }
                    }
                    let pin_high = if *active_low { !detected } else { detected };
                    ir_digital.insert(pin.clone(), pin_high);
                }
                SensorSpec::UltrasonicCone {
                    id,
                    origin_mm,
                    direction,
                    cone_angle_deg,
                    max_range_cm,
                    min_range_cm,
                    ..
                } => {
                    let origin = point![
                        (origin_mm[0] * 0.001) as Real,
                        (origin_mm[1] * 0.001) as Real,
                        (origin_mm[2] * 0.001) as Real
                    ];
                    let base_dir = vector![
                        direction[0] as Real,
                        direction[1] as Real,
                        direction[2] as Real
                    ]
                    .normalize();

                    // Build orthonormal basis around aim direction to cast 9 rays inside the 15° cone
                    let ref_up = if base_dir.z.abs() < 0.9 {
                        vector![0.0, 0.0, 1.0]
                    } else {
                        vector![1.0, 0.0, 0.0]
                    };
                    let u = base_dir.cross(&ref_up).normalize();
                    let v = base_dir.cross(&u).normalize();
                    let half_rad = (cone_angle_deg * 0.5).to_radians() as Real;
                    let max_toi = (*max_range_cm * 0.01) as Real;

                    let mut best_toi = max_toi;
                    let mut best_dir = base_dir;

                    let mut dirs = Vec::with_capacity(9);
                    dirs.push(base_dir);
                    for k in 0..8 {
                        let ang = (k as Real) * std::f32::consts::TAU / 8.0;
                        let spread = half_rad.tan();
                        let d = (base_dir + (u * ang.cos() + v * ang.sin()) * spread).normalize();
                        dirs.push(d);
                    }

                    for d in dirs {
                        let ray = Ray::new(origin, d);
                        if let Some((_, toi)) = self.query_pipeline.cast_ray(
                            &self.rigid_body_set,
                            &self.collider_set,
                            &ray,
                            max_toi,
                            true,
                            QueryFilter::default(),
                        ) {
                            if toi < best_toi {
                                best_toi = toi;
                                best_dir = d;
                            }
                        }
                    }

                    let dist_cm = ((best_toi as f64) * 100.0).clamp(*min_range_cm, *max_range_cm);
                    ultra_cm.insert(id.clone(), dist_cm);

                    let hit = origin + best_dir * best_toi;
                    self.last_ultrasonic.insert(
                        id.clone(),
                        UltrasonicRaySample {
                            sensor_id: id.clone(),
                            distance_cm: dist_cm,
                            origin_gltf_m: cad_m_to_gltf([origin.x, origin.y, origin.z]),
                            hit_gltf_m: cad_m_to_gltf([hit.x, hit.y, hit.z]),
                        },
                    );
                }
                _ => {}
            }
        }

        (ir_digital, ultra_cm)
    }

    pub fn dynamic_body_poses(&self) -> Vec<DynamicBodyPose> {
        let mut out = Vec::with_capacity(self.cans.len());
        for can in &self.cans {
            let (pos_gltf, quat_gltf) = if let Some(h) = can.rb_handle {
                if let Some(rb) = self.rigid_body_set.get(h) {
                    let t = rb.translation();
                    let r = rb.rotation();
                    // Convert Z-up quaternion to glTF Y-up: q_gltf = q_conv * q_cad * q_conv^-1
                    // where q_conv rotates -90° around X: (x, y, z) -> (x, z, -y)
                    let q_cad = r.quaternion();
                    let q_gltf = [q_cad.i, q_cad.k, -q_cad.j, q_cad.w];
                    (cad_m_to_gltf([t.x, t.y, t.z]), q_gltf)
                } else {
                    (
                        cad_mm_to_gltf(can.pos_mm),
                        [0.0, 0.0, 0.0, 1.0],
                    )
                }
            } else {
                (cad_mm_to_gltf(can.pos_mm), [0.0, 0.0, 0.0, 1.0])
            };

            out.push(DynamicBodyPose {
                id: can.id,
                spec_id: can.spec_id.clone(),
                phase: can.phase,
                position_gltf_m: pos_gltf,
                quaternion_gltf: quat_gltf,
                diameter_mm: can.current_diameter_mm(),
                height_mm: can.current_height_mm(),
                crush_ratio: can.crush_ratio,
            });
        }
        out
    }
}

/// Convert Forma CAD Z-up millimetres to glTF Y-up metres: `(x, y, z)_mm -> (0.001x, 0.001z, -0.001y)_m`.
pub fn cad_mm_to_gltf(p: [f64; 3]) -> [f32; 3] {
    [(p[0] * 0.001) as f32, (p[2] * 0.001) as f32, (-p[1] * 0.001) as f32]
}

/// Convert Forma CAD Z-up metres to glTF Y-up metres.
pub fn cad_m_to_gltf(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}

/// Convert Forma CAD Z-up unit axis to glTF Y-up unit axis.
pub fn cad_axis_to_gltf(a: [f64; 3]) -> [f32; 3] {
    [a[0] as f32, a[2] as f32, (-a[1]) as f32]
}
