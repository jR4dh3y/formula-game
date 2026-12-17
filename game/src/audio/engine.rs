//! Crank, combustion, drivetrain and intake for one car. The exhaust combines
//! order-tracked grains with live pressure pulses through unequal headers.
//! Ignition, load and gear events drive both at the same angular velocity.

use super::dsp::{saturate, smoothing, smoothstep, Biquad, Noise, OnePole, Oscillator, Pipe, RATE};
use super::grains::Exhaust;
use serde::{Deserialize, Serialize};

/// The engine sound the player picks in settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineChoice {
    /// The real power unit of the selected car.
    #[default]
    MatchCar,
    V6Hybrid,
    V8,
    V10,
    V12,
}

impl EngineChoice {
    pub const ALL: [Self; 5] = [
        Self::MatchCar,
        Self::V6Hybrid,
        Self::V8,
        Self::V10,
        Self::V12,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::MatchCar => "Match the car",
            Self::V6Hybrid => "1.6 V6 turbo hybrid",
            Self::V8 => "2.4 V8",
            Self::V10 => "3.0 V10",
            Self::V12 => "3.0 V12",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::MatchCar => "GEN26 uses the 1.6 V6 turbo hybrid.",
            Self::V6Hybrid => {
                "2026 V6 with exhaust pulses, turbo spool and MGU-K deployment and recovery."
            }
            Self::V8 => "2013 flat-plane V8",
            Self::V10 => "2004 Ferrari F2004",
            Self::V12 => "1995 Ferrari 412 T2",
        }
    }
    pub fn resolve(self, car: &str) -> Kind {
        match self {
            Self::MatchCar if car == "gen22" || car == "gen26" => Kind::V6Hybrid,
            Self::MatchCar => Kind::V8,
            Self::V6Hybrid => Kind::V6Hybrid,
            Self::V8 => Kind::V8,
            Self::V10 => Kind::V10,
            Self::V12 => Kind::V12,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    V6Hybrid = 0,
    V8 = 1,
    V12 = 2,
    V10 = 3,
}

impl Kind {
    pub fn from_index(index: u32) -> Self {
        match index {
            0 => Self::V6Hybrid,
            2 => Self::V12,
            3 => Self::V10,
            _ => Self::V8,
        }
    }
    fn profile(self) -> &'static Profile {
        match self {
            Self::V6Hybrid => &V6,
            Self::V8 => &V8,
            Self::V12 => &V12,
            Self::V10 => &V10,
        }
    }
}

pub const MAX_CYLINDERS: usize = 12;

struct Profile {
    cylinders: usize,
    /// The voice's own RPM range; the car's range is mapped onto it.
    idle_rpm: f32,
    limit_rpm: f32,
    /// Exhaust blowdown pulse at full load, crank degrees.
    pulse_degrees: f32,
    /// Fixed per-cylinder timing scatter from unequal header lengths, degrees.
    scatter_degrees: f32,
    /// Cycle-to-cycle combustion variation.
    jitter: f32,
    /// Turbulent gas noise riding on each pulse.
    rasp: f32,
    headers: [f32; 2],
    header_feedback: f32,
    tailpipe: f32,
    tail_feedback: f32,
    /// (Hz, Q, gain) body and silencer resonances.
    formants: [(f32, f32, f32); 4],
    bright_hz: f32,
    dull_hz: f32,
    airbox_hz: f32,
    /// Chance per overrun firing of an afterfire pop.
    crackle: f32,
    drive: f32,
    level: f32,
    upshift_cut: f32,
    turbo: bool,
}

const V8: Profile = Profile {
    cylinders: 8,
    idle_rpm: 5000.,
    limit_rpm: 18000.,
    pulse_degrees: 51.,
    scatter_degrees: 4.,
    jitter: 0.105,
    rasp: 0.30,
    headers: [0.72, 0.79],
    header_feedback: 0.26,
    tailpipe: 1.9,
    tail_feedback: 0.2,
    formants: [
        (850., 1.4, 0.5),
        (2300., 2., 0.45),
        (4200., 2.5, 0.22),
        (6500., 3., 0.1),
    ],
    bright_hz: 8800.,
    dull_hz: 3000.,
    airbox_hz: 480.,
    crackle: 0.003,
    drive: 1.8,
    level: 0.65,
    upshift_cut: 0.032,
    turbo: false,
};

