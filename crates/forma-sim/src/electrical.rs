//! Electrical circuit solver: Modified Nodal Analysis (MNA) + power electronics devices.

use crate::schema::{CircuitComponentSpec, CircuitConfig, PinBusOut};
use rapier3d::na::{DMatrix, DVector};
use std::collections::HashMap;

/// Linear Modified Nodal Analysis solver for resistive networks with voltage & current sources.
/// Ground node is always `"GND"` (index 0, fixed at 0 V).
#[derive(Debug, Default)]
pub struct MnaNetwork {
    node_map: HashMap<String, usize>,
    resistors: Vec<(usize, usize, f64)>,
    v_sources: Vec<(usize, usize, f64)>,
    i_sources: Vec<(usize, usize, f64)>,
}

impl MnaNetwork {
    pub fn new() -> Self {
        let mut node_map = HashMap::new();
        node_map.insert("GND".to_owned(), 0);
        Self {
            node_map,
            resistors: Vec::new(),
            v_sources: Vec::new(),
            i_sources: Vec::new(),
        }
    }

    pub fn node(&mut self, name: &str) -> usize {
        if let Some(&idx) = self.node_map.get(name) {
            idx
        } else {
            let idx = self.node_map.len();
            self.node_map.insert(name.to_owned(), idx);
            idx
        }
    }

    pub fn add_resistor(&mut self, a: &str, b: &str, ohms: f64) {
        let na = self.node(a);
        let nb = self.node(b);
        self.resistors.push((na, nb, ohms.max(1e-6)));
    }

    pub fn add_voltage_source(&mut self, pos: &str, neg: &str, volts: f64) {
        let np = self.node(pos);
        let nn = self.node(neg);
        self.v_sources.push((np, nn, volts));
    }

    pub fn add_current_source(&mut self, from: &str, to: &str, amps: f64) {
        let nf = self.node(from);
        let nt = self.node(to);
        self.i_sources.push((nf, nt, amps));
    }

