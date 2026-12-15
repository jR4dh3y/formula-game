//! 2026-regulation car systems: automatic active aerodynamics and a battery
//! that drives the MGU-K, with a driver-triggered overtake mode replacing DRS.
//!
//! Active aero opens both wings into a low-drag straight mode inside the
//! circuit's straight-mode zones and closes them for braking, lifting or
//! cornering load. The battery deploys up to the MGU-K's power, tapered away
//! at very high speed, and recharges under braking and when off the throttle.
//! The car's DRS button becomes the overtake button: within a second of the
//! car ahead it can unlock a higher speed curve and more recharge headroom.
//! Boost raises driver demand using the same stored energy.

use serde::{Deserialize, Serialize};

/// Seconds for the wing elements to move between modes.
pub const AERO_ACTUATION: f64 = 0.3;
/// Lateral acceleration (m/s²) above which straight mode closes, and below
/// which it may reopen. A flat kink stays open; a real corner closes it.
const AERO_CLOSE_LATERAL: f64 = 20.0;
const AERO_OPEN_LATERAL: f64 = 12.0;
/// Below this the car is not on a straight worth opening for.
const AERO_MIN_SPEED: f64 = 120.0 / 3.6;

/// Energy store and MGU-K, per car.
#[derive(Clone, Debug, PartialEq)]
pub struct HybridSpec {
    /// DC power limits in watts.
    pub mguk_power: f64,
    pub corner_power: f64,
    /// Usable battery window, J.
    pub capacity: f64,
    /// Most energy that may be recovered in one lap, J.
    pub lap_harvest: f64,
    /// Regenerative braking limit, W.
    pub regen_power: f64,
    /// Harvest off the throttle (ICE-driven part-load charging), W.
    pub coast_power: f64,
    /// Super clipping: at full throttle above 290 km/h in normal mode the
    /// MGU-K turns generator, taking up to this much of the engine's power
    /// to recharge, scaled toward the top of the taper, W.
    pub clip_power: f64,
    /// Additional recovery permitted with Overtake, J.
    pub extra_recovery: f64,
    /// Battery share below which the control unit stops deploying in normal
    /// mode, and above which it deploys in full. In between deployment is
    /// scaled, so normal driving settles where deployment matches harvest.
    pub reserve: f64,
    pub full_deploy: f64,
}

impl HybridSpec {
    /// FIA C5.2.8, including the alternative curve in designated sectors.
    pub fn power_limit(&self, speed: f64, overtake: bool, reduced: bool) -> f64 {
        let v = speed * 3.6;
        let kw = if overtake && !reduced {
            7100. - 20. * v
        } else {
            (1800. - 5. * v).min(6900. - 20. * v)
        };
        (kw * 1000.).clamp(
            0.,
            if reduced {
                self.corner_power
            } else {
                self.mguk_power
            },
        )
    }
}

/// The converted centreline length differs slightly from FIA lap distance.
pub(crate) fn spa_metres(track: &crate::Track, s: f64) -> Option<f64> {
    (track.name == "Spa-Francorchamps").then(|| track.wrap(s) * 7004. / track.length)
}

/// Moving wing elements and how much they change the car in straight mode.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveAeroSpec {
    /// CdA removed with the wings fully in straight mode.
    pub drag: f64,
    /// Front and rear ClA removed with the wings fully in straight mode.
    pub front_lift: f64,
    pub rear_lift: f64,
}

/// Active aerodynamics state. The race sets `allowed` inside straight-mode
/// zones; the car decides when to open and close.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveAero {
    pub allowed: bool,
    /// Commanded straight mode.
    pub straight: bool,
    /// Element position, 0 corner mode to 1 straight mode.
    pub position: f64,
}

impl ActiveAero {
    pub(crate) fn update(&mut self, throttle: f64, brake: f64, lateral: f64, speed: f64, dt: f64) {
        let lateral = lateral.abs();
        let close = !self.allowed
            || brake > 0.02
            || throttle < 0.8
            || speed < AERO_MIN_SPEED
            || lateral > AERO_CLOSE_LATERAL;
        if close {
            self.straight = false;
        } else if lateral < AERO_OPEN_LATERAL {
            self.straight = true;
        }
        let target = if self.straight { 1.0 } else { 0.0 };
        let rate = dt / AERO_ACTUATION;
        self.position += (target - self.position).clamp(-rate, rate);
    }
}

/// What the battery is doing this tick, for the HUD.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeployMode {
    #[default]
    Normal,
    Boost,
    Overtake,
    /// Driver-selected recharge: no deployment, and the MGU-K clips the
    /// engine at full throttle from `HARVEST_MIN_SPEED`. Ends when full.
    Harvest,
}