const V10: Profile = Profile {
    cylinders: 10,
    idle_rpm: 4800.,
    limit_rpm: 18500.,
    pulse_degrees: 42.,
    scatter_degrees: 3.2,
    jitter: 0.096,
    rasp: 0.29,
    headers: [0.68, 0.75],
    header_feedback: 0.28,
    tailpipe: 1.58,
    tail_feedback: 0.22,
    formants: [
        (705., 1.4, 0.65),
        (1460., 1.6, 0.42),
        (2970., 2., 0.30),
        (4900., 2., 0.15),
    ],
    bright_hz: 9600.,
    dull_hz: 3100.,
    airbox_hz: 560.,
    crackle: 0.0025,
    drive: 1.68,
    level: 0.65,
    upshift_cut: 0.038,
    turbo: false,
};

const V12: Profile = Profile {
    cylinders: 12,
    idle_rpm: 4500.,
    limit_rpm: 17500.,
    pulse_degrees: 36.,
    scatter_degrees: 1.7,
    jitter: 0.065,
    rasp: 0.12,
    headers: [0.61, 0.66],
    header_feedback: 0.24,
    tailpipe: 1.4,
    tail_feedback: 0.18,
    formants: [
        (1100., 1.3, 0.45),
        (2900., 1.8, 0.5),
        (5200., 2.5, 0.28),
        (8000., 3., 0.1),
    ],
    bright_hz: 9600.,
    dull_hz: 3400.,
    airbox_hz: 620.,
    crackle: 0.0015,
    drive: 1.5,
    level: 0.65,
    upshift_cut: 0.034,
    turbo: false,
};

const V6: Profile = Profile {
    cylinders: 6,
    idle_rpm: 4500.,
    limit_rpm: 13500.,
    pulse_degrees: 54.,
    scatter_degrees: 6.,
    jitter: 0.18,
    rasp: 0.47,
    headers: [0.84, 1.02],
    header_feedback: 0.32,
    tailpipe: 2.05,
    tail_feedback: 0.19,
    formants: [
        (295., 1.25, 0.70),
        (640., 1.55, 0.50),
        (1510., 1.8, 0.38),
        (3250., 1.4, 0.20),
    ],
    bright_hz: 6750.,
    dull_hz: 3300.,
    airbox_hz: 440.,
    crackle: 0.002,
    drive: 2.15,
    level: 0.70,
    upshift_cut: 0.035,
    turbo: true,
};

/// What the simulation says the engine is doing, refreshed every control tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    /// 0 at idle, 1 at the rev limit.
    pub revs: f32,
    pub throttle: f32,
    pub brake: f32,
    /// Fraction of rated MGU-K power, negative during recovery.
    pub electric: f32,
    pub gear: i32,
    pub limiter: bool,
    /// 0 outside the car, 1 in the cockpit (airbox and chassis dominate).
    pub onboard: f32,
    /// Pitch factor from relative motion to the listener.
    pub doppler: f32,
}

impl Default for Control {
    fn default() -> Self {
        Self {
            revs: 0.,
            throttle: 0.,
            brake: 0.,
            electric: 0.,
            gear: 1,
            limiter: false,
            onboard: 0.,
            doppler: 1.,
        }
    }
}

/// Short selector click followed by a lower chassis knock as torque returns.
struct Shift {
    elapsed: f32,
    engagement: f32,
    strength: f32,
    click: Biquad,
    body: Biquad,
    noise: Noise,
}

impl Shift {
    fn new() -> Self {
        Self {
            elapsed: 1.,
            engagement: 0.,
            strength: 0.,
            click: Biquad::bandpass(2450., 1.15),
            body: Biquad::bandpass(142., 2.8),
            noise: Noise::new(0xD06C),
        }
    }

    fn trigger(&mut self, delay: f32, strength: f32) {
        self.elapsed = 0.;
        self.engagement = delay;
        self.strength = strength;
    }

    fn sample(&mut self) -> f32 {
        let t = self.elapsed;
        if t > 0.16 {
            return 0.;
        }
        self.elapsed += 1. / RATE;
        let click = smoothstep(0., 0.0015, t) * (1. - t / 0.012).max(0.).powi(2);
        let hit = (t - self.engagement).max(0.);
        let knock = (hit / 0.002).min(1.) * (1. - hit / 0.062).max(0.).powi(2);
        let n = self.noise.next();
        self.strength
            * (self.click.process(n * (click + 0.4 * knock)) * 0.38
                + self.body.process(n * knock) * 4.5)
    }
}