    /// Solve nodal voltages (in Volts) keyed by node name.
    pub fn solve(&self) -> Result<HashMap<String, f64>, String> {
        let n_nodes = self.node_map.len().saturating_sub(1); // excluding GND (0)
        let n_vs = self.v_sources.len();
        let dim = n_nodes + n_vs;
        if dim == 0 {
            let mut out = HashMap::new();
            out.insert("GND".to_owned(), 0.0);
            return Ok(out);
        }

        let mut a = DMatrix::<f64>::zeros(dim, dim);
        let mut z = DVector::<f64>::zeros(dim);

        // Stamp conductances
        for &(n1, n2, r) in &self.resistors {
            let g = 1.0 / r;
            if n1 > 0 {
                a[(n1 - 1, n1 - 1)] += g;
            }
            if n2 > 0 {
                a[(n2 - 1, n2 - 1)] += g;
            }
            if n1 > 0 && n2 > 0 {
                a[(n1 - 1, n2 - 1)] -= g;
                a[(n2 - 1, n1 - 1)] -= g;
            }
        }

        // Tiny leakage to GND for numerical stability on floating nodes
        for i in 0..n_nodes {
            a[(i, i)] += 1e-12;
        }

        // Stamp independent current sources (current flows from -> to)
        for &(nf, nt, amps) in &self.i_sources {
            if nf > 0 {
                z[nf - 1] -= amps;
            }
            if nt > 0 {
                z[nt - 1] += amps;
            }
        }

        // Stamp independent voltage sources
        for (k, &(np, nn, volts)) in self.v_sources.iter().enumerate() {
            let row = n_nodes + k;
            if np > 0 {
                a[(np - 1, row)] += 1.0;
                a[(row, np - 1)] += 1.0;
            }
            if nn > 0 {
                a[(nn - 1, row)] -= 1.0;
                a[(row, nn - 1)] -= 1.0;
            }
            z[row] = volts;
        }

        let sol = a
            .lu()
            .solve(&z)
            .ok_or_else(|| "Singular MNA circuit matrix (shorted voltage sources or floating loop)".to_owned())?;

        let mut out = HashMap::with_capacity(self.node_map.len());
        out.insert("GND".to_owned(), 0.0);
        for (name, &idx) in &self.node_map {
            if idx > 0 {
                out.insert(name.clone(), sol[idx - 1]);
            }
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotorBridgeMode {
    Coast,
    Forward,
    Reverse,
    ActiveBrake,
}

#[derive(Debug, Clone)]
pub struct MotorDriveCommand {
    pub mode: MotorBridgeMode,
    pub v_applied: f64,
    pub duty: f64,
    pub v_drop: f64,
}

#[derive(Debug, Clone)]
pub struct SolenoidRuntime {
    pub id: String,
    pub energized: bool,
    /// Plunger retraction progress: `0.0` = locked, `1.0` = fully unlocked.
    pub retract_progress: f64,
    pub current_a: f64,
    pub locked: bool,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ElectricalSnapshot {
    pub rail_voltages: HashMap<String, f64>,
    pub rail_currents_a: HashMap<String, f64>,
    pub rail_overcurrent: HashMap<String, bool>,
    pub driver_power_loss_w: HashMap<String, f64>,
    pub driver_modes: HashMap<String, MotorBridgeMode>,
    pub solenoid_locked: HashMap<String, bool>,
    pub solenoid_progress: HashMap<String, f64>,
    pub adc_volts: HashMap<String, f64>,
    pub adc_10bit: HashMap<String, u16>,
    pub led_states: HashMap<String, bool>,
    pub mna_node_voltages: HashMap<String, f64>,
}

pub struct ElectricalSubsystem {
    config: CircuitConfig,
    solenoids: HashMap<String, SolenoidRuntime>,
    last_rail_currents: HashMap<String, f64>,
    pub snapshot: ElectricalSnapshot,
}

impl ElectricalSubsystem {
    pub fn new(config: CircuitConfig) -> Self {
        let mut solenoids = HashMap::new();
        for comp in &config.components {
            if let CircuitComponentSpec::Solenoid { id, .. } = comp {
                solenoids.insert(
                    id.clone(),
                    SolenoidRuntime {
                        id: id.clone(),
                        energized: false,
                        retract_progress: 0.0,
                        current_a: 0.0,
                        locked: true,
                    },
                );
            }
        }
        Self {
            config,
            solenoids,
            last_rail_currents: HashMap::new(),
            snapshot: ElectricalSnapshot::default(),
        }
    }

    pub fn reset(&mut self) {
        for s in self.solenoids.values_mut() {
            s.energized = false;
            s.retract_progress = 0.0;
            s.current_a = 0.0;
            s.locked = true;
        }
        self.last_rail_currents.clear();
        self.snapshot = ElectricalSnapshot::default();
    }

    /// Evaluate power rails, bridges (L298N / MOSFET), and solenoids from MCU pins.
    /// Returns per-motor drive commands for the mechanical solver.
    pub fn evaluate_actuators(
        &mut self,
        dt_s: f64,
        pins: &PinBusOut,
        motor_currents: &HashMap<String, f64>,
    ) -> HashMap<String, MotorDriveCommand> {
        let mut rail_v: HashMap<String, f64> = HashMap::new();
        let mut rail_i: HashMap<String, f64> = HashMap::new();
        let mut rail_oc: HashMap<String, bool> = HashMap::new();

        // Compute current bus voltage with internal resistance sag
        for rail in &self.config.power_rails {
            let prev_i = self.last_rail_currents.get(&rail.id).copied().unwrap_or(0.0);
            let v_bus = (rail.voltage - prev_i * rail.r_internal_ohm).max(0.0);
            rail_v.insert(rail.id.clone(), v_bus);
            rail_i.insert(rail.id.clone(), 0.0);
            rail_oc.insert(rail.id.clone(), false);
        }

        let mut motor_cmds: HashMap<String, MotorDriveCommand> = HashMap::new();
        let mut driver_loss: HashMap<String, f64> = HashMap::new();
        let mut driver_modes: HashMap<String, MotorBridgeMode> = HashMap::new();
        let mut led_states: HashMap<String, bool> = HashMap::new();

        for comp in &self.config.components {
            match comp {
                CircuitComponentSpec::L298n {
                    id,
                    rail,
                    pin_in1,
                    pin_in2,
                    pin_ena,
                    motor_id,
                    v_drop_base,
                    v_drop_per_amp,
                } => {
                    let in1 = pins.digital.get(pin_in1).copied().unwrap_or(false);
                    let in2 = pins.digital.get(pin_in2).copied().unwrap_or(false);
                    let duty = pins
                        .pwm_duty
                        .get(pin_ena)
                        .copied()
                        .unwrap_or_else(|| {
                            if pins.digital.get(pin_ena).copied().unwrap_or(false) {
                                1.0
                            } else {
                                0.0
                            }
                        })
                        .clamp(0.0, 1.0);
                    let v_bus = rail_v.get(rail).copied().unwrap_or(12.0);
                    let i_abs = motor_currents.get(motor_id).copied().unwrap_or(0.0).abs();
                    let v_drop = (*v_drop_base + *v_drop_per_amp * i_abs).min(v_bus);
                    let v_eff = (v_bus - v_drop).max(0.0);

                    let (mode, v_applied) = if duty < 0.01 {
                        (MotorBridgeMode::Coast, 0.0)
                    } else {
                        match (in1, in2) {
                            (true, false) => (MotorBridgeMode::Forward, duty * v_eff),
                            (false, true) => (MotorBridgeMode::Reverse, -duty * v_eff),
                            (true, true) => (MotorBridgeMode::ActiveBrake, 0.0),
                            (false, false) => (MotorBridgeMode::Coast, 0.0),
                        }
                    };

                    let p_loss = match mode {
                        MotorBridgeMode::Forward | MotorBridgeMode::Reverse => v_drop * i_abs,
                        MotorBridgeMode::ActiveBrake => (*v_drop_base * 0.5) * i_abs,
                        MotorBridgeMode::Coast => 0.0,
                    };
                    if matches!(mode, MotorBridgeMode::Forward | MotorBridgeMode::Reverse) {
                        if let Some(ri) = rail_i.get_mut(rail) {
                            *ri += i_abs * duty;
                        }
                    }

                    driver_loss.insert(id.clone(), p_loss);
                    driver_modes.insert(id.clone(), mode);
                    motor_cmds.insert(
                        motor_id.clone(),
                        MotorDriveCommand {
                            mode,
                            v_applied,
                            duty,
                            v_drop,
                        },
                    );
                }
                CircuitComponentSpec::MosfetBridge {
                    id,
                    rail,
                    pin_in1,
                    pin_in2,
                    pin_ena,
                    motor_id,
                    r_ds_on_ohm,
                } => {
                    let in1 = pins.digital.get(pin_in1).copied().unwrap_or(false);
                    let in2 = pins.digital.get(pin_in2).copied().unwrap_or(false);
                    let duty = pins
                        .pwm_duty
                        .get(pin_ena)
                        .copied()
                        .unwrap_or_else(|| {
                            if pins.digital.get(pin_ena).copied().unwrap_or(false) {
                                1.0
                            } else {
                                0.0
                            }
                        })
                        .clamp(0.0, 1.0);
                    let v_bus = rail_v.get(rail).copied().unwrap_or(12.0);
                    let i_abs = motor_currents.get(motor_id).copied().unwrap_or(0.0).abs();
                    let v_drop = (2.0 * *r_ds_on_ohm * i_abs).min(v_bus);
                    let v_eff = (v_bus - v_drop).max(0.0);
                    let (mode, v_applied) = if duty < 0.01 {
                        (MotorBridgeMode::Coast, 0.0)
                    } else {
                        match (in1, in2) {
                            (true, false) => (MotorBridgeMode::Forward, duty * v_eff),
                            (false, true) => (MotorBridgeMode::Reverse, -duty * v_eff),
                            (true, true) => (MotorBridgeMode::ActiveBrake, 0.0),
                            (false, false) => (MotorBridgeMode::Coast, 0.0),
                        }
                    };
                    driver_loss.insert(id.clone(), v_drop * i_abs);
                    driver_modes.insert(id.clone(), mode);
                    if matches!(mode, MotorBridgeMode::Forward | MotorBridgeMode::Reverse) {
                        if let Some(ri) = rail_i.get_mut(rail) {
                            *ri += i_abs * duty;
                        }
                    }
                    motor_cmds.insert(
                        motor_id.clone(),
                        MotorDriveCommand {
                            mode,
                            v_applied,
                            duty,
                            v_drop,
                        },
                    );
                }
                CircuitComponentSpec::Solenoid {
                    id,
                    rail,
                    pin_ctrl,
                    rated_current_a,
                    unlock_time_ms,
                    ..
                } => {
                    let on = pins.digital.get(pin_ctrl).copied().unwrap_or(false);
                    let v_bus = rail_v.get(rail).copied().unwrap_or(12.0);
                    let active = on && v_bus > 6.0;
                    let tau_s = (*unlock_time_ms / 1000.0).max(0.005);
                    if let Some(sol) = self.solenoids.get_mut(id) {
                        sol.energized = active;
                        if active {
                            sol.retract_progress = (sol.retract_progress + dt_s / tau_s).min(1.0);
                            sol.current_a = *rated_current_a;
                            if let Some(ri) = rail_i.get_mut(rail) {
                                *ri += *rated_current_a;
                            }
                        } else {
                            // Spring returns lock pin slightly faster than solenoid pull-in
                            sol.retract_progress =
                                (sol.retract_progress - dt_s / (tau_s * 0.6)).max(0.0);
                            sol.current_a = 0.0;
                        }
                        sol.locked = sol.retract_progress < 0.75;
                    }
                }
                CircuitComponentSpec::Led { id, pin, .. } => {
                    let on = pins.digital.get(pin).copied().unwrap_or(false)
                        || pins.pwm_duty.get(pin).copied().unwrap_or(0.0) > 0.1;
                    led_states.insert(id.clone(), on);
                }
                CircuitComponentSpec::ShuntOpAmp { .. }
                | CircuitComponentSpec::Buzzer { .. }
                | CircuitComponentSpec::Lcd1602I2c { .. } => {}
            }
        }

        // Check overcurrent & solve optional passive MNA resistor network
        for rail in &self.config.power_rails {
            let total_i = rail_i.get(&rail.id).copied().unwrap_or(0.0);
            rail_oc.insert(rail.id.clone(), total_i > rail.max_current_a);
            self.last_rail_currents.insert(rail.id.clone(), total_i);
        }

        let mna_node_voltages = if !self.config.mna_resistors.is_empty() {
            let mut net = MnaNetwork::new();
            for rail in &self.config.power_rails {
                let v = rail_v.get(&rail.id).copied().unwrap_or(rail.voltage);
                net.add_voltage_source(&rail.id, "GND", v);
            }
            for r in &self.config.mna_resistors {
                net.add_resistor(&r.node_a, &r.node_b, r.resistance_ohm);
            }
            net.solve().unwrap_or_default()
        } else {
            HashMap::new()
        };

        self.snapshot.rail_voltages = rail_v;
        self.snapshot.rail_currents_a = rail_i;
        self.snapshot.rail_overcurrent = rail_oc;
        self.snapshot.driver_power_loss_w = driver_loss;
        self.snapshot.driver_modes = driver_modes;
        self.snapshot.solenoid_locked = self
            .solenoids
            .iter()
            .map(|(k, v)| (k.clone(), v.locked))
            .collect();
        self.snapshot.solenoid_progress = self
            .solenoids
            .iter()
            .map(|(k, v)| (k.clone(), v.retract_progress))
            .collect();
        self.snapshot.led_states = led_states;
        self.snapshot.mna_node_voltages = mna_node_voltages;

        motor_cmds
    }

    /// Update analog current-sense Shunt + Op-amp outputs after mechanical motor currents update.
    pub fn evaluate_current_sensors(&mut self, motor_currents: &HashMap<String, f64>) {
        let mut adc_volts = HashMap::new();
        let mut adc_10bit = HashMap::new();

        for comp in &self.config.components {
            if let CircuitComponentSpec::ShuntOpAmp {
                source_motor_id,
                pin_adc,
                r_shunt_ohm,
                gain,
                v_ref,
                ..
            } = comp
            {
                let i_abs = motor_currents
                    .get(source_motor_id)
                    .copied()
                    .unwrap_or(0.0)
                    .abs();
                let v_shunt = i_abs * *r_shunt_ohm;
                let v_out = (v_shunt * *gain).clamp(0.0, *v_ref);
                let adc = ((v_out / (*v_ref).max(1e-6)) * 1023.0).round().clamp(0.0, 1023.0) as u16;
                adc_volts.insert(pin_adc.clone(), v_out);
                adc_10bit.insert(pin_adc.clone(), adc);
            }
        }

        self.snapshot.adc_volts = adc_volts;
        self.snapshot.adc_10bit = adc_10bit;
    }

    pub fn is_solenoid_locked(&self, solenoid_id: &str) -> bool {
        self.solenoids
            .get(solenoid_id)
            .map(|s| s.locked)
            .unwrap_or(false)
    }
}
