//! Championship-era computer driver: a braking-point planner, short-look-ahead
//! line following and a free-space corridor for traffic.
//!
//! The behaviour model (constants and decision rules) follows the user's own
//! private behavioural study of a 2006 console F1 game; the code is an
//! independent implementation on top of this simulation's track and car model.
//! Rates the reference expressed per 50 Hz tick are converted to per-second.
//!
//! Each tick:
//! 1. **Speed.** For the lane the car is steering into, check every station
//!    ahead: if the distance left, minus a skill margin, is shorter than the
//!    braking distance at a fixed deceleration (plus the distance still covered
//!    while the car is accelerating), the target is that station's speed and
//!    the brake goes fully on. Otherwise the target is the speed here.
//! 2. **Pedals.** Throttle is proportional over a 3 m/s band below target and
//!    full above [`FULL_THROTTLE`]; any overspeed is full brake.
//! 3. **Lateral.** Nearby cars are widened into obstacles and subtracted from
//!    the usable road, leaving gaps below, above and around the racing line.
//!    The chosen gap's nearest-to-line point, plus a small personal drift, is
//!    the target, moved toward at a speed-dependent rate.
//! 4. **Steering.** Aim 8 m down the target line; steer 1.4 per radian of
//!    heading error, rate-limited.
//! 5. **Traffic.** Held up behind a slower car with room on a faster side, the
//!    driver enters an attack phase and treats that car as an obstacle, which
//!    moves the corridor beside it. An attacker coming up behind is likewise an
//!    obstacle for the car ahead, which leaves it room rather than blocking.

use super::{DriverProfile, Rival};
use crate::car::{Car, CarInput};
use crate::rng::Rng;
use crate::track::Track;
use glam::DVec2;

/// Base braking deceleration of the reference car, m/s².
const BRAKE_DECEL: f64 = 46.0;
/// Large speed drops brake slightly softer: up to this much less deceleration…
const BIG_DROP_RELIEF: f64 = 8.0;
/// …as the drop grows from the first to the second speed, m/s.
const BIG_DROP: (f64, f64) = (55.0, 70.0);
/// Forward acceleration counted in the reaction distance is clamped to this, m/s².
const MAX_LEAD_ACCEL: f64 = 17.0;
/// Brake margin per unit speed drop, normalised by the reference top speed.
const MARGIN_PER_DROP: f64 = 1.0 / 96.22;
/// Brake margin scale, m.
const MARGIN_SCALE: f64 = 10.0;
/// Lowest target speed, m/s.
const MIN_TARGET: f64 = 10.0;
/// Reference car top speed, m/s. Speed bands scale with the car's own.
const REFERENCE_TOP: f64 = 96.0;
/// Corner speed bands of the reference, m/s: low, mid, high.
const BANDS: (f64, f64, f64) = (25.0, 42.0, 86.0);
/// Range where per-driver corner reductions apply, and their floor, m/s.
const SKILL_BAND: (f64, f64) = (20.0, 80.0);
/// Throttle ramp below the target, m/s.
const THROTTLE_BAND: f64 = 3.0;
/// Above this speed (reference units) the throttle is flat whenever under target.
const FULL_THROTTLE: f64 = 90.0;

/// Steering per radian of heading error.
const STEER_GAIN: f64 = 1.4;
/// Aim point down the target line: base, per m/s and per unit of path
/// deviation (deviation normalised over [`AIM_DEVIATION`] m), m.
const AIM: (f64, f64, f64) = (8.0, 0.08, 12.0);
const AIM_DEVIATION: f64 = 4.0;
/// The line's curvature is read this far ahead of the car, s.
const FEED_FORWARD_TIME: f64 = 0.1;
/// Steering travel per second (0.2 per 50 Hz tick).
const STEER_RATE: f64 = 10.0;