pub struct Voice {
    kind: Kind,
    profile: &'static Profile,
    pub control: Control,
    noise: Noise,
    cycle: f64,
    grains: Exhaust,
    ignition: f32,
    engagement: f32,
    combustion_roughness: OnePole,
    gearbox_body: Biquad,
    revs: f32,
    load: f32,
    onboard: f32,
    doppler: f32,
    offsets: [f32; MAX_CYLINDERS],
    /// Each combustion event has a slightly different blowdown duration.
    widths: [f32; MAX_CYLINDERS],
    combustion_speed: OnePole,
    gains: [f32; MAX_CYLINDERS],
    previous: [f32; MAX_CYLINDERS],
    amplitude: [f32; MAX_CYLINDERS],
    shift_cut: f32,
    limiter_phase: f32,
    limiter_cut: f32,
    blip: f32,
    overrun_bonus: f32,
    pop: f32,
    pop_bank: usize,
    pop_filter: OnePole,
    rasp_filter: Biquad,
    headers: [Pipe; 2],
    tailpipe: Pipe,
    formants: [Biquad; 4],
    tone: [OnePole; 2],
    dc: Biquad,
    airbox: Biquad,
    induction: Biquad,
    boost: f32,
    flutter: f32,
    flutter_clock: Oscillator,
    flutter_filter: Biquad,
    plenum: Biquad,
    whistle_hiss: Biquad,
    motor: [Oscillator; 2],
    motor_level: f32,
    last_throttle: f32,
    crank_weights: [f32; MAX_CYLINDERS],
    chassis: Biquad,
    bank_resonance: Biquad,
    turbine: OnePole,
    shift: Shift,
    gear_mesh: Oscillator,
}

impl Voice {
    pub fn new(kind: Kind, seed: u32) -> Self {
        let mut voice = Self {
            kind,
            profile: kind.profile(),
            control: Control::default(),
            noise: Noise::new(seed),
            cycle: 0.,
            grains: Exhaust::new(seed),
            ignition: 1.,
            engagement: 0.,
            combustion_roughness: OnePole::new(46.),
            gearbox_body: Biquad::bandpass(165., 1.7),
            revs: 0.,
            load: 0.,
            onboard: 0.,
            doppler: 1.,
            offsets: [0.; MAX_CYLINDERS],
            widths: [1.; MAX_CYLINDERS],
            combustion_speed: OnePole::new(25.),
            gains: [1.; MAX_CYLINDERS],
            previous: [0.; MAX_CYLINDERS],
            amplitude: [0.; MAX_CYLINDERS],
            shift_cut: 0.,
            limiter_phase: 0.,
            limiter_cut: 0.,
            blip: 0.,
            overrun_bonus: 0.,
            pop: 0.,
            pop_bank: 0,
            pop_filter: OnePole::new(2800.),
            rasp_filter: Biquad::highpass(1800., 0.7),
            headers: [Pipe::new(), Pipe::new()],
            tailpipe: Pipe::new(),
            formants: [Biquad::default(); 4],
            tone: [OnePole::default(); 2],
            dc: Biquad::highpass(28., 0.7),
            airbox: Biquad::default(),
            induction: Biquad::default(),
            boost: 0.,
            flutter: 0.,
            flutter_clock: Oscillator::default(),
            flutter_filter: Biquad::bandpass(1500., 1.2),
            plenum: Biquad::bandpass(138., 1.2),
            whistle_hiss: Biquad::bandpass(4000., 6.),
            motor: [Oscillator::default(); 2],
            motor_level: 0.,
            last_throttle: 0.,
            crank_weights: [0.; MAX_CYLINDERS],
            chassis: Biquad::bandpass(260., 1.1),
            bank_resonance: Biquad::bandpass(292., 1.35),
            turbine: OnePole::new(1700.),
            shift: Shift::new(),
            gear_mesh: Oscillator::default(),
        };
        voice.configure(kind);
        voice
    }

