//! Static car descriptions, player-adjustable setup and tyre compounds.
//!
//! Numbers are tuned for believable racing trade-offs, not measured F1 data.

use glam::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Compound {
    Soft,
    Medium,
    Hard,
}

impl Compound {
    pub const ALL: [Compound; 3] = [Compound::Soft, Compound::Medium, Compound::Hard];

    pub fn label(self) -> &'static str {
        match self {
            Self::Soft => "SOFT",
            Self::Medium => "MEDIUM",
            Self::Hard => "HARD",
        }
    }

    pub fn properties(self) -> CompoundProperties {
        match self {
            Self::Soft => CompoundProperties {
                grip: 1.0,
                optimal_temperature: 95.0,
                window: 12.0,
                wear_rate: 1.7,
                warm_up: 1.25,
            },
            Self::Medium => CompoundProperties {
                grip: 0.975,
                optimal_temperature: 100.0,
                window: 15.0,
                wear_rate: 1.0,
                warm_up: 1.0,
            },
            Self::Hard => CompoundProperties {
                grip: 0.95,
                optimal_temperature: 106.0,
                window: 18.0,
                wear_rate: 0.6,
                warm_up: 0.8,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompoundProperties {
    /// Friction relative to the car's base tyre friction.
    pub grip: f64,
    /// Peak-grip temperature in °C.
    pub optimal_temperature: f64,
    /// Half-width of the comfortable temperature window in °C.
    pub window: f64,
    pub wear_rate: f64,
    /// How quickly the tyre gains heat.
    pub warm_up: f64,
}

/// Player-adjustable setup, chosen before a session.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Setup {
    /// Front wing level, 0 (low drag) to 10 (max downforce).
    pub front_wing: f64,
    /// Rear wing level, 0 (low drag) to 10 (max downforce).
    pub rear_wing: f64,
    pub compound: Compound,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            front_wing: 5.0,
            rear_wing: 5.0,
            compound: Compound::Medium,
        }
    }
}

impl Setup {
    pub const WING_MAX: f64 = 10.0;

    pub fn clamped(self) -> Self {
        Self {
            front_wing: self.front_wing.clamp(0.0, Self::WING_MAX),
            rear_wing: self.rear_wing.clamp(0.0, Self::WING_MAX),
            ..self
        }
    }

    /// Front downforce coefficient-area.
    pub fn front_lift_area(&self, aero: &AeroSpec) -> f64 {
        aero.front_lift_area + aero.front_wing_lift * self.front_wing
    }

    pub fn rear_lift_area(&self, aero: &AeroSpec) -> f64 {
        aero.rear_lift_area + aero.rear_wing_lift * self.rear_wing
    }

    pub fn drag_area(&self, aero: &AeroSpec) -> f64 {
        aero.drag_area
            + aero.front_wing_drag * self.front_wing
            + aero.rear_wing_drag * self.rear_wing
    }
}

#[derive(Clone, Debug)]
pub struct AeroSpec {
    /// ClA of the front with the wing at zero.
    pub front_lift_area: f64,
    pub rear_lift_area: f64,
    /// ClA gained per wing step.
    pub front_wing_lift: f64,
    pub rear_wing_lift: f64,
    /// CdA with both wings at zero.
    pub drag_area: f64,
    pub front_wing_drag: f64,
    pub rear_wing_drag: f64,
    /// CdA and rear ClA removed by a fully open DRS flap; zero without DRS.
    pub drs_drag: f64,
    pub drs_lift: f64,
    /// 2026 active aerodynamics; `None` for fixed wings.
    pub active: Option<crate::hybrid::ActiveAeroSpec>,
}

impl AeroSpec {
    pub fn has_drs(&self) -> bool {
        self.drs_drag > 0.0
    }
}

#[derive(Clone, Debug)]
pub struct EngineSpec {
    /// Peak power at the wheels, W.
    pub max_power: f64,
    pub peak_power_rpm: f64,
    pub rev_limit: f64,
    pub idle_rpm: f64,
    /// Overall ratio (gearbox times final drive) per forward gear.
    pub gear_ratios: Vec<f64>,
    pub reverse_ratio: f64,
    pub upshift_time: f64,
    pub downshift_time: f64,
}

/// One wheel in model space (+Z forward, +X left, +Y up, origin on the ground
/// midway between the axles).
#[derive(Clone, Copy, Debug)]
pub struct WheelSpec {
    pub position: DVec3,
    pub radius: f64,
    pub width: f64,
}

/// Wheel placement and body size read from a prepared car's `car.json`.
#[derive(Clone, Debug)]
pub struct CarGeometry {
    pub wheels: [WheelSpec; 4],
    pub length: f64,
    pub width: f64,
}