/// Clearance kept from the road edge to the car's centre, m. The reference's
/// is half its car's width; tracks here have walls at the asphalt edge, so
/// the car also keeps [`EDGE_CLEARANCE`] beyond its own half width.
const EDGE_MARGIN: f64 = 0.9;
const EDGE_CLEARANCE: f64 = 0.45;
/// Extra room around another car's body, m, before skill.
const CAR_MARGIN: f64 = 1.65;
/// A gap narrower than this is not usable, m.
const MIN_GAP: f64 = 1.8;
/// Centre spacing kept to a car alongside, m.
const ALONGSIDE: f64 = 2.55;
/// Lateral rate: `max(0, base - slope * v)` per 50 Hz tick, normal and urgent.
const LATERAL_RATE: (f64, f64) = (0.09, 0.00082);
const URGENT_RATE: (f64, f64) = (0.16, 0.0008);
const TICK: f64 = 50.0;
/// Personal line variation, m, and how often it re-rolls, s.
const PERSONAL_OFFSET: f64 = 0.9;
const PERSONAL_PERIOD: f64 = 20.0;

/// Seconds of closing speed counted into the alongside overlap.
const OVERLAP_LOOKAHEAD: f64 = 0.65;
/// Side clearance to a car overlapping ahead below which we yield, m.
const SQUEEZED: f64 = 0.5;
/// Range for cars ahead / behind to be considered, m.
const AHEAD_RANGE: f64 = 30.0;
const BEHIND_RANGE: f64 = 60.0;
/// Pass intent: within this many seconds of the car ahead, cleared beyond the second.
const PASS_GAP: (f64, f64) = (0.15, 0.1875);
/// Both cars above this speed for pass intent, m/s; a car below the second is "slow".
const PASS_MIN_SPEED: f64 = 15.0;
const SLOW_CAR: f64 = 10.0;
/// Faster than the car ahead by this much to want past, m/s.
const PASS_SPEED: f64 = 2.0;
/// Held up this long before attacking, then attack for this long, s.
const ATTACK_DELAY: f64 = 0.6;
const ATTACK_HOLD: f64 = 1.2;
/// Following: bumper gap, assumed braking and response time.
const FOLLOW_GAP: f64 = 9.9;
const FOLLOW_DECEL: f64 = 25.0;
const FOLLOW_TIME: f64 = 0.396;

/// Per-driver error terms, 0 for a perfect driver.
///
/// The reference derives these from six 0–100 ratings; here the ratings come
/// from the profile: pace for raw speed, consistency for consistency.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Skill {
    /// Fractional corner-speed loss in the 20–80 m/s band.
    pub corner: f64,
    /// Fractional braking-deceleration loss.
    pub braking: f64,
    /// Extra braking margin, 0..1 (times 10 m at the largest drop).
    pub margin: f64,
    /// Wander off the racing line, 0..1 of [`PERSONAL_OFFSET`].
    pub wander: f64,
    /// Extra room left to other cars, 0..1 of [`CAR_MARGIN`].
    pub caution: f64,
    /// Low-band and mid-band corner-speed factors (difficulty).
    pub low_factor: f64,
    pub mid_factor: f64,
}

impl Skill {
    pub fn from_profile(profile: DriverProfile) -> Self {
        // Pace ~0.86..0.99 stands in for the speed ratings, consistency for the
        // consistency rating; the error terms average two ratings each.
        let pace = profile.pace.clamp(0.5, 1.0);
        let steady = profile.consistency.clamp(0.0, 1.0);
        let error = |a: f64, b: f64| (1.0 - (a + b) * 0.5).clamp(0.0, 1.0);
        // Scale factors of the reference's error terms.
        let corner = error(pace, steady) * 0.2548;
        let braking = error(pace, steady) * 0.2548;
        let margin = error(pace, steady) * 0.2548;
        let wander = (error(pace, steady) * 0.8493 * 4.0).min(1.0);
        let caution = error(pace, pace) * 0.0849;
        // Difficulty: hard 0.98/1.00, medium 0.95/0.92, easy 0.84/0.80. Faster
        // drivers sit at the hard end; the profile's spread picks the level.
        let low_factor = (0.84 + (pace - 0.86) / (0.985 - 0.86) * 0.14).clamp(0.84, 0.98);
        let mid_factor = if low_factor >= 0.95 {
            0.92 + (low_factor - 0.95) / 0.03 * 0.08
        } else {
            0.80 + (low_factor - 0.84) / 0.11 * 0.12
        };
        Self {
            corner,
            braking,
            margin,
            wander,
            caution,
            low_factor,
            mid_factor,
        }
    }
}