    #[cfg(test)]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Switch engine layout. Buffers are reused, so this never allocates.
    pub fn configure(&mut self, kind: Kind) {
        let profile = kind.profile();
        self.motor_level = 0.;
        self.limiter_phase = 0.;
        self.limiter_cut = 0.;
        self.boost = 0.;
        self.flutter = 0.;
        self.shift.elapsed = 1.;
        self.engagement = 0.;
        self.blip = 0.;
        self.shift_cut = 0.;
        self.pop = 0.;
        self.ignition = 1.;
        self.kind = kind;
        self.profile = profile;
        // Deterministic per-layout scatter so an engine always sounds like itself.
        let mut scatter = Noise::new(0x9E37_79B9 ^ ((kind as u32 + 1) * 7919));
        let interval = 1. / profile.cylinders as f32;
        for cylinder in 0..MAX_CYLINDERS {
            self.offsets[cylinder] =
                cylinder as f32 * interval + scatter.next() * profile.scatter_degrees / 720.;
            // Project each firing onto the crank's first order. A four-stroke
            // cycle covers two revolutions. Precompute the load direction here.
            self.crank_weights[cylinder] =
                (std::f32::consts::TAU * 2. * self.offsets[cylinder]).cos();
            self.gains[cylinder] = 1. + 0.22 * scatter.next();
            self.widths[cylinder] = 1.;
            self.amplitude[cylinder] = 0.;
        }
        for (pipe, length) in self.headers.iter_mut().zip(profile.headers) {
            pipe.configure(length, profile.header_feedback, 8000.);
        }
        self.tailpipe
            .configure(profile.tailpipe, profile.tail_feedback, 5000.);
        for (filter, (frequency, q, _)) in self.formants.iter_mut().zip(profile.formants) {
            filter.retune(Biquad::bandpass(frequency, q));
        }
        // Each exhaust bank fires at half the combined firing frequency.
        let (frequency, q) = match kind {
            Kind::V6Hybrid => (292., 1.35),
            Kind::V8 => (480., 1.05),
            Kind::V10 => (690., 1.2),
            Kind::V12 => (790., 1.45),
        };
        self.bank_resonance.retune(Biquad::bandpass(frequency, q));
        let plenum = match kind {
            Kind::V6Hybrid => 138.,
            Kind::V8 => 174.,
            Kind::V10 => 190.,
            Kind::V12 => 208.,
        };
        self.plenum.retune(Biquad::bandpass(plenum, 1.2));
        self.airbox.retune(Biquad::bandpass(profile.airbox_hz, 0.9));
        self.induction
            .retune(Biquad::bandpass(profile.airbox_hz * 2.6, 1.4));
    }

    /// Apply the latest control values; call once per control tick.
    pub fn update_control(&mut self, control: Control) {
        if self.control.gear != control.gear && control.gear > 0 && self.control.gear > 0 {
            let down = control.gear < self.control.gear;
            self.shift.trigger(
                if down { 0.06 } else { self.profile.upshift_cut },
                0.25 + 0.48 * self.revs.clamp(0., 1.),
            );
            if down {
                self.blip = 1.;
                self.overrun_bonus = 1.;
            } else {
                self.shift_cut = self.profile.upshift_cut;
                self.blip = 0.;
            }
        }
        if self.profile.turbo {
            // Lifting off a loaded turbo makes the compressor chatter briefly.
            if self.boost > 0.4 && self.last_throttle - control.throttle > 0.3 {
                self.flutter = self.boost;
            }
            let shaft = 0.25 + 0.55 * self.boost + 0.2 * self.revs;
            self.whistle_hiss
                .retune(Biquad::bandpass(2000. + 5600. * shaft, 5.));
        }
        self.last_throttle = control.throttle;
        self.control = control;
    }

    fn rpm(&self) -> f32 {
        let p = self.profile;
        p.idle_rpm + self.revs.max(0.) * (p.limit_rpm - p.idle_rpm)
    }

    fn fire(&mut self, cylinder: usize) {
        let p = self.profile;
        let n = self.noise.next();
        let mut amplitude = (0.3 + 0.7 * self.load)
            * self.gains[cylinder]
            * (1. + p.jitter * (1.6 - self.load) * n);
        let overrun = (1. - self.load) * smoothstep(0.2, 0.6, self.revs);
        let pop_chance = p.crackle * overrun * (1. + 3. * self.overrun_bonus) * (0.6 + self.revs);
        // The pressure envelope also drives the grain layer. Keep the intake
        // pumping through the shift even while some firings are unloaded.
        amplitude *= self.ignition;
        // Fuel cut on lift, with a brief return of combustion on downshifts.
        if self.load < 0.12 && self.noise.unit() < overrun * 0.6 {
            amplitude *= 0.15;
        }
        if self.noise.unit() < pop_chance {
            self.pop = 0.5 + self.noise.unit();
            self.pop_bank = cylinder % 2;
        }
        self.amplitude[cylinder] = amplitude.max(0.);
        self.widths[cylinder] = 1. + p.jitter * self.noise.next();
    }

    pub fn sample(&mut self) -> f32 {
        self.render([1.; 4])
    }

    pub fn render(
        &mut self,
        [exhaust_gain, intake_gain, gearbox_gain, boost_gain]: [f32; 4],
    ) -> f32 {
        let (rpm, step) = self.advance_crank();
        let (banks, intake, crank) = self.combustion();
        let exhaust = self.exhaust(rpm, step, banks, crank);
        let extra = self.compressor_and_motor(rpm);
        let airbox = self.intake(intake);
        let mechanical = self.transmission(rpm);
        let mix = mechanical * gearbox_gain
            + exhaust * exhaust_gain * (1. - 0.17 * self.onboard)
            + airbox * intake_gain * (0.32 + 0.68 * self.onboard)
            + extra * boost_gain * (0.6 + 0.4 * self.onboard);
        self.dc.process(mix) * self.profile.level
    }

