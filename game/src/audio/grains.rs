//! Order-tracked exhaust, indexed in two-revolution cycles rather than time.
//! The offline builder measures separate spectra for acceleration and lift.
//! At each half-window a new variation takes over at the same crank phase.
use super::{
    dsp::{smoothstep, Noise},
    engine::Kind,
};

const SAMPLES: usize = 320;
const LENGTH: usize = 12 * SAMPLES;
const HOP: usize = LENGTH / 2;
const VARIATIONS: usize = 8;
const BANDS: usize = 6;
type Bank = [u8; 2 * BANDS * VARIATIONS * LENGTH * 2];

impl Kind {
    fn bank(self) -> &'static Bank {
        match self {
            Self::V6Hybrid => include_bytes!("../../audio/engines/v6.pcm"),
            Self::V8 => include_bytes!("../../audio/engines/v8.pcm"),
            Self::V10 => include_bytes!("../../audio/engines/v10.pcm"),
            Self::V12 => include_bytes!("../../audio/engines/v12.pcm"),
        }
    }
}

pub(super) struct Exhaust {
    noise: Noise,
    offset: f32,
    previous: usize,
    current: usize,
}

impl Exhaust {
    pub fn new(seed: u32) -> Self {
        let mut noise = Noise::new(seed ^ 0x784fbc2d);
        let current = (noise.unit() * VARIATIONS as f32) as usize;
        Self {
            noise,
            offset: 0.,
            previous: (current + 1) % VARIATIONS,
            current,
        }
    }

    pub fn sample(&mut self, kind: Kind, step: f32, speed: f32, load: f32) -> f32 {
        self.offset += step * SAMPLES as f32;
        if self.offset >= HOP as f32 {
            self.offset -= HOP as f32;
            self.previous = self.current;
            self.current =
                (self.current + 1 + (self.noise.unit() * (VARIATIONS - 1) as f32) as usize)
                    % VARIATIONS;
        }
        let i = self.offset as usize;
        let frac = self.offset - i as f32;
        let fade = smoothstep(0., HOP as f32, self.offset);
        let speed = ((speed - 0.48) / 0.096).clamp(0., (BANDS - 1) as f32);
        // Quadratic B-spline in RPM. Three neighbouring spectra share the
        // same shaft phase, so neither a band boundary nor a shift to a lower
        // band swaps the whole exhaust texture at once.
        let center = speed.round() as usize;
        let low = center.saturating_sub(1);
        let high = (center + 1).min(BANDS - 1);
        let x = speed - center as f32;
        let below = 0.5 * (0.5 - x).powi(2);
        let above = 0.5 * (0.5 + x).powi(2);
        let bank = kind.bank();
        let read = |band: usize, grain: usize, index: usize| {
            let at = ((band * VARIATIONS + grain) * LENGTH + index) * 2;
            let a = i16::from_le_bytes([bank[at], bank[at + 1]]) as f32;
            // The departing grain reaches zero weight on the final sample.
            let b = if index + 1 < LENGTH {
                i16::from_le_bytes([bank[at + 2], bank[at + 3]]) as f32
            } else {
                a
            };
            a + (b - a) * frac
        };
        let overlap = |band| {
            let old = read(band, self.previous, i + HOP);
            let new = read(band, self.current, i);
            old + (new - old) * fade
        };
        let layer = |band| {
            let mid = overlap(band + center);
            mid + below * (overlap(band + low) - mid) + above * (overlap(band + high) - mid)
        };
        let mut sample = 0.;
        if load > 0.0001 {
            sample += layer(BANDS) * load.sqrt();
        }
        if load < 0.9999 {
            sample += layer(0) * (1. - load) * 0.51;
        }
        sample / 32768.
    }
}