#[derive(Deserialize)]
struct CarFile {
    wheels: CarFileWheels,
    extents: CarFileExtents,
}

#[derive(Deserialize)]
struct CarFileWheels {
    fl: CarFileWheel,
    fr: CarFileWheel,
    rl: CarFileWheel,
    rr: CarFileWheel,
}

#[derive(Deserialize)]
struct CarFileWheel {
    centre: [f64; 3],
    radius: f64,
    width: f64,
}

#[derive(Deserialize)]
struct CarFileExtents {
    min: [f64; 3],
    max: [f64; 3],
}

impl CarGeometry {
    pub fn from_json(bytes: &[u8]) -> Result<Self, String> {
        let file: CarFile = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        let wheel = |source: &CarFileWheel| WheelSpec {
            position: DVec3::from(source.centre),
            radius: source.radius,
            width: source.width,
        };
        Ok(Self {
            wheels: [
                wheel(&file.wheels.fl),
                wheel(&file.wheels.fr),
                wheel(&file.wheels.rl),
                wheel(&file.wheels.rr),
            ],
            length: file.extents.max[2] - file.extents.min[2],
            width: file.extents.max[0] - file.extents.min[0],
        })
    }

    pub fn load(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::from_json(&bytes).map_err(|error| format!("{}: {error}", path.display()))
    }
}

#[derive(Clone, Debug)]
pub struct CarSpec {
    pub name: String,
    pub mass: f64,
    pub yaw_inertia: f64,
    pub cg_height: f64,
    /// Fraction of static weight on the front axle.
    pub front_weight: f64,
    /// fl, fr, rl, rr.
    pub wheels: [WheelSpec; 4],
    /// Body length and width used for collisions.
    pub length: f64,
    pub width: f64,
    pub engine: EngineSpec,
    pub aero: AeroSpec,
    /// Peak tyre friction coefficient on clean asphalt.
    pub tyre_friction: f64,
    /// Peak lateral slip angle, rad.
    pub peak_slip_angle: f64,
    /// Extra friction of the wider rear tyres relative to the fronts.
    pub rear_grip: f64,
    /// Maximum total brake force, N.
    pub max_brake_force: f64,
    pub brake_bias: f64,
    /// Road-wheel angle at full lock, rad.
    pub steer_lock: f64,
    /// 2026 battery and MGU-K; `None` when `engine.max_power` already
    /// includes any hybrid deployment.
    pub hybrid: Option<crate::hybrid::HybridSpec>,
}

impl CarSpec {
    pub fn wheelbase(&self) -> f64 {
        self.wheels[0].position.z - self.wheels[2].position.z
    }

    /// Ackermann geometry for a rack angle measured at the front axle centre.
    /// Both front tyres follow circles about the same point on the rear axle.
    pub fn wheel_steer(&self, index: usize, rack: f64, speed: f64) -> f64 {
        if index >= 2 {
            return 0.;
        }
        // At racing speeds tyre slip dominates rolling geometry. Blend to
        // parallel steer so the loaded outside front retains its slip angle.
        let geometry = ((30. - speed) / 20.).clamp(0., 1.);
        if geometry == 0. {
            return rack;
        }
        let (sin, cos) = rack.sin_cos();
        sin.atan2(cos - geometry * self.wheels[index].position.x / self.wheelbase() * sin)
    }

    /// Model-space z of the centre of gravity.
    pub fn cg_z(&self) -> f64 {
        self.wheels[2].position.z + self.wheelbase() * self.front_weight
    }

    /// Shared 2022 ground-effect car; handling is tuned for simcade racing.
    pub fn gen22_with(geometry: &CarGeometry) -> Self {
        Self::gen22(geometry.wheels, geometry.length, geometry.width)
    }

    /// 2026-regulation car: active aero and a 50/50 hybrid power unit.
    pub fn gen26_with(geometry: &CarGeometry) -> Self {
        Self::gen26(geometry.wheels, geometry.length, geometry.width)
    }