    /// Return shaft RPM and the fractional four-stroke cycle advanced this sample.
    fn advance_crank(&mut self) -> (f32, f32) {
        let p = self.profile;
        let c = self.control;
        self.revs += (c.revs - self.revs) * smoothing(0.005);
        self.doppler += (c.doppler - self.doppler) * smoothing(0.08);
        self.onboard += (c.onboard - self.onboard) * smoothing(0.15);
        self.blip = (self.blip - 1. / (0.09 * RATE)).max(0.);
        self.shift_cut = (self.shift_cut - 1. / RATE).max(0.);
        // Unload the dogs briefly, then feed torque back in before the new
        // ratio seats. A hard mute here sounds like a splice on every upshift.
        let shift = 1. - self.shift_cut / p.upshift_cut;
        let unload = smoothstep(0., 0.29, shift) * (1. - smoothstep(0.38, 1., shift));
        self.engagement *= 1. - 1. / (0.044 * RATE);
        if self.shift_cut > 0. {
            self.engagement = self.load * smoothstep(0.68, 1., shift);
        }
        self.overrun_bonus = (self.overrun_bonus - 1. / (0.35 * RATE)).max(0.);
        let blip = (self.blip * std::f32::consts::PI).sin();
        let throttle = (c.throttle + 0.7 * blip).min(1.);
        self.load += (throttle - self.load) * smoothing(0.025);
        let load = self.load;
        // The gearbox already supplies matched wheel RPM. Only add the brief
        // free-rev overshoot while the lower gear engages.
        // Cut successive firing events in short groups, leaving the crank and
        // exhaust delays running. Brief dips below the threshold must not keep
        // restarting a cut while the wheels drive the engine near the limit.
        let (rate, duty, dip) = match self.kind {
            Kind::V6Hybrid => (19., 0.36, 235.),
            Kind::V8 => (24., 0.32, 275.),
            Kind::V10 => (22., 0.30, 250.),
            Kind::V12 => (21., 0.27, 190.),
        };
        let limiting = c.limiter && c.throttle > 0.05 && self.shift_cut == 0.;
        let cutting = limiting && self.limiter_phase < duty;
        if limiting || (self.limiter_phase > 0. && c.revs > 0.975 && c.throttle > 0.05) {
            self.limiter_phase = (self.limiter_phase + rate * self.doppler / RATE).fract();
        } else {
            self.limiter_phase = 0.;
        }
        let target = if cutting { 1. } else { 0. };
        self.limiter_cut += (target - self.limiter_cut) * smoothing(0.003);
        let pressure = (1. - 0.52 * unload) * (1. - 0.87 * self.limiter_cut);
        self.ignition += (pressure - self.ignition) * smoothing(0.003);
        let rpm = self.rpm().min(p.limit_rpm) - dip * self.limiter_cut;
        let rpm = rpm + 390. * blip * (1. - c.throttle);

        // Small, aperiodic crank-speed changes prevent an oscillator-like steady tone.
        let scatter = 0.34 - 0.16 * load + 0.13 * self.engagement + 0.32 * self.limiter_cut;
        let flutter = self.combustion_speed.process(self.noise.next()) * scatter;
        let step = rpm / 120. * (1. + flutter) * self.doppler / RATE;
        self.cycle = (self.cycle + step as f64).fract();
        (rpm, step)
    }

    fn combustion(&mut self) -> ([f32; 2], f32, f32) {
        let p = self.profile;
        let load = self.load;
        let width = p.pulse_degrees / 720. * (1.35 - 0.45 * load);
        let gas = self.rasp_filter.process(self.noise.next());
        let mut banks = [0f32; 2];
        let mut intake = 0.;
        let mut crank = 0.;
        for cylinder in 0..p.cylinders {
            let local = (self.cycle as f32 - self.offsets[cylinder]).rem_euclid(1.);
            if local < self.previous[cylinder] {
                self.fire(cylinder);
            }
            self.previous[cylinder] = local;
            let amplitude = self.amplitude[cylinder];
            let width = width * self.widths[cylinder];
            let x = local / width;
            if x < 1. {
                let pressure = amplitude * pulse(x);
                banks[cylinder % 2] += pressure * (1. + p.rasp * gas);
                crank += pressure * self.crank_weights[cylinder];
            }
            // The open headers return a stronger scavenging wave than the turbine.
            let reflected = (x - 0.57) * 0.79;
            if (0.0..1.).contains(&reflected) {
                let strength = if p.turbo { 0.38 } else { 0.56 };
                banks[cylinder % 2] -= amplitude * strength * pulse(reflected);
            }
            let x = (local + 0.55).fract() / (width * 1.8);
            if x < 1. {
                intake += amplitude * pulse(x);
            }
        }
        // Afterfire pops are short broadband bursts in one exhaust bank.
        if self.pop > 1e-3 {
            let burst = self.pop_filter.process(self.noise.next()) * self.pop * 2.2;
            banks[self.pop_bank] += burst;
            self.pop *= 0.9948;
        }

        (banks, intake, crank)
    }