/// Harvest mode clips the engine above this road speed, m/s.
pub const HARVEST_MIN_SPEED: f64 = 120.0 / 3.6;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    /// Stored energy, J.
    pub energy: f64,
    /// Boost demand ceiling latched on the button edge, W.
    boost_limit: f64,
    pub mode: DeployMode,
    /// Power this tick, W: positive deploying, negative harvesting.
    pub power: f64,
    /// Energy recovered since the start of the lap, J.
    pub lap_harvest: f64,
    /// Button level last tick, so a held or repeated request acts once.
    button: bool,
    #[serde(default)]
    harvest_button: bool,
    pub overtake_active: bool,
    /// Full-throttle generation taking power from the drive axle.
    pub clipping: bool,
}

/// Inputs to one battery tick.
pub(crate) struct BatteryTick {
    pub button: bool,
    /// The harvest-mode toggle.
    pub harvest_button: bool,
    /// The race grants overtake mode here (earned and inside the zone).
    pub overtake_available: bool,
    /// Engage overtake mode as soon as it is available.
    pub auto_overtake: bool,
    pub throttle: f64,
    pub brake: f64,
    pub speed: f64,
    pub reduced_power: bool,
    /// Engine power available for clipping, zero while shifting.
    pub drive_power: f64,
    pub dt: f64,
}

impl Battery {
    pub(crate) fn harvest_held(&self) -> bool {
        self.harvest_button
    }

    pub(crate) fn recover(&mut self) {
        self.mode = DeployMode::Normal;
        self.boost_limit = 0.;
        self.overtake_active = false;
        self.clipping = false;
        self.power = 0.0;
    }

    pub fn full(spec: &HybridSpec) -> Self {
        Self {
            energy: spec.capacity,
            ..Self::default()
        }
    }

    pub fn charge(&self, spec: &HybridSpec) -> f64 {
        (self.energy / spec.capacity).clamp(0.0, 1.0)
    }

    pub fn overtake_ready(&self, available: bool) -> bool {
        available && !self.overtake_active
    }

    pub(crate) fn reset_overtake_window(&mut self) {
        self.overtake_active = false;
        if self.mode == DeployMode::Overtake {
            self.mode = DeployMode::Normal;
        }
    }

    pub fn recovery_limit(&self, spec: &HybridSpec) -> f64 {
        spec.lap_harvest
            + if self.overtake_active {
                spec.extra_recovery
            } else {
                0.
            }
    }

    /// Account for energy once, including the final partial tick at either limit.
    pub(crate) fn regenerate(&mut self, spec: &HybridSpec, watts: f64, dt: f64) -> f64 {
        let room = (spec.capacity - self.energy)
            .min(self.recovery_limit(spec) - self.lap_harvest)
            .max(0.);
        let stored = (watts.clamp(0., spec.regen_power) * dt).min(room);
        self.energy += stored;
        self.lap_harvest += stored;
        self.power = -stored / dt;
        if self.mode == DeployMode::Harvest && stored >= room {
            self.mode = if self.overtake_active {
                DeployMode::Overtake
            } else {
                DeployMode::Normal
            };
        }
        stored / dt
    }

    pub fn new_lap(&mut self) {
        self.lap_harvest = 0.0;
    }