/// Persistent controller state, part of the network snapshot.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct State {
    /// The driver's own profile; the lap plan itself runs at full pace.
    profile: DriverProfile,
    pub skill: Skill,
    /// Steering output after the rate limit.
    steer: f64,
    /// Lateral target relative to the racing line, after the rate limit.
    lateral: f64,
    /// Personal offset, -1..1, and its next value and timer.
    personal: f64,
    personal_goal: f64,
    personal_timer: f64,
    /// Seconds blocked behind a slower car with room to pass.
    blocked: f64,
    /// Seconds of attack phase left.
    attack: f64,
    /// Pass intent toward the car ahead.
    pass_intent: bool,
    /// Gap chosen last tick.
    gap: GapKind,
}

impl State {
    pub fn new(profile: DriverProfile) -> Self {
        Self {
            profile,
            skill: Skill::from_profile(profile),
            steer: 0.0,
            lateral: 0.0,
            personal: 0.0,
            personal_goal: 0.0,
            personal_timer: 0.0,
            blocked: 0.0,
            attack: 0.0,
            pass_intent: false,
            gap: GapKind::Free,
        }
    }

    pub fn profile(&self) -> DriverProfile {
        self.profile
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum GapKind {
    Below,
    Line,
    Above,
    /// No obstacles: the whole usable road.
    Free,
}

#[derive(Clone, Copy, Debug)]
struct Gap {
    kind: GapKind,
    lo: f64,
    hi: f64,
}

impl Gap {
    fn wide(&self) -> bool {
        self.hi - self.lo > MIN_GAP
    }
    fn contains(&self, x: f64) -> bool {
        self.lo <= x && x <= self.hi
    }
    /// Point of the gap closest to `x`.
    fn nearest(&self, x: f64) -> f64 {
        x.clamp(self.lo, self.hi)
    }
}

/// Everything the controller needs from the driver's lap plan.
pub struct Plan<'a> {
    pub late: f64,
    /// Speed per station along the racing line, with the car's real limits.
    pub speed: &'a [f64],
    /// Speed limit for driving `deviation` metres off the racing line from
    /// here on: the reference's per-lane node speeds.
    pub lane_limit: &'a dyn Fn(f64) -> f64,
}

pub struct Output {
    pub input: CarInput,
    /// Brake from the track alone, before traffic.
    pub corner_brake: f64,
}

pub fn drive(
    state: &mut State,
    rng: &mut Rng,
    plan: Plan,
    car: &Car,
    track: &Track,
    rivals: &[Rival],
    dt: f64,
) -> Output {
    let s = car.track_position.s;
    let speed = car.speed();
    let forward_speed = car.forward_speed();
    let width = car.spec.width;
    let skill = state.skill;
    let top = plan.speed.iter().copied().fold(REFERENCE_TOP, f64::max);
    let scale = top / REFERENCE_TOP;

    // Lateral frame: positions relative to the racing line.
    let line_here = track.racing_line.lateral_at(s);
    let lateral = car.track_position.lateral - line_here;
    let half = track.frame_at(s).half_width;
    let edge = EDGE_MARGIN.max(width * 0.5 + EDGE_CLEARANCE);
    let (band_lo, band_hi) = usable(-half - line_here, half - line_here, edge);
    let ahead_frame = track.frame_at(s + 50.0);
    let line_ahead = track.racing_line.lateral_at(s + 50.0);
    let (ahead_lo, ahead_hi) = usable(
        -ahead_frame.half_width - line_ahead,
        ahead_frame.half_width - line_ahead,
        edge,
    );

    // Target speed on the racing line: what the line allows here and what the
    // stations ahead demand.
    let corner_target = target_speed(&plan, track, car, s, forward_speed, &skill, scale);

    // Traffic awareness. The car being attacked stays the target whatever
    // lane it is in; the car in our own lane is the one we follow.
    let nearest_ahead = rivals
        .iter()
        .filter(|rival| rival.gap > 0.0 && rival.gap < AHEAD_RANGE)
        .min_by(|a, b| a.gap.total_cmp(&b.gap));
    let direct_ahead = rivals
        .iter()
        .filter(|rival| {
            rival.gap > 0.0 && (rival.lateral - car.track_position.lateral).abs() < width + 0.3
        })
        .min_by(|a, b| a.gap.total_cmp(&b.gap));
    let room_below = lateral - band_lo;
    let room_above = band_hi - lateral;
    let faster_side_room = room_below.max(room_above) > MIN_GAP + width;
    match nearest_ahead {
        Some(ahead) => {
            let close = ahead.gap < PASS_GAP.0 * ahead.speed.max(1.0) + car.spec.length;
            let quick = corner_target > ahead.speed + PASS_SPEED;
            if speed > PASS_MIN_SPEED
                && ahead.speed > PASS_MIN_SPEED
                && close
                && quick
                && faster_side_room
            {
                state.pass_intent = true;
            }
            if ahead.gap > PASS_GAP.1 * ahead.speed.max(1.0) + car.spec.length {
                state.pass_intent = false;
            }
        }
        None => state.pass_intent = false,
    }
    // Blocked: held below our target by a car in our lane, with room on a side.
    let held = direct_ahead.is_some_and(|ahead| ahead.gap < AHEAD_RANGE)
        && speed < corner_target - 0.5
        && faster_side_room;
    state.blocked = if held {
        state.blocked + dt
    } else {
        (state.blocked - dt).max(0.0)
    };
    if held && state.blocked >= ATTACK_DELAY {
        state.attack = ATTACK_HOLD;
    } else {
        state.attack = (state.attack - dt).max(0.0);
    }
    let attacking = state.attack > 0.0 || state.pass_intent;

    // Obstacles: cars alongside, slow cars ahead, attackers behind, and the car
    // we are attacking.
    let margin = CAR_MARGIN * (1.0 + skill.caution);
    let reach = car.spec.length + 0.5;
    let mut obstacles: Vec<(f64, f64, f64)> = rivals
        .iter()
        .filter(|rival| {
            // Overlap is judged on each car's extent plus the distance it
            // closes within the look-ahead, as the reference's extents include
            // a look-ahead length.
            let closing = if rival.gap > 0.0 {
                speed - rival.speed
            } else {
                rival.speed - speed
            };
            let alongside = rival.gap.abs() < reach + closing.max(0.0) * OVERLAP_LOOKAHEAD;
            let slow_ahead = rival.gap > 0.0 && rival.gap < AHEAD_RANGE && rival.speed < SLOW_CAR;
            let separation = (rival.lateral - car.track_position.lateral).abs();
            let attacker = rival.gap < 0.0
                && rival.gap > -BEHIND_RANGE
                && rival.speed > speed + PASS_SPEED
                && separation > width * 0.75;
            alongside || slow_ahead || attacker
        })
        .map(|rival| obstacle(rival, line_here, width, margin))
        .collect();
    if obstacles.is_empty() && attacking {
        if let Some(ahead) = nearest_ahead {
            obstacles.push(obstacle(ahead, line_here, width, margin));
        }
    }
    obstacles.sort_by(|a, b| a.0.total_cmp(&b.0));

    // Corridor: add obstacles nearest first while a usable gap remains. When
    // even the first leaves nothing, retry on the raw road band (without the
    // wall clearance), as the reference falls back to the unconstrained band.
    let build = |lo: f64, hi: f64| {
        let mut gaps = Corridor::new(lo, hi);
        let mut kind = GapKind::Free;
        for &(_, lo, hi) in &obstacles {
            let mut next = gaps.clone();
            next.subtract(lo, hi);
            match next.choose(state.gap, lateral, ahead_lo, ahead_hi) {
                Some(chosen) => {
                    gaps = next;
                    kind = chosen;
                }
                None => break,
            }
        }
        (gaps, kind)
    };
    let (mut gaps, mut kind) = build(band_lo, band_hi);
    if kind == GapKind::Free && !obstacles.is_empty() {
        let (raw_lo, raw_hi) = usable(-half - line_here, half - line_here, width * 0.5);
        (gaps, kind) = build(raw_lo, raw_hi);
    }
    state.gap = kind;
    let chosen = gaps.get(kind);

    // Personal line: a small offset that drifts to a new value every ~20 s.
    state.personal_timer -= dt;
    if state.personal_timer <= 0.0 {
        state.personal_timer = PERSONAL_PERIOD * (0.75 + 0.5 * rng.next_f64());
        state.personal_goal = (rng.next_f64() * 2.0 - 1.0) * skill.wander;
    }
    state.personal += (state.personal_goal - state.personal).clamp(-dt * 0.05, dt * 0.05);
    let personal = (PERSONAL_OFFSET * state.personal).clamp(band_lo, band_hi);

    let mut target = if kind == GapKind::Free || chosen.contains(0.0) {
        personal
    } else {
        chosen.nearest(0.0)
    };
    // Hard band between cars alongside.
    let (mut hard_lo, mut hard_hi) = (band_lo, band_hi);
    for rival in rivals.iter().filter(|rival| rival.gap.abs() < reach) {
        let theirs = rival.lateral - line_here;
        if theirs > lateral {
            hard_hi = hard_hi.min(theirs - ALONGSIDE);
        } else {
            hard_lo = hard_lo.max(theirs + ALONGSIDE);
        }
    }
    let squeezed = hard_hi - hard_lo < 0.0 || hard_hi - band_lo < 0.0 || band_hi - hard_lo < 0.0;
    target = if hard_lo > hard_hi {
        (hard_lo + hard_hi) * 0.5
    } else {
        target.clamp(hard_lo, hard_hi)
    };
    let urgent = lateral < hard_lo || lateral > hard_hi || !chosen.contains(lateral);
    let (base, slope) = if urgent { URGENT_RATE } else { LATERAL_RATE };
    let step = (base - slope * speed / scale).max(0.0) * TICK * dt;
    state.lateral += (target - state.lateral).clamp(-step, step);
    if hard_lo <= hard_hi {
        state.lateral = state.lateral.clamp(hard_lo, hard_hi);
    }

    // Steering: heading error to a point 8 m down the target line.
    let deviation = ((lateral - state.lateral).abs().min(AIM_DEVIATION)) / AIM_DEVIATION;
    let aim_s = s + AIM.0 + AIM.1 * speed + AIM.2 * deviation;
    let aim_lateral = track.racing_line.lateral_at(aim_s) + state.lateral;
    let aim = track.frame_at(aim_s).point_at(aim_lateral);
    let to_aim = DVec2::new(aim.x - car.position.x, aim.z - car.position.z);
    // Positive to the left, like positive steer.
    let heading_error = to_aim.dot(car.left()).atan2(to_aim.dot(car.forward()));
    // Adaptation: the line's own curvature is fed forward as road-wheel
    // angle, so the heading-error term only corrects deviations instead of
    // also holding the car round every corner from a wide position.
    let curvature = track.racing_line.curvature[track.station_at(s + speed * FEED_FORWARD_TIME)];
    let feed_forward = (car.spec.wheelbase() * curvature).atan() / car.spec.steer_lock;
    let command = (STEER_GAIN * heading_error + feed_forward).clamp(-1.0, 1.0);
    let travel = STEER_RATE * dt;
    state.steer = (state.steer + (command - state.steer).clamp(-travel, travel)).clamp(-1.0, 1.0);
    // The command is a fraction of full lock; this sim's input is a fraction
    // of the speed-dependent usable lock.
    let steer = (state.steer * car.spec.steer_lock / car.steer_limit(speed)).clamp(-1.0, 1.0);

    // Speed with traffic: hold a following distance to a car in our lane.
    // Probes at the current and the target lateral, as well as the line.
    let mut target_speed = corner_target;
    for deviation in [lateral, state.lateral] {
        if deviation.abs() > 0.3 {
            target_speed =
                target_speed.min(corner_speed((plan.lane_limit)(deviation), &skill, scale));
        }
    }
    let corner_brake = pedals(target_speed, speed, scale).1;
    for rival in rivals {
        let separation = (rival.lateral - car.track_position.lateral).abs();
        // Squeezed against a car overlapping just ahead: yield (the reference's
        // override goes to full brake when the side room runs out).
        let overlapping_ahead = rival.gap > 0.5 && rival.gap < reach;
        // Out of road beside a car level with us or ahead: only the squeezed
        // car's band collapses, so it alone backs out.
        let level_or_ahead = rival.gap > -1.0 && rival.gap < reach;
        if overlapping_ahead && separation - width < SQUEEZED
            || level_or_ahead && squeezed && separation < ALONGSIDE + width
        {
            target_speed = target_speed.min(rival.speed - 1.0);
        }
        // Closer than side-by-side spacing counts as our lane for following:
        // a car the corridor had to drop is handled by speed.
        let same_lane = separation < ALONGSIDE;
        if rival.gap > 0.0 && same_lane {
            let room = rival.gap - FOLLOW_GAP;
            let braking =
                (speed * speed - rival.speed * rival.speed).max(0.0) / (2.0 * FOLLOW_DECEL);
            let allowed = (room - braking) / FOLLOW_TIME;
            target_speed = target_speed.min(rival.speed + allowed.max(-rival.speed));
        }
    }
    let (throttle, brake) = pedals(target_speed, speed, scale);
    Output {
        input: CarInput {
            steer,
            throttle,
            brake,
            ..CarInput::default()
        },
        corner_brake,
    }
}

/// Usable lateral band given the road edges (relative to the line).
fn usable(lo: f64, hi: f64, edge: f64) -> (f64, f64) {
    let clearance = edge.min((hi - lo) * 0.5);
    (lo + clearance, hi - clearance)
}

fn obstacle(rival: &Rival, line_here: f64, width: f64, margin: f64) -> (f64, f64, f64) {
    let centre = rival.lateral - line_here;
    (
        rival.gap.abs(),
        centre - width * 0.5 - margin,
        centre + width * 0.5 + margin,
    )
}

/// Target speed: braking point test against every station ahead.
fn target_speed(
    plan: &Plan,
    track: &Track,
    car: &Car,
    s: f64,
    v: f64,
    skill: &Skill,
    scale: f64,
) -> f64 {
    let count = plan.speed.len();
    let spacing = track.length / count as f64;
    let here = track.station_at(s);
    // Account for the lost front load before choosing the braking point,
    // including bends that are flat out in clean air.
    let dirty = car.aero.dirty_air();
    let lane = |index: usize| {
        let limit = corner_speed(plan.speed[index % count], skill, scale);
        limit * (1.0 - dirty * super::front_downforce_share(car, limit)).sqrt()
    };
    let s1 = lane(here);
    let v = v.max(0.0);
    let accel = car_accel(car).clamp(0.0, MAX_LEAD_ACCEL);
    let horizon = (v * v / (2.0 * 10.0) + 50.0).min(track.length * 0.5);
    let steps = (horizon / spacing) as usize;
    let mut target = s1;
    let frac = (s.rem_euclid(track.length) - here as f64 * spacing).max(0.0);
    for step in 1..=steps {
        let s2 = lane(here + step);
        if s2 >= v {
            continue;
        }
        let distance = step as f64 * spacing - frac;
        let decel = brake_decel(car, v, s2, s1, skill);
        let t = accel / decel;
        let lead = v * t + 0.5 * accel * t * t;
        let need = lead + (v * v - s2 * s2) / (2.0 * decel);
        let margin =
            ((s1 - s2) * MARGIN_PER_DROP / scale).clamp(0.0, 1.0) * skill.margin * MARGIN_SCALE;
        if distance + plan.late - margin < need {
            target = target.min(s2);
        }
    }
    target.max(MIN_TARGET * scale.min(1.0))
}

/// Corner speed after difficulty bands and per-driver reduction.
fn corner_speed(raw: f64, skill: &Skill, scale: f64) -> f64 {
    let (lo_band, mid_band, hi_band) = (BANDS.0 * scale, BANDS.1 * scale, BANDS.2 * scale);
    let low = (raw * skill.low_factor).max(lo_band);
    let mut v = raw;
    if lo_band < v && v < mid_band {
        v = low;
    } else if mid_band <= v && v < hi_band {
        v = (v * skill.mid_factor).max(low);
    }
    let (skill_lo, skill_hi) = (SKILL_BAND.0 * scale, SKILL_BAND.1 * scale);
    if skill_lo < v && v < skill_hi {
        v = (v * (1.0 - skill.corner)).max(skill_lo);
    }
    v
}

/// Braking deceleration for a stop from `v` to `s2`.
///
/// The reference uses a fixed 46 m/s² times the car's grip multiplier. Here the
/// multiplier is this car's own braking grip over the zone, so a car with less
/// downforce than the reference brakes earlier rather than overshooting.
fn brake_decel(car: &Car, v: f64, s2: f64, s1: f64, skill: &Skill) -> f64 {
    let grip = car_brake_decel(car, (v + s2) * 0.5) / BRAKE_DECEL;
    let drop = (s1 - s2).clamp(BIG_DROP.0, BIG_DROP.1);
    let relief = BIG_DROP_RELIEF * (drop - BIG_DROP.0) / (BIG_DROP.1 - BIG_DROP.0);
    let base = BRAKE_DECEL * (1.0 - skill.braking);
    (grip * (base - relief)).max(5.0)
}

/// Deceleration the car can make at `speed` on its current tyres, m/s².
fn car_brake_decel(car: &Car, speed: f64) -> f64 {
    let spec = &car.spec;
    let tyre = car
        .tyres
        .iter()
        .map(|tyre| tyre.grip(car.setup.compound))
        .fold(f64::INFINITY, f64::min);
    let lift = car.setup.front_lift_area(&spec.aero) + car.setup.rear_lift_area(&spec.aero);
    let drag = car.setup.drag_area(&spec.aero);
    let q = 0.5 * crate::car::AIR_DENSITY * speed * speed;
    let normal = spec.mass * crate::car::GRAVITY + q * lift;
    // Same braking share of the friction budget as the lap plan.
    (spec.tyre_friction * tyre * 0.76 * normal + q * drag) / spec.mass
}

/// Forward acceleration of the car, m/s².
fn car_accel(car: &Car) -> f64 {
    car.acceleration.x
}

/// Throttle and brake for a target speed.
fn pedals(target: f64, speed: f64, scale: f64) -> (f64, f64) {
    if speed < target {
        let throttle = if speed >= FULL_THROTTLE * scale {
            1.0
        } else {
            ((target - speed) / THROTTLE_BAND).clamp(0.0, 1.0)
        };
        (throttle, 0.0)
    } else {
        (0.0, 1.0)
    }
}

/// Free space on the road after subtracting obstacles.
#[derive(Clone, Debug)]
struct Corridor {
    lo: f64,
    hi: f64,
    below: Option<Gap>,
    line: Option<Gap>,
    above: Option<Gap>,
}

impl Corridor {
    fn new(lo: f64, hi: f64) -> Self {
        let whole = |kind| Some(Gap { kind, lo, hi });
        Self {
            lo,
            hi,
            below: whole(GapKind::Below),
            line: whole(GapKind::Line),
            above: whole(GapKind::Above),
        }
    }