    fn exhaust(&mut self, rpm: f32, step: f32, banks: [f32; 2], crank: f32) -> f32 {
        let p = self.profile;
        let load = self.load;
        // Propagate individual pulses through the collectors and chassis.
        let left = self.headers[0].process(banks[0]);
        let right = self.headers[1].process(banks[1]);
        let headers = left + right;
        let tail = self.tailpipe.process(headers * 0.5);
        let mut body = tail * 0.55;
        for (filter, (_, _, gain)) in self.formants.iter_mut().zip(p.formants) {
            body += filter.process(tail) * gain;
        }
        let loudness = 0.6 + 0.4 * self.revs.clamp(0., 1.);
        if p.turbo {
            // Alternating banks excite the lower half-order in the chassis.
            // At high load the wastegate lets some sharp pulses bypass the turbine.
            let bank = self.bank_resonance.process(left - right);
            let high_load = smoothstep(0.54, 0.94, self.revs) * load;
            let bypass = smoothstep(0.52, 0.95, self.boost) * load;
            let muffled = self.turbine.process(body);
            body = muffled * (1. - 0.27 * high_load)
                + (body - muffled) * (0.18 + 0.64 * bypass - 0.42 * high_load)
                + bank * (0.27 + 0.28 * self.onboard + 0.16 * (1. - load) + 0.46 * high_load);
        } else {
            // Separate collectors retain the alternating bank pulses that
            // cancel in a mono sum. The V8 carries more of that lower note.
            let bank = self.bank_resonance.process(left - right);
            let (presence, open, vibration) = if self.kind == Kind::V8 {
                (0.63, 0.18, 1.02)
            } else {
                (0.43, 0.26, 0.76)
            };
            let mount = self.chassis.process(crank);
            body = body * 0.68
                + mount * vibration * (0.63 + 0.42 * self.onboard)
                + headers * open * load
                + bank * presence * (0.70 + 0.30 * self.onboard + 0.20 * (1. - load));
        }
        let pipes = saturate(body * p.drive * loudness);

        let grain = self.grains.sample(self.kind, step, rpm / p.limit_rpm, load);
        // Pressure is uneven on overrun. The first loaded cycles after a
        // shift hit harder, before the driveline takes up the torque.
        let rough = self.combustion_roughness.process(self.noise.next());
        let pressure = (1. + rough * (5. - 3.6 * load) + 0.12 * self.engagement).clamp(0.3, 1.55);
        // Keep the real-time collector pulses audible under the measured
        // spectrum. This gives the engine a continuous lower note as RPM moves
        // between bands. A turbo damps more of the upper harmonics.
        let (texture, collector) = match self.kind {
            Kind::V6Hybrid => (0.47, 0.20),
            Kind::V8 => (0.51, 0.15),
            Kind::V10 => (0.56, 0.10),
            Kind::V12 => (0.51, 0.16),
        };
        let mut exhaust = grain * loudness * self.ignition * pressure * texture
            + pipes * (collector + 0.07 * (1. - load))
            + (left + right) * self.pop.min(1.) * 0.22;
        if p.turbo {
            exhaust *= 1. - 0.15 * self.boost;
        }
        let cutoff = (p.dull_hz + (p.bright_hz - p.dull_hz) * load)
            * (0.7 + 0.3 * self.revs.clamp(0., 1.))
            * (1. - 0.10 * self.onboard)
            * if p.turbo { 1. - 0.06 * self.boost } else { 1. };
        for filter in &mut self.tone {
            filter.tune(cutoff);
            exhaust = filter.process(exhaust);
        }
        exhaust
    }