    /// Car eras by ID, as named on the command line and in `assets/cars/`.
    pub const ERAS: [&'static str; 3] = ["rb6", "gen22", "gen26"];
    /// Cars that race in drift mode only.
    pub const DRIFT_CARS: [&'static str; 1] = ["thar"];

    /// The car for an era ID, or `None` for an unknown one.
    pub fn for_era(id: &str, geometry: &CarGeometry) -> Option<Self> {
        match id {
            "rb6" => Some(Self::rb6_with(geometry)),
            "gen22" => Some(Self::gen22_with(geometry)),
            "gen26" => Some(Self::gen26_with(geometry)),
            "thar" => Some(Self::thar_with(geometry)),
            _ => None,
        }
    }

    pub fn rb6_with(geometry: &CarGeometry) -> Self {
        Self::rb6(geometry.wheels, geometry.length, geometry.width)
    }

    pub fn gen22(wheels: [WheelSpec; 4], length: f64, width: f64) -> Self {
        let mut gear_ratios = gear_set(18.0, 5.22, 8);
        // Seventh must reach its shift lights before high-wing drag balances
        // engine power. Keep eighth's ratio for the low-drag/DRS top speed.
        // Fifth to seventh are spaced evenly from fourth so no upshift comes
        // early: a short step pulls the power crossover toward the peak.
        // The automatic box may shift first at its 98.5% rev-limit reserve.
        let seventh: f64 = 6.15;
        let step = (gear_ratios[3] / seventh).powf(1.0 / 3.0);
        for gear in 4..7 {
            gear_ratios[gear] = gear_ratios[gear - 1] / step;
        }
        Self {
            name: "GEN22".to_string(),
            // Race trim: the 798 kg minimum with driver plus a race-average fuel load.
            mass: 850.0,
            yaw_inertia: 1150.0,
            cg_height: 0.27,
            front_weight: 0.455,
            wheels,
            length,
            width,
            engine: EngineSpec {
                // Wheel power with a race-average ERS deployment, not a qualifying peak.
                max_power: 640_000.0,
                peak_power_rpm: 12_400.0,
                rev_limit: 13_500.0,
                idle_rpm: 4_500.0,
                gear_ratios,
                reverse_ratio: 24.0,
                upshift_time: 0.035,
                downshift_time: 0.06,
            },
            aero: AeroSpec {
                // Ground-effect floor: ~4x weight in downforce at 300 km/h,
                // enough to take Eau Rouge-Raidillon flat on warm tyres and default wings.
                front_lift_area: 2.75,
                rear_lift_area: 3.55,
                front_wing_lift: 0.15,
                rear_wing_lift: 0.2,
                drag_area: 0.98,
                front_wing_drag: 0.022,
                rear_wing_drag: 0.042,
                // About 10% of the car's drag: roughly +12 km/h at the end of Kemmel.
                drs_drag: 0.13,
                drs_lift: 0.57,
                active: None,
            },
            tyre_friction: 1.72,
            peak_slip_angle: 0.095,
            rear_grip: 1.1,
            max_brake_force: 52_000.0,
            brake_bias: 0.57,
            steer_lock: 0.36,
            hybrid: None,
        }
    }

    /// 2026 rules: 768 kg minimum, smaller and with less downforce than a
    /// 2022 car (about 17% here; 30% was the FIA's starting target and made
    /// the car 8 s a lap slower at Spa in `tests/era_probe.rs`). The ICE gives roughly half the power; the MGU-K the
    /// rest, limited by the battery. Wings switch between corner mode (the
    /// coefficients below) and straight mode by themselves.
    pub fn gen26(wheels: [WheelSpec; 4], length: f64, width: f64) -> Self {
        let mut car = Self::gen22(wheels, length, width);
        car.name = "GEN26".to_string();
        // 768 kg minimum with driver plus a race-average fuel load.
        car.mass = 805.0;
        car.yaw_inertia = 1080.0;
        car.cg_height = 0.27;
        car.front_weight = 0.455;
        // Wheel power from the V6 alone; the MGU-K adds up to 350 kW.
        car.engine.max_power = 390_000.0;
        car.aero = AeroSpec {
            front_lift_area: 2.3,
            rear_lift_area: 2.95,
            front_wing_lift: 0.13,
            rear_wing_lift: 0.17,
            drag_area: 0.86,
            front_wing_drag: 0.02,
            rear_wing_drag: 0.04,
            drs_drag: 0.0,
            drs_lift: 0.0,
            active: Some(crate::hybrid::ActiveAeroSpec {
                drag: 0.40,
                front_lift: 0.9,
                rear_lift: 1.5,
            }),
        };
        // Narrower tyres.
        car.tyre_friction = 1.70;
        car.max_brake_force = 50_000.0;
        car.hybrid = Some(gen26_hybrid());
        car
    }

    /// Mahindra Thar Roxx-style SUV for drift mode: rear drive, road tyres,
    /// a tall body and no downforce. Tuned to hold a power slide on throttle.
    pub fn thar_with(geometry: &CarGeometry) -> Self {
        Self::thar(geometry.wheels, geometry.length, geometry.width)
    }

    pub fn thar(wheels: [WheelSpec; 4], length: f64, width: f64) -> Self {
        Self {
            name: "THAR".to_string(),
            // A drift build: lighter and far stronger than the 150 kW road car,
            // which cannot keep its rear tyres spinning once moving.
            mass: 1_700.0,
            // A box of 4.4 x 1.9 m: m (L^2 + W^2) / 12.
            yaw_inertia: 3_400.0,
            cg_height: 0.62,
            front_weight: 0.54,
            wheels,
            length,
            width,
            engine: EngineSpec {
                max_power: 260_000.0,
                peak_power_rpm: 5_000.0,
                rev_limit: 6_200.0,
                idle_rpm: 850.0,
                gear_ratios: gear_set(15.5, 4.2, 6),
                reverse_ratio: 16.0,
                upshift_time: 0.18,
                downshift_time: 0.2,
            },
            aero: AeroSpec {
                front_lift_area: 0.0,
                rear_lift_area: 0.0,
                front_wing_lift: 0.0,
                rear_wing_lift: 0.0,
                drag_area: 1.25,
                front_wing_drag: 0.0,
                rear_wing_drag: 0.0,
                drs_drag: 0.0,
                drs_lift: 0.0,
                active: None,
            },
            tyre_friction: 1.0,
            peak_slip_angle: 0.14,
            // Same tyres all round: no wider rears to hold the slide back.
            rear_grip: 1.0,
            max_brake_force: 19_000.0,
            brake_bias: 0.66,
            // A road car's lock: enough to catch a big slide.
            steer_lock: 0.65,
            hybrid: None,
        }
    }

    /// Red Bull RB6-style 2010 V8 car: lighter, screaming V8, high downforce.
    pub fn rb6(wheels: [WheelSpec; 4], length: f64, width: f64) -> Self {
        Self {
            name: "RB6".to_string(),
            mass: 720.0,
            yaw_inertia: 1000.0,
            cg_height: 0.28,
            front_weight: 0.46,
            wheels,
            length,
            width,
            engine: EngineSpec {
                max_power: 570_000.0,
                peak_power_rpm: 17_200.0,
                rev_limit: 18_000.0,
                idle_rpm: 5_000.0,
                gear_ratios: gear_set(25.5, 6.7, 7),
                reverse_ratio: 30.0,
                upshift_time: 0.045,
                downshift_time: 0.07,
            },
            aero: AeroSpec {
                front_lift_area: 1.35,
                rear_lift_area: 1.75,
                front_wing_lift: 0.12,
                rear_wing_lift: 0.16,
                drag_area: 0.9,
                front_wing_drag: 0.022,
                rear_wing_drag: 0.042,
                // DRS arrived in 2011.
                drs_drag: 0.0,
                drs_lift: 0.0,
                active: None,
            },
            tyre_friction: 1.75,
            peak_slip_angle: 0.09,
            rear_grip: 1.1,
            max_brake_force: 48_000.0,
            brake_bias: 0.56,
            steer_lock: 0.36,
            hybrid: None,
        }
    }
}

/// The 2026 battery and MGU-K.
pub fn gen26_hybrid() -> crate::hybrid::HybridSpec {
    crate::hybrid::HybridSpec {
        mguk_power: 350_000.0,
        corner_power: 250_000.0,
        taper_start: 290.0 / 3.6,
        taper_end: 355.0 / 3.6,
        overtake_taper_start: 337.0 / 3.6,
        capacity: 4.0e6,
        lap_harvest: 7.0e6,
        regen_power: 350_000.0,
        coast_power: 250_000.0,
        clip_power: 250_000.0,
        overtake_energy: 0.5e6,
        reserve: 0.35,
        full_deploy: 0.75,
    }
}

/// Overall ratios from `first` to `top`, spaced so each gear adds a similar
/// slice of road speed, the way race gearboxes are stacked: low gears are not
/// bunched together and the top gears are not left with big rpm drops.
fn gear_set(first: f64, top: f64, gears: usize) -> Vec<f64> {
    (0..gears)
        .map(|index| {
            let t = (index as f64 / (gears - 1) as f64).powf(0.9);
            first / (1.0 + (first / top - 1.0) * t)
        })
        .collect()
}

#[cfg(test)]
pub(crate) fn test_wheels() -> [WheelSpec; 4] {
    let wheel = |x: f64, z: f64, radius: f64| WheelSpec {
        position: DVec3::new(x, radius, z),
        radius,
        width: 0.36,
    };
    [
        wheel(0.77, 1.7, 0.355),
        wheel(-0.77, 1.7, 0.355),
        wheel(0.74, -1.7, 0.355),
        wheel(-0.74, -1.7, 0.355),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steering_has_one_turn_centre_and_mirrors_right_to_left() {
        let spec = CarSpec::gen22(test_wheels(), 5.4, 1.9);
        for rack in [-0.36_f64, 0.02, 0.36] {
            for i in 0..2 {
                let angle = spec.wheel_steer(i, rack, 0.);
                let radius = spec.wheels[i].position.x + spec.wheelbase() / angle.tan();
                assert!((radius - spec.wheelbase() / rack.tan()).abs() < 1e-9);
                assert_eq!(angle, -spec.wheel_steer(1 - i, -rack, 0.));
                assert_eq!(spec.wheel_steer(i, 0., 0.), 0.);
                assert_eq!(spec.wheel_steer(i + 2, rack, 0.), 0.);
            }
        }
    }

    #[test]
    fn geometry_tolerates_modern_rig_metadata() {
        let wheel = serde_json::json!({"centre":[0.8,0.36,1.8],"radius":0.36,"width":0.36});
        let rear = serde_json::json!({"centre":[0.8,0.36,-1.8],"radius":0.36,"width":0.36});
        let json = serde_json::json!({"wheels":{"fl":wheel,"fr":wheel,"rl":rear,"rr":rear},"extents":{"min":[-1.,0.,-2.8],"max":[1.,1.2,2.8]},"cockpit_eye":[0.,1.,-0.2],"drs":{"open_angle":-0.3},"steering_wheel":{"axis":[0.,0.,1.]},"faces":[]});
        let geometry = CarGeometry::from_json(&serde_json::to_vec(&json).unwrap()).unwrap();
        let spec = CarSpec::gen22_with(&geometry);
        assert_eq!(spec.name, "GEN22");
        assert_eq!(spec.mass, 850.);
        assert!((spec.wheelbase() - 3.6).abs() < 1e-9);
    }

    #[test]
    fn wings_trade_downforce_for_drag() {
        let spec = CarSpec::gen22(test_wheels(), 5.4, 1.9);
        let low = Setup {
            front_wing: 1.0,
            rear_wing: 1.0,
            ..Setup::default()
        };
        let high = Setup {
            front_wing: 9.0,
            rear_wing: 9.0,
            ..Setup::default()
        };
        let lift = |s: &Setup| s.front_lift_area(&spec.aero) + s.rear_lift_area(&spec.aero);
        assert!(lift(&high) > lift(&low) * 1.4);
        assert!(high.drag_area(&spec.aero) > low.drag_area(&spec.aero) * 1.2);
    }

    #[test]
    fn gears_are_monotonic() {
        let ratios = gear_set(18.0, 5.22, 8);
        assert_eq!(ratios.len(), 8);
        assert!(ratios.windows(2).all(|pair| pair[0] > pair[1]));
        assert!((ratios[0] - 18.0).abs() < 1e-9);
        assert!((ratios[7] - 5.22).abs() < 1e-9);
        // Each gear adds a similar slice of road speed (speed ∝ 1/ratio), so
        // the low gears are not bunched together.
        let steps: Vec<f64> = ratios.windows(2).map(|p| 1.0 / p[1] - 1.0 / p[0]).collect();
        let (min, max) = steps
            .iter()
            .fold((f64::MAX, 0.0_f64), |(a, b), &x| (a.min(x), b.max(x)));
        assert!(max < min * 1.5, "{steps:?}");
    }
}

#[cfg(test)]
mod gear_spacing {
    use super::*;
    use crate::car::powertrain::Powertrain;

    #[test]
    fn gen22_upshifts_near_the_limiter_in_every_gear() {
        let spec = CarSpec::gen22(test_wheels(), 5.4, 1.9);
        let ratios = &spec.engine.gear_ratios;
        for gear in 1..ratios.len() {
            let mut shifted = None;
            for rpm in (10_000..13_501).step_by(5) {
                let mut box_state = Powertrain::new(&spec.engine);
                box_state.gear = gear as i32;
                box_state.rpm = rpm as f64;
                let radius = spec.wheels[2].radius;
                let speed = rpm as f64 * std::f64::consts::TAU * radius / (60. * ratios[gear - 1]);
                box_state.auto_shift(&spec.engine, speed, radius, 1., 0.);
                if box_state.gear > gear as i32 {
                    shifted = Some(rpm);
                    break;
                }
            }
            let rpm = shifted.expect("automatic gearbox must shift before the limiter");
            assert!(
                (12_950..=13_305).contains(&rpm),
                "gear {gear} upshifts at {rpm} rpm"
            );
        }
    }
}