    fn get(&self, kind: GapKind) -> Gap {
        let found = match kind {
            GapKind::Below => self.below,
            GapKind::Line => self.line,
            GapKind::Above => self.above,
            GapKind::Free => None,
        };
        found.unwrap_or(Gap {
            kind: GapKind::Free,
            lo: self.lo,
            hi: self.hi,
        })
    }

    /// Remove `[lo, hi]` from every gap.
    fn subtract(&mut self, lo: f64, hi: f64) {
        let clip = |gap: &mut Option<Gap>, keep_below: bool| {
            if let Some(g) = gap {
                if keep_below {
                    g.hi = g.hi.min(lo);
                } else {
                    g.lo = g.lo.max(hi);
                }
                if g.hi <= g.lo {
                    *gap = None;
                }
            }
        };
        if hi <= self.lo || lo >= self.hi {
            return;
        }
        // Keep the two outside routes independently of the centre route.
        clip(&mut self.below, true);
        clip(&mut self.above, false);
        if hi < 0.0 {
            clip(&mut self.line, false);
        } else if lo > 0.0 {
            clip(&mut self.line, true);
        } else {
            self.line = None;
        }
    }

    /// Gap to use, or `None` when nothing usable is left.
    fn choose(
        &self,
        previous: GapKind,
        lateral: f64,
        ahead_lo: f64,
        ahead_hi: f64,
    ) -> Option<GapKind> {
        let gaps: Vec<Gap> = [self.below, self.line, self.above]
            .into_iter()
            .flatten()
            .filter(Gap::wide)
            .collect();
        // Keep the current gap while we are in it and it holds the line.
        if let Some(current) = gaps.iter().find(|gap| gap.kind == previous) {
            if current.contains(lateral) && current.contains(0.0) {
                return Some(previous);
            }
        }
        // Any wide gap containing the racing line.
        if let Some(gap) = gaps.iter().find(|gap| gap.contains(0.0)) {
            return Some(gap.kind);
        }
        // The inside of the next corner: the side the line ahead sits closest to.
        let inside = if ahead_hi.abs() <= ahead_lo.abs() {
            GapKind::Above
        } else {
            GapKind::Below
        };
        if let Some(gap) = gaps.iter().find(|gap| gap.kind == inside) {
            return Some(gap.kind);
        }
        // Otherwise the gap we are in, else the nearest.
        if let Some(gap) = gaps.iter().find(|gap| gap.contains(lateral)) {
            return Some(gap.kind);
        }
        gaps.iter()
            .min_by(|a, b| {
                (a.nearest(lateral) - lateral)
                    .abs()
                    .total_cmp(&(b.nearest(lateral) - lateral).abs())
            })
            .map(|gap| gap.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_clearance_and_outer_routes_survive_off_line_traffic() {
        assert!(usable(-11., 1., 1.4).1 < -0.39);
        assert!(usable(-1., 11., 1.4).0 > 0.39);
        let mut corridor = Corridor::new(-7., 7.);
        corridor.subtract(-4., -2.);
        corridor.subtract(2., 4.);
        assert_eq!(corridor.below.unwrap().hi, -4.);
        assert_eq!(corridor.above.unwrap().lo, 4.);
        assert_eq!(
            (corridor.line.unwrap().lo, corridor.line.unwrap().hi),
            (-2., 2.)
        );
    }

    #[test]
    fn straddling_car_splits_road_into_two_gaps() {
        let mut corridor = Corridor::new(-5.0, 5.0);
        corridor.subtract(-1.0, 1.5);
        assert!(corridor.line.is_none());
        let below = corridor.below.unwrap();
        let above = corridor.above.unwrap();
        assert_eq!((below.lo, below.hi), (-5.0, -1.0));
        assert_eq!((above.lo, above.hi), (1.5, 5.0));
    }

    #[test]
    fn prefers_inside_of_next_corner_when_line_is_blocked() {
        let mut corridor = Corridor::new(-5.0, 5.0);
        corridor.subtract(-1.0, 1.0);
        // Line ahead sits near the + edge: the corner turns that way.
        assert_eq!(
            corridor.choose(GapKind::Free, 0.0, -6.0, 1.0),
            Some(GapKind::Above)
        );
        assert_eq!(
            corridor.choose(GapKind::Free, 0.0, -1.0, 6.0),
            Some(GapKind::Below)
        );
    }

    #[test]
    fn narrow_gaps_are_unusable() {
        let mut corridor = Corridor::new(-2.0, 2.0);
        corridor.subtract(-1.0, 1.0);
        assert_eq!(corridor.choose(GapKind::Free, 0.0, -2.0, 2.0), None);
    }

    #[test]
    fn overspeed_is_full_brake_and_underspeed_ramps_throttle() {
        assert_eq!(pedals(50.0, 51.0, 1.0), (0.0, 1.0));
        assert_eq!(pedals(50.0, 48.5, 1.0), (0.5, 0.0));
        assert_eq!(pedals(95.0, 91.0, 1.0), (1.0, 0.0));
    }

    #[test]
    fn harder_skill_corners_faster() {
        let fast = Skill::from_profile(DriverProfile {
            pace: 0.985,
            aggression: 0.5,
            consistency: 0.96,
        });
        let slow = Skill::from_profile(DriverProfile {
            pace: 0.87,
            aggression: 0.5,
            consistency: 0.88,
        });
        assert!(corner_speed(35.0, &fast, 1.0) > corner_speed(35.0, &slow, 1.0));
        assert_eq!(corner_speed(90.0, &fast, 1.0), 90.0);
    }
}