    fn compressor_and_motor(&mut self, rpm: f32) -> f32 {
        let c = self.control;
        let mut extra = 0.;
        if self.profile.turbo {
            let target = c.throttle * smoothstep(0.15, 0.65, self.revs);
            let rate = if target > self.boost { 0.24 } else { 0.32 };
            self.boost += (target - self.boost) * smoothing(rate);
            // Turbulent compressor flow has a broad, moving peak. A
            // narrow oscillator here would whistle through every gear.
            extra += self.whistle_hiss.process(self.noise.next()) * 0.115 * self.boost;
            if self.flutter > 1e-3 {
                let chatter = 0.55 + 0.45 * self.flutter_clock.process(10. + 19. * self.flutter);
                extra +=
                    self.flutter_filter.process(self.noise.next()) * chatter * self.flutter * 0.34;
                self.flutter *= 1. - 1. / (0.12 * RATE);
            }
            // MGU-K: electric whine deploying on power, louder harvesting under braking.
            let target = 0.003 * c.electric.max(0.) + 0.005 * (-c.electric).max(0.);
            self.motor_level += (target - self.motor_level) * smoothing(0.06);
            let frequency = rpm / 60. * 13. * self.doppler;
            extra += (self.motor[0].process(frequency)
                + 0.4 * self.motor[1].process(frequency * 2.))
                * self.motor_level;
        }

        extra
    }

    fn intake(&mut self, intake: f32) -> f32 {
        let p = self.profile;
        let load = self.load;
        let airbox = self.airbox.process(intake) * if p.turbo { 0.22 } else { 0.14 + 0.09 * load }
            + self.induction.process(self.noise.next())
                * if p.turbo { 0.205 } else { 0.145 }
                * load
                * self.revs.max(0.);
        // Air still moves through the plenum between firings. The open
        // trumpets modulate the flow with the inlet pulses, while the turbo
        // keeps the chamber pressurised between shifts.
        let flow = self.noise.next();
        let pressure = if p.turbo {
            self.plenum.process(flow) * (0.18 + 0.72 * self.boost) * (0.45 + load)
        } else {
            let opening = (0.25 + intake * 1.4).min(1.4);
            let resonance = self.plenum.process(flow * opening);
            resonance * (0.4 + 0.85 * load) * (0.55 + 0.45 * self.revs)
        };
        airbox + pressure
    }

    fn transmission(&mut self, rpm: f32) -> f32 {
        let c = self.control;
        // The engaged pinion follows shaft RPM, while the final drive in the
        // ambience mix follows road speed even through a gear change.
        let mesh = if c.gear > 0 {
            let teeth = 12. + c.gear as f32;
            self.gear_mesh.process(rpm / 60. * teeth * self.doppler)
                * self.revs
                * (0.003 + 0.006 * c.brake)
                * self.onboard
        } else {
            0.
        };
        let knock = self.gearbox_body.process(self.noise.next()) * self.engagement;
        (self.shift.sample() + knock * 0.82) * (0.53 + 0.85 * self.onboard) + mesh
    }
}