    /// Advances one tick; returns the electric drive power at the wheels, W,
    /// negative while super clipping.
    pub(crate) fn update(&mut self, spec: &HybridSpec, tick: &BatteryTick) -> f64 {
        let press = tick.button && !self.button;
        self.button = tick.button;
        let harvest_press = tick.harvest_button && !self.harvest_button;
        self.harvest_button = tick.harvest_button;
        if !tick.overtake_available {
            self.reset_overtake_window();
        }
        let engage = self.overtake_ready(tick.overtake_available)
            && (press
                || tick.auto_overtake
                    && tick.drive_power > 0.
                    && tick.throttle > 0.05
                    && tick.brake == 0.
                    && self.mode != DeployMode::Harvest);
        self.overtake_active |= engage;
        let managed = if self.overtake_active {
            DeployMode::Overtake
        } else {
            DeployMode::Normal
        };
        if harvest_press {
            self.mode = if self.mode == DeployMode::Harvest {
                managed
            } else {
                DeployMode::Harvest
            };
        } else if engage {
            self.mode = managed;
        } else if press {
            self.mode = if self.mode == DeployMode::Boost {
                managed
            } else {
                self.boost_limit = self.power.max(150_000.);
                DeployMode::Boost
            };
        }

        let was_clipping = self.clipping;
        self.clipping = false;
        self.power = 0.;
        // Blended braking is credited after rear ABS and wheel lock are known.
        if tick.brake > 0. {
            if self.mode == DeployMode::Boost {
                self.mode = managed;
            }
            return 0.;
        }
        if tick.throttle == 0. && tick.speed > 15. {
            self.regenerate(spec, spec.coast_power, tick.dt);
            return 0.;
        }
        if tick.drive_power <= 0. {
            return 0.;
        }
        let charge = self.charge(spec);
        // Hysteresis avoids switching drive and generation every other tick.
        let start = if was_clipping { 290. } else { 295. };
        let target = if was_clipping {
            spec.full_deploy
        } else {
            spec.full_deploy - 0.05
        };
        let clip = match self.mode {
            DeployMode::Normal if charge < target && tick.speed * 3.6 > start => {
                spec.clip_power * ((tick.speed * 3.6 - 290.) / 55.).clamp(0., 1.)
            }
            DeployMode::Harvest if tick.speed > HARVEST_MIN_SPEED => spec.clip_power,
            _ => 0.,
        };
        if tick.throttle >= 0.99 && clip > 0. {
            let recovered = self.regenerate(spec, clip.min(tick.drive_power), tick.dt);
            if recovered > 0. {
                self.clipping = true;
                return -recovered;
            }
        }
        let limit = spec.power_limit(tick.speed, self.overtake_active, tick.reduced_power);
        let level = ((charge - spec.reserve) / (spec.full_deploy - spec.reserve)).clamp(0., 1.);
        let demand = match self.mode {
            DeployMode::Normal | DeployMode::Overtake => limit * level,
            DeployMode::Boost => limit.min(self.boost_limit).max(limit * level),
            DeployMode::Harvest => 0.,
        };
        self.power = (demand * tick.throttle).min(self.energy / tick.dt);
        self.energy = (self.energy - self.power * tick.dt).max(0.);
        if self.mode == DeployMode::Boost && self.energy <= 1. {
            self.mode = managed;
        }
        self.power
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> HybridSpec {
        crate::car::spec::gen26_hybrid()
    }

    fn tick(button: bool, available: bool, throttle: f64, brake: f64, speed: f64) -> BatteryTick {
        BatteryTick {
            button,
            harvest_button: false,
            overtake_available: available,
            auto_overtake: false,
            throttle,
            brake,
            speed,
            reduced_power: false,
            drive_power: 390_000.,
            dt: 1.0 / 360.0,
        }
    }

    #[test]
    fn fia_power_curves_and_reduced_sector() {
        for (v, normal, pass) in [
            (290., 350., 350.),
            (330., 150., 350.),
            (337.5, 112.5, 350.),
            (340., 100., 300.),
            (345., 0., 200.),
            (355., 0., 0.),
        ] {
            for (active, kw) in [(false, normal), (true, pass)] {
                assert!((spec().power_limit(v / 3.6, active, false) - kw * 1000.).abs() < 0.01);
                assert!(
                    (spec().power_limit(v / 3.6, active, true) - normal.min(250.) * 1000.).abs()
                        < 0.01
                );
            }
        }
    }

    #[test]
    fn button_toggles_boost_and_braking_cancels_it() {
        let spec = spec();
        let mut battery = Battery::full(&spec);
        battery.update(&spec, &tick(true, false, 1.0, 0.0, 60.0));
        assert_eq!(battery.mode, DeployMode::Boost);
        // Holding the button does not toggle again.
        battery.update(&spec, &tick(true, false, 1.0, 0.0, 60.0));
        assert_eq!(battery.mode, DeployMode::Boost);
        battery.update(&spec, &tick(false, false, 1.0, 0.0, 60.0));
        battery.update(&spec, &tick(true, false, 1.0, 0.0, 60.0));
        assert_eq!(battery.mode, DeployMode::Normal);
        battery.update(&spec, &tick(false, false, 1.0, 0.0, 60.0));
        battery.update(&spec, &tick(true, false, 1.0, 0.0, 60.0));
        battery.update(&spec, &tick(false, false, 0.0, 0.6, 60.0));
        assert_eq!(battery.mode, DeployMode::Normal);
    }

    #[test]
    fn boost_deploys_more_than_normal_at_low_charge() {
        let spec = spec();
        let mut normal = Battery::full(&spec);
        normal.energy = spec.capacity * 0.3;
        let mut boost = normal;
        let p_normal = normal.update(&spec, &tick(false, false, 1.0, 0.0, 60.0));
        let p_boost = boost.update(&spec, &tick(true, false, 1.0, 0.0, 60.0));
        assert!(p_boost > p_normal * 1.2, "{p_boost} {p_normal}");
        assert_eq!(p_boost, 150_000.);
    }

    #[test]
    fn overtake_changes_recovery_headroom_without_creating_energy() {
        let spec = spec();
        let mut battery = Battery::full(&spec);
        battery.energy = 0.;
        battery.lap_harvest = 8.5e6;
        assert_eq!(battery.regenerate(&spec, 350_000., 1.), 0.);
        assert_eq!(battery.update(&spec, &tick(true, true, 1., 0., 90.)), 0.);
        assert_eq!(battery.energy, 0.);
        assert_eq!(battery.regenerate(&spec, 400_000., 1.), 350_000.);
        assert_eq!(battery.regenerate(&spec, 350_000., 1.), 150_000.);
        assert_eq!(battery.lap_harvest, 9e6);
        battery.update(&spec, &tick(false, false, 1., 0., 90.));
        assert_eq!(battery.mode, DeployMode::Normal);
        assert_eq!(battery.regenerate(&spec, 350_000., 1.), 0.);
    }

    #[test]
    fn automatic_overtake_waits_for_drive_power() {
        let spec = spec();
        let mut battery = Battery::full(&spec);
        let mut input = tick(false, true, 0., 1., 50.);
        input.auto_overtake = true;
        battery.update(&spec, &input);
        assert!(battery.overtake_ready(true));
        input.brake = 0.;
        input.throttle = 1.;
        input.drive_power = 0.;
        battery.update(&spec, &input);
        assert!(battery.overtake_ready(true));
        input.drive_power = 390_000.;
        battery.update(&spec, &input);
        assert_eq!(battery.mode, DeployMode::Overtake);
    }

    #[test]
    fn harvest_mode_recharges_at_full_throttle_and_ends_when_full() {
        let spec = spec();
        let mut battery = Battery::full(&spec);
        battery.energy = spec.capacity * 0.1;
        let mut press = tick(false, false, 1.0, 0.0, 70.0);
        press.harvest_button = true;
        battery.update(&spec, &press);
        assert_eq!(battery.mode, DeployMode::Harvest);
        let mut electric = 0.0;
        for _ in 0..360 * 5 {
            electric = battery.update(&spec, &tick(false, false, 1.0, 0.0, 70.0));
        }
        assert!(electric < -spec.clip_power * 0.99, "clipping: {electric}");
        assert!(battery.charge(&spec) > 0.4, "{}", battery.charge(&spec));
        for _ in 0..360 * 30 {
            battery.update(&spec, &tick(false, false, 1.0, 0.0, 70.0));
        }
        assert_eq!(battery.mode, DeployMode::Normal);
        // The toggle switches it off again too.
        battery.energy = spec.capacity * 0.5;
        battery.update(&spec, &press);
        battery.update(&spec, &tick(false, false, 1.0, 0.0, 70.0));
        battery.update(&spec, &press);
        assert_eq!(battery.mode, DeployMode::Normal);
    }

    #[test]
    fn clipping_trades_drive_for_charge_and_stops_at_lap_limit() {
        let spec = spec();
        let mut battery = Battery::full(&spec);
        battery.energy *= 0.5;
        let input = tick(false, false, 1., 0., 90.);
        let before = battery.energy;
        let power = battery.update(&spec, &input);
        assert!(power < 0. && battery.clipping);
        assert_eq!(battery.energy, before - power * input.dt);
        battery.lap_harvest = spec.lap_harvest;
        assert!(battery.update(&spec, &input) > 0.);
        battery.new_lap();
        assert_eq!(battery.lap_harvest, 0.);
    }

    #[test]
    fn active_aero_opens_on_a_straight_and_closes_for_braking_or_a_corner() {
        let mut aero = ActiveAero {
            allowed: true,
            ..ActiveAero::default()
        };
        let dt = 1.0 / 360.0;
        for _ in 0..360 {
            aero.update(1.0, 0.0, 2.0, 80.0, dt);
        }
        assert_eq!(aero.position, 1.0);
        aero.update(0.0, 0.5, 2.0, 80.0, dt);
        assert!(!aero.straight);
        let mut aero = ActiveAero {
            allowed: true,
            ..ActiveAero::default()
        };
        aero.update(1.0, 0.0, 25.0, 80.0, dt);
        assert!(!aero.straight);
        aero.allowed = false;
        aero.update(1.0, 0.0, 0.0, 80.0, dt);
        assert!(!aero.straight);
    }
}