/// Exhaust blowdown: a fast rise as the valve opens, then a longer decay.
fn pulse(x: f32) -> f32 {
    const ATTACK: f32 = 0.07;
    if x < ATTACK {
        let t = x / ATTACK;
        t * t * (3. - 2. * t)
    } else {
        let d = (x - ATTACK) / (1. - ATTACK);
        (1. - d).powi(3) * (1. - 0.8 * d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(kind: Kind, control: Control, seconds: f32) -> (f32, f32) {
        let mut voice = Voice::new(kind, 11);
        voice.update_control(control);
        let total = (RATE * seconds) as usize;
        let (mut sum, mut peak) = (0f32, 0f32);
        for n in 0..total {
            let s = voice.sample();
            assert!(s.is_finite());
            if n > total / 4 {
                sum += s * s;
                peak = peak.max(s.abs());
            }
        }
        ((sum / (total - total / 4) as f32).sqrt(), peak)
    }

    #[test]
    fn upshifts_keep_pressure_through_eighth() {
        for kind in [Kind::V6Hybrid, Kind::V8, Kind::V10, Kind::V12] {
            let mut voice = Voice::new(kind, 11);
            let mut control = Control {
                throttle: 1.,
                revs: 0.97,
                ..default()
            };
            for gear in 2..=8 {
                control.revs = 0.97;
                voice.update_control(control);
                for _ in 0..9600 {
                    voice.sample();
                }
                // Measure exhaust alone so the selector knock, induction and
                // wind cannot hide a dropout. Each window is 10 ms.
                let energy = |voice: &mut Voice| {
                    (0..480)
                        .map(|_| voice.render([1., 0., 0., 0.]).powi(2))
                        .sum::<f32>()
                };
                let before = (0..4).map(|_| energy(&mut voice)).sum::<f32>() / 4.;
                control.gear = gear;
                control.revs = if gear == 2 { 0.54 } else { 0.74 };
                voice.update_control(control);
                for _ in 0..6 {
                    let during = energy(&mut voice);
                    assert!(
                        during > before * 0.055 && during < before * 2.5,
                        "{kind:?} gear {gear}: {during} vs {before}"
                    );
                }
            }
        }
    }

    #[test]
    fn limiter_groups_cuts_and_releases_on_shift() {
        for (kind, rate) in [
            (Kind::V6Hybrid, 19),
            (Kind::V8, 24),
            (Kind::V10, 22),
            (Kind::V12, 21),
        ] {
            let mut voice = Voice::new(kind, 7);
            let mut control = Control {
                revs: 1.02,
                throttle: 1.,
                limiter: true,
                ..default()
            };
            voice.update_control(control);
            let mut cuts = 0;
            for _ in 0..RATE as usize {
                let before = voice.limiter_cut;
                assert!(voice.sample().is_finite());
                if before < 0.5 && voice.limiter_cut >= 0.5 {
                    cuts += 1;
                }
            }
            assert!((rate - 1..=rate + 1).contains(&cuts));
            control.gear += 1;
            control.limiter = false;
            control.revs = 0.78;
            voice.update_control(control);
            for _ in 0..1200 {
                voice.sample();
            }
            assert!(voice.limiter_cut < 0.001);
            assert_eq!(voice.limiter_phase, 0.);
        }
    }

    #[test]
    fn hybrid_tracks_power_flow_and_gear_transients_end() {
        let mut voice = Voice::new(Kind::V6Hybrid, 11);
        let mut control = Control {
            throttle: 1.,
            revs: 0.8,
            ..default()
        };
        voice.update_control(control);
        for _ in 0..12000 {
            voice.sample();
        }
        assert_eq!(voice.motor_level, 0.);
        control.electric = 1.;
        control.gear = 2;
        voice.update_control(control);
        assert!(voice.shift_cut > 0.);
        for _ in 0..12000 {
            voice.sample();
        }
        assert_eq!(voice.shift_cut, 0.);
        let driving = voice.motor_level;
        assert!(driving > 0.);
        control.electric = -1.;
        control.gear = 1;
        control.throttle = 0.;
        voice.update_control(control);
        assert!(voice.blip > 0. && voice.flutter > 0.);
        for _ in 0..12000 {
            voice.sample();
        }
        assert!(voice.motor_level > driving);
        assert_eq!(voice.blip, 0.);
        assert_eq!(voice.shift.sample(), 0.);
    }

    #[test]
    fn every_layout_is_audible_and_louder_on_power() {
        for kind in [Kind::V6Hybrid, Kind::V8, Kind::V10, Kind::V12] {
            let full = Control {
                revs: 0.9,
                throttle: 1.,
                ..default()
            };
            let lift = Control {
                throttle: 0.,
                ..full
            };
            let (on, peak) = rms(kind, full, 1.);
            let (off, _) = rms(kind, lift, 1.);
            assert!(on > 0.05 && peak < 0.9, "{kind:?} on {on} peak {peak}");
            assert!(off < on * 0.8, "{kind:?} off {off} on {on}");
        }
    }

    #[test]
    fn layouts_are_balanced_against_each_other() {
        let full = Control {
            revs: 0.9,
            throttle: 1.,
            ..default()
        };
        let levels: Vec<f32> = [Kind::V6Hybrid, Kind::V8, Kind::V10, Kind::V12]
            .into_iter()
            .map(|kind| rms(kind, full, 1.).0)
            .collect();
        let (low, high) = levels
            .iter()
            .fold((f32::MAX, 0f32), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(high / low < 1.6, "unbalanced layouts {levels:?}");
    }

    #[test]
    fn firing_frequency_tracks_cylinder_count_and_rpm() {
        for kind in [Kind::V6Hybrid, Kind::V8, Kind::V10, Kind::V12] {
            assert_eq!(Kind::from_index(kind as u32), kind);
            let profile = kind.profile();
            for revs in [0.5, 0.95] {
                let mut voice = Voice::new(kind, 3);
                voice.update_control(Control {
                    revs,
                    throttle: 1.,
                    ..default()
                });
                let rpm = profile.idle_rpm + revs * (profile.limit_rpm - profile.idle_rpm);
                let hz = rpm / 120. * profile.cylinders as f32;
                let samples: Vec<_> = (0..RATE as usize)
                    .map(|_| voice.sample())
                    .skip(12000)
                    .collect();
                let energy = |frequency| {
                    let mut band = Biquad::bandpass(frequency, 50.);
                    samples
                        .iter()
                        .map(|&s| band.process(s).powi(2))
                        .sum::<f32>()
                };
                for pitch in [hz, hz * 0.5] {
                    let signal = energy(pitch);
                    let between = energy(pitch + rpm / 240.);
                    assert!(
                        signal > between * 1.4,
                        "{kind:?} {pitch} Hz, {signal} vs {between}"
                    );
                }
            }
        }
    }

    fn default() -> Control {
        Control::default()
    }
}
