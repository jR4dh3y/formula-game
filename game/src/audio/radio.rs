//! One-shot driver reactions. Only the game thread looks at race events.
use super::{pan, place, smoothing, smoothstep, AtomicF32, OnePole, Placement};
use crate::{menu::Screen, Session};
use glam::{DVec3, Vec3Swizzles};
use racecraft_sim::{Car, Phase, RaceEvent};
use std::sync::atomic::{AtomicU32, Ordering};

// One registry keeps the atomic command, recording and subtitle in sync.
macro_rules! clips {
    ($($id:ident $owner:literal $file:literal $caption:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Clip { $($id),+ }
        const CLIPS: &[&[u8]] = &[$(include_bytes!(concat!("../../audio/radio/", $file, ".pcm"))),+];
        impl Clip {
            fn owner(self) -> &'static str {
                match self { $(Self::$id => $owner),+ }
            }
            fn caption(self) -> &'static str {
                match self { $(Self::$id => $caption),+ }
            }
            fn duration(self) -> f64 {CLIPS[self as usize].len() as f64 / 32000.}
        }
    };
}
// Spoken lines belong to one driver. Songs, chants and commentary are
// associated with their subject. The instrumental Mercedes cue is team-wide.
clips! {
    Dutch "verstappen" "dutch" "Dutch anthem",
    Lovely "verstappen" "lovely" "Simply lovely!",
    Legend "verstappen" "legend" "Checo is a legend!",
    Yes "verstappen" "max_yes" "Yes, guys! Unbelievable!",
    Flying "verstappen" "max_flying" "We're just flying!",
    Never "verstappen" "max_never" "Never doing that again!",
    Mercedes "mercedes" "mercedes" "Mercedes anthem",
    Engine "russell" "engine" "I like this engine!",
    Yabba "russell" "george_yabba" "Yabba dabba doo!",
    Team "russell" "george_team" "Good team result!",
    Kimi "russell" "george_kimi" "Kimi!",
    Answer "antonelli" "kimi_yes" "Yes?",
    Space "alonso" "space" "You have to leave a space!",
    Disconnect "alonso" "disconnect" "I'll disconnect the radio!",
    Quiet "alonso" "quiet" "No more radio!",
    No "leclerc" "no" "NOOO!",
    Stupid "leclerc" "stupid" "I am stupid...",
    Water "leclerc" "charles_water" "My seat is full of water!",
    Leak "leclerc" "charles_leak" "Is there a leakage?",
    Broken "norris" "broken" "It's broken!",
    Friday "norris" "lando_friday" "It's Friday then!",
    Bird "norris" "lando_bird" "It's like a bird, man!",
    Chat "norris" "lando_chat" "It's happening, chat!",
    Destroyed "hadjar" "destroyed" "I destroyed the car!",
    Joke "hadjar" "hadjar_joke" "It's a joke!",
    Man "hadjar" "hadjar_man" "No, man!",
    Believe "hadjar" "hadjar_believe" "Can you believe it?",
    Lawson "lawson" "lawson_song" "I'm Liam Lawson!",
    Careful "piastri" "oscar_careful" "Stop telling me to be careful!",
    Smooth "sainz" "smooth" "Smooooth operator!",
    Pierre "gasly" "pierre" "Pierre Gaslyyy!",
    Nico "hulkenberg" "nico" "Nico Hülkenberg!",
    Checo "perez" "checo" "La la la...",
    Through "hamilton" "through" "Through goes Hamilton!",
}

use Clip::*;

pub(super) const VOICES: usize = 4;
const STOP: u32 = u32::MAX;

#[derive(Default)]
struct Feed {
    command: AtomicU32,
    gain: AtomicF32,
    pan: AtomicF32,
    pitch: AtomicF32,
    cutoff: AtomicF32,
}

impl Feed {
    fn position(&self, p: Placement, volume: f32) {
        self.gain
            .set(volume * volume * (1. - smoothstep(5., 55., p.distance as f32)));
        self.pan.set((p.pan * 1.6).clamp(-1., 1.));
        self.pitch.set(p.doppler);
        // A car directly behind has the same stereo balance as one ahead.
        // Soften the highs behind the listener and as the car recedes.
        self.cutoff
            .set(12000. / (1. + 3. * p.rear + p.distance as f32 / 30.));
    }
}

#[derive(Default)]
pub(super) struct Channel([Feed; VOICES]);

#[derive(Default)]
struct Rival {
    spinning: bool,
    next: f64,
    chat_after: f64,
    remaining: f64,
}

#[derive(Default)]
pub(super) struct Director {
    seen: usize,
    time: f64,
    rivals: Vec<Rival>,
    sources: [Option<(usize, Clip)>; VOICES],
    opening: usize,
    next_chat: f64,
    exchange: usize,
    reply: Option<(f64, usize, Clip)>,
    rotation: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Moment {
    LostPlace,
    PassedPlayer,
    Dive,
    Contact,
    Spin,
}

impl Clip {
    fn matches(self, session: &Session, index: usize) -> bool {
        session
            .identities
            .get(index)
            .and_then(Option::as_ref)
            .is_some_and(|id| {
                if self == Mercedes {
                    id.team == self.owner()
                } else {
                    id.driver == self.owner()
                }
            })
    }
}

fn chatter_line(driver: &str, turn: usize) -> Option<Clip> {
    let choices: &[Clip] = match driver {
        "verstappen" => &[Flying, Lovely, Yes],
        "alonso" => &[Quiet, Disconnect],
        "russell" => &[Engine, Team, Yabba],
        "norris" => &[Chat, Bird, Friday],
        "leclerc" => &[Leak, Water],
        "hadjar" => &[Joke, Man, Believe],
        "lawson" => &[Lawson],
        "sainz" => &[Smooth],
        "piastri" => &[Careful],
        "perez" => &[Checo],
        _ => return None,
    };
    Some(choices[turn % choices.len()])
}

fn reaction(driver: &str, team: &str, moment: Moment, rotation: usize) -> Option<Clip> {
    use Moment::*;
    Some(match (driver, moment) {
        (_, Dive | Contact) if team == "mercedes" => Mercedes,
        ("verstappen", PassedPlayer | Dive) => Dutch,
        ("verstappen", Contact | Spin | LostPlace) => Never,
        ("alonso", Contact | LostPlace) => Space,
        ("alonso", PassedPlayer) => Disconnect,
        ("alonso", Spin) => Quiet,
        ("leclerc", LostPlace | Spin) => No,
        ("leclerc", Contact) => Stupid,
        ("norris", Contact | Spin) => Broken,
        ("norris", PassedPlayer) => Friday,
        ("hadjar", Contact | Spin) => Destroyed,
        ("hadjar", LostPlace) => Believe,
        ("sainz", PassedPlayer | Dive) => Smooth,
        ("hamilton", PassedPlayer) => Through,
        ("gasly", PassedPlayer) => Pierre,
        ("hulkenberg", PassedPlayer) => Nico,
        ("perez", PassedPlayer) => Checo,
        ("russell", PassedPlayer) => Yabba,
        ("lawson", PassedPlayer | Dive) => Lawson,
        ("piastri", Contact | LostPlace) => Careful,
        (_, PassedPlayer | LostPlace) => return chatter_line(driver, rotation),
        _ => return None,
    })
}

fn involved(event: &RaceEvent, player: usize) -> Option<(usize, Moment)> {
    match *event {
        RaceEvent::Overtake { entrant, passed } if passed == player => {
            Some((entrant, Moment::PassedPlayer))
        }
        RaceEvent::Overtake { entrant, passed } if entrant == player => {
            Some((passed, Moment::LostPlace))
        }
        RaceEvent::Contact { a, b: Some(b), .. } if a == player => Some((b, Moment::Contact)),
        RaceEvent::Contact { a, b: Some(b), .. } if b == player => Some((a, Moment::Contact)),
        _ => None,
    }
}

// Anticipate the pass so the approach is audible before the cars draw level.
fn diving(me: &Car, other: &Car) -> bool {
    let gap = (me.position - other.position).xz();
    let behind = gap.dot(me.forward());
    let closing = (other.velocity - me.velocity).dot(me.forward());
    behind > 0.
        && behind < 24.
        && gap.dot(me.left()).abs() < 5.
        && closing > 6.
        && behind / closing < 1.2
        && other.forward_speed() > 15.
}

impl super::GameAudio {
    pub(crate) fn lines(&self) -> impl Iterator<Item = (usize, &'static str)> + '_ {
        self.radio
            .sources
            .iter()
            .flatten()
            .map(|&(i, clip)| (i, clip.caption()))
    }
}

fn driver(session: &Session, index: usize) -> &str {
    session
        .identities
        .get(index)
        .and_then(Option::as_ref)
        .map_or("", |id| &id.driver)
}

impl Director {
    // A reply belongs to the other car. Drop it if that car has left earshot.
    fn chatter(&mut self, session: &Session, nearby: &[usize]) -> Option<(usize, Clip)> {
        let t = session.race.time;
        if let Some((due, index, clip)) = self.reply {
            if t < due {
                return None;
            }
            self.reply = None;
            if t - due < 0.6 && nearby.contains(&index) && clip.matches(session, index) {
                return Some((index, clip));
            }
        }
        const START: [f64; 4] = [0.12, 0.66, 1.22, 2.02];
        if t < 3. {
            if t < *START.get(self.opening)? {
                return None;
            }
            self.opening += 1;
            return nearby
                .iter()
                .find_map(|&i| chatter_line(driver(session, i), 0).map(|line| (i, line)));
        }
        if t < self.next_chat.max(6.) || self.sources.iter().flatten().count() >= 2 {
            return None;
        }
        let cars = &session.race.entrants;
        let (from, to, line, response) = nearby.iter().enumerate().find_map(|(pos, &first)| {
            nearby[pos + 1..].iter().find_map(|&second| {
                if cars[first].car.position.distance(cars[second].car.position) >= 16. {
                    return None;
                }
                let (a, b) = if self.exchange.is_multiple_of(2) {
                    (first, second)
                } else {
                    (second, first)
                };
                let da = driver(session, a);
                let db = driver(session, b);
                Some(match (da, db) {
                    ("verstappen", "perez") => (a, b, Legend, Checo),
                    ("perez", "verstappen") => (b, a, Legend, Checo),
                    ("russell", "antonelli") => (a, b, Kimi, Answer),
                    ("antonelli", "russell") => (b, a, Kimi, Answer),
                    _ => (
                        a,
                        b,
                        chatter_line(da, self.exchange + 1)?,
                        chatter_line(db, self.exchange + 1)?,
                    ),
                })
            })
        })?;
        self.exchange = self.exchange.wrapping_add(1);
        self.next_chat = t + 8. + (self.exchange % 5) as f64;
        self.reply = Some((t + line.duration() * 0.88, to, response));
        Some((from, line))
    }

    pub(super) fn update(
        &mut self,
        session: &Session,
        channel: &Channel,
        volume: f32,
        right: DVec3,
    ) {
        let race = &session.race;
        let start = self.seen;
        self.seen = race.events.len();
        let rewind = race.time + 0.1 < self.time;
        let elapsed = (race.time - self.time).max(0.);
        self.time = race.time;
        let player = session.player;
        let me = &race.entrants[player];
        if rewind
            || !session.ready
            || volume == 0.
            || me.ghost > 0.
            || !matches!(race.phase, Phase::Racing | Phase::Finishing)
        {
            self.rivals.clear();
            self.sources.fill(None);
            self.reply = None;
            self.opening = 0;
            self.next_chat = 0.;
            for feed in &channel.0 {
                feed.command.store(STOP, Ordering::Relaxed);
            }
            return;
        }
        if session.paused || session.screen != Screen::Racing {
            return;
        }
        let car = &me.car;
        let velocity = DVec3::new(car.velocity.x, 0., car.velocity.y);
        let listener = car.position + DVec3::Y * 0.5;
        for (source, feed) in self.sources.iter_mut().zip(&channel.0) {
            let Some((index, clip)) = *source else {
                continue;
            };
            if let Some(other) = race
                .entrants
                .get(index)
                .filter(|_| clip.matches(session, index))
            {
                let p = place(&other.car, listener, right, velocity);
                let state = &mut self.rivals[index];
                state.remaining -= elapsed * f64::from(p.doppler);
                if other.ghost == 0. && p.distance < 55. && state.remaining > 0. {
                    feed.position(p, volume);
                    continue;
                }
            }
            self.rivals[index].remaining = 0.;
            *source = None;
            feed.command.store(STOP, Ordering::Relaxed);
        }
        self.rivals.resize_with(race.entrants.len(), Rival::default);
        let events = race.events.get(start..).unwrap_or(&race.events);
        let mut best = None;
        let mut nearby = [0; 4];
        let mut count = 0;
        for (index, other) in race.entrants.iter().enumerate() {
            if index == player {
                continue;
            }
            let state = &mut self.rivals[index];
            let rival = &other.car;
            let spinning = rival.speed() > 8.
                && rival.yaw_rate.abs() > 1.5
                && rival.forward_speed().abs() < rival.speed() * 0.8;
            let spin = spinning && !state.spinning;
            state.spinning = spinning;
            let distance = car.position.distance(rival.position);
            if distance > 30.
                || other.ghost > 0.
                || other.timing.finish_time.is_some()
                || state.next > race.time
                || me.timing.finish_time.is_some()
            {
                continue;
            }
            if state.chat_after <= race.time
                && distance <= 24.
                && state.remaining <= 0.
                && (driver(session, index) == "antonelli"
                    || chatter_line(driver(session, index), 0).is_some())
            {
                let pos = nearby[..count].partition_point(|&i: &usize| {
                    car.position.distance(race.entrants[i].car.position) < distance
                });
                if pos < nearby.len() {
                    nearby[pos..].rotate_right(1);
                    nearby[pos] = index;
                    count = (count + 1).min(nearby.len());
                }
            }
            let (driver, team) = session
                .identities
                .get(index)
                .and_then(Option::as_ref)
                .map_or(("", ""), |id| (id.driver.as_str(), id.team.as_str()));
            let moment = if spin {
                Moment::Spin
            } else if (team == "mercedes" || matches!(driver, "verstappen" | "lawson" | "sainz"))
                && diving(car, rival)
            {
                Moment::Dive
            } else {
                let Some(event) = events
                    .iter()
                    .filter_map(|e| involved(e, player))
                    .filter_map(|(i, m)| (index == i).then_some(m))
                    .max()
                else {
                    continue;
                };
                event
            };
            if let Some(clip) = reaction(driver, team, moment, self.rotation) {
                if best.is_none_or(|(m, d, _, _)| moment > m || (moment == m && distance < d)) {
                    best = Some((moment, distance, index, clip));
                }
            }
        }
        let free = self.sources.iter().position(Option::is_none);
        let (slot, index, clip) = if let Some((_, _, index, clip)) = best {
            // A race incident can cut off the driver's own small talk.
            let Some(slot) = self
                .sources
                .iter()
                .position(|s| s.is_some_and(|(i, _)| i == index))
                .or(free)
            else {
                return;
            };
            if self.reply.is_some_and(|(_, i, _)| i == index) {
                self.reply = None;
            }
            self.rivals[index].next = race.time + 12.;
            (slot, index, clip)
        } else {
            let Some(slot) = free else { return };
            let Some((index, clip)) = self.chatter(session, &nearby[..count]) else {
                return;
            };
            self.rivals[index].chat_after = race.time + 4.;
            (slot, index, clip)
        };
        // Check every playback path, including replies scheduled before a roster change.
        if !clip.matches(session, index) {
            return;
        }
        self.sources[slot] = Some((index, clip));
        self.rivals[index].remaining = clip.duration();
        self.rotation = self.rotation.wrapping_add(1);
        let feed = &channel.0[slot];
        feed.position(
            place(&race.entrants[index].car, listener, right, velocity),
            volume,
        );
        feed.command.store(clip as u32 + 1, Ordering::Release);
    }
}

#[derive(Default)]
struct Voice {
    clip: &'static [u8],
    cursor: f64,
    step: f64,
    target_step: f64,
    gains: [f32; 2],
    targets: [f32; 2],
    filter: OnePole,
}

impl Voice {
    fn read(&mut self, feed: &Feed) {
        let command = feed.command.swap(0, Ordering::Acquire);
        if command == STOP {
            *self = Self::default();
            return;
        }
        self.target_step = feed.pitch.get() as f64 / 3.;
        if command != 0 {
            self.clip = CLIPS[command as usize - 1];
            self.cursor = 0.;
            self.step = self.target_step;
            self.gains = [0.; 2];
            self.filter = OnePole::default();
        }
        self.filter.tune(feed.cutoff.get());
        let (l, r) = pan(feed.pan.get());
        let gain = feed.gain.get();
        self.targets = [l * gain, r * gain];
    }

    fn mix(&mut self, output: &mut [f32; 2]) {
        let i = self.cursor as usize * 2;
        if i >= self.clip.len() {
            return;
        }
        let read = |i| i16::from_le_bytes([self.clip[i], self.clip[i + 1]]) as f32 / 32768.;
        let a = read(i);
        let b = if i + 2 < self.clip.len() {
            read(i + 2)
        } else {
            0.
        };
        let sample = self
            .filter
            .process(a + (b - a) * self.cursor.fract() as f32);
        self.step += (self.target_step - self.step) * smoothing(0.015) as f64;
        self.cursor += self.step;
        for (side, out) in output.iter_mut().enumerate() {
            self.gains[side] += (self.targets[side] - self.gains[side]) * smoothing(0.01);
            *out += sample * self.gains[side];
        }
    }
}

#[derive(Default)]
pub(super) struct Playback([Voice; VOICES]);

impl Playback {
    pub(super) fn read(&mut self, channel: &Channel) {
        for (voice, feed) in self.0.iter_mut().zip(&channel.0) {
            voice.read(feed);
        }
    }

    pub(super) fn sample(&mut self, paused: bool) -> (f32, f32) {
        let mut output = [0.; 2];
        if !paused {
            for voice in &mut self.0 {
                voice.mix(&mut output);
            }
        }
        (output[0], output[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;

    fn field(driver: &str, team: &str) -> Session {
        let mut s = crate::tests::session();
        s.ready = true;
        s.race.phase = Phase::Racing;
        s.race.time = 0.;
        s.race.entrants[0].car.yaw = 0.;
        s.race.entrants.push(s.race.entrants[0].clone());
        s.identities.push(Some(crate::teams::Identity {
            team: team.into(),
            driver: driver.into(),
            name: driver.into(),
            abbr: String::new(),
            team_short: String::new(),
            primary: [0; 3],
        }));
        s
    }

    #[test]
    fn every_event_and_opening_uses_only_the_selected_driver() {
        use Moment::*;
        for (name, team) in [
            ("russell", "mercedes"),
            ("antonelli", "mercedes"),
            ("leclerc", "ferrari"),
            ("verstappen", "redbull"),
            ("alonso", "astonmartin"),
            ("norris", "mclaren"),
            ("hadjar", "redbull"),
            ("piastri", "mclaren"),
            ("sainz", "williams"),
            ("lawson", "racingbulls"),
            ("hamilton", "ferrari"),
            ("perez", "cadillac"),
            ("gasly", "alpine"),
            ("hulkenberg", "audi"),
            ("", ""),
            ("unknown", ""),
        ] {
            let session = field(name, team);
            for turn in 0..8 {
                for clip in [LostPlace, PassedPlayer, Dive, Contact, Spin]
                    .into_iter()
                    .filter_map(|m| reaction(name, team, m, turn))
                    .chain(chatter_line(name, turn))
                {
                    assert!(clip.matches(&session, 1), "{name}: {clip:?}");
                }
            }
            assert_eq!(Engine.matches(&session, 1), name == "russell");
            assert_eq!(Quiet.matches(&session, 1), name == "alonso");
            assert_eq!(Disconnect.matches(&session, 1), name == "alonso");
            assert_eq!(Lawson.matches(&session, 1), name == "lawson");
        }
        assert_eq!(
            reaction("lawson", "racingbulls", PassedPlayer, 0),
            Some(Lawson)
        );
        assert!(reaction("", "", Spin, 0).is_none());
    }

    #[test]
    fn identity_change_cancels_active_and_pending_speech() {
        let mut s = field("russell", "mercedes");
        s.race.entrants.push(s.race.entrants[0].clone());
        s.identities
            .push(field("antonelli", "mercedes").identities[1].clone());
        let mut director = Director::default();
        let channel = Channel::default();
        s.race.time = 7.;
        director.update(&s, &channel, 1., DVec3::X);
        assert_eq!(director.sources[0], Some((1, Kimi)));
        assert_eq!(director.reply.unwrap().2, Answer);
        s.identities[1] = field("norris", "mclaren").identities[1].clone();
        s.identities[2] = field("verstappen", "redbull").identities[1].clone();
        s.race.time += Kimi.duration() * 0.9;
        director.update(&s, &channel, 1., DVec3::X);
        assert!(director.sources.iter().all(Option::is_none));
        assert!(director.reply.is_none());
        assert_eq!(channel.0[0].command.load(Ordering::Relaxed), STOP);
    }

    #[test]
    fn grid_chatter_overlaps_and_contact_interrupts_the_speaker() {
        let mut s = field("alonso", "astonmartin");
        s.race.entrants.push(s.race.entrants[0].clone());
        s.identities
            .push(field("russell", "mercedes").identities[1].clone());
        s.race.entrants[1].car.position.x += 3.;
        s.race.entrants[2].car.position.x -= 6.;
        let mut director = Director::default();
        let channel = Channel::default();
        for t in [0.2, 0.7] {
            s.race.time = t;
            director.update(&s, &channel, 1., DVec3::X);
        }
        assert_eq!(director.sources[..2], [Some((1, Quiet)), Some((2, Engine))]);
        s.race.events.push(RaceEvent::Contact {
            a: 0,
            b: Some(1),
            impulse: 2500.,
        });
        director.update(&s, &channel, 1., DVec3::X);
        assert_eq!(director.sources[..2], [Some((1, Space)), Some((2, Engine))]);
        director.update(&s, &channel, 0., DVec3::X);
        assert!(director.sources.iter().all(Option::is_none));
    }

    #[test]
    fn nearby_cars_reply_only_while_in_range() {
        for leave in [false, true] {
            let mut s = field("sainz", "williams");
            s.race.entrants.push(s.race.entrants[0].clone());
            s.identities
                .push(field("norris", "mclaren").identities[1].clone());
            s.race.entrants[1].car.position.x += 4.;
            s.race.entrants[2].car.position.x -= 5.;
            let mut director = Director::default();
            let channel = Channel::default();
            s.race.time = 7.;
            director.update(&s, &channel, 1., DVec3::X);
            assert_eq!(director.sources[0], Some((1, Smooth)));
            if leave {
                s.race.entrants[2].car.position.x -= 50.;
            }
            s.race.time += Smooth.duration() * 0.9;
            director.update(&s, &channel, 1., DVec3::X);
            assert_eq!(director.sources[1], (!leave).then_some((2, Bird)));
        }
    }

    #[test]
    fn race_event_reaches_the_bevy_stereo_mix_and_follows_the_car() {
        use super::super::{setup, update, Frontend, GameAudio, Mixer, Options, Soundscape};
        use bevy::prelude::*;

        let mut session = field("alonso", "astonmartin");
        let (eye, look) = session.camera.listener();
        let forward = (look - eye).with_y(0.).normalize();
        let right = forward.cross(DVec3::Y);
        let origin = session.race.entrants[0].car.position;
        session.race.entrants[1].car.position = origin + right * 5.;
        session.race.events.push(RaceEvent::Contact {
            a: 0,
            b: Some(1),
            impulse: 2500.,
        });
        let options = Options::parse(std::iter::empty()).unwrap();
        let mut frontend = Frontend::new(&options);
        frontend.audio.engine_volume = 0.;
        frontend.audio.opponents = 0.;
        frontend.audio.effects = 0.;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Soundscape>>()
            .insert_resource(session)
            .insert_resource(frontend)
            .insert_resource(options)
            .init_resource::<crate::sky::Storm>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Startup, setup)
            .add_systems(Update, update);
        app.update();
        let shared = app.world().resource::<GameAudio>().shared.clone();
        let mut mixer = Mixer::new(shared.clone());
        let mut energy = || {
            let mut sum = [0.; 2];
            for _ in 0..24000 {
                let (l, r) = mixer.frame();
                sum[0] += l * l;
                sum[1] += r * r;
            }
            sum
        };
        let [l, r] = energy();
        assert!(r > 4. * l && r > 1.);
        let mut move_to = |offset| {
            app.world_mut().resource_mut::<Session>().race.entrants[1]
                .car
                .position = origin + offset;
            app.update();
            shared.radio.0[0].cutoff.get()
        };
        move_to(-right * 5.);
        let [l, r] = energy();
        assert!(l > 4. * r && l > 1.);
        assert!(move_to(-forward * 6.) < move_to(forward * 6.));
        move_to(right * 60.);
        // Let the mastering filters ring down after the source goes silent.
        energy();
        assert_eq!(energy(), [0., 0.]);

        // Disable chat during a fresh incident while leaving master audio on.
        let mut session = app.world_mut().resource_mut::<Session>();
        session.race.time += 20.;
        session.race.entrants[1].car.position = origin + right * 4.;
        session.race.events.push(RaceEvent::Contact {
            a: 0,
            b: Some(1),
            impulse: 2500.,
        });
        app.update();
        assert!(app.world().resource::<GameAudio>().lines().next().is_some());
        app.world_mut()
            .resource_mut::<Frontend>()
            .audio
            .proximity_chat = false;
        app.update();
        assert!(app.world().resource::<GameAudio>().lines().next().is_none());
        energy();
        assert_eq!(energy(), [0., 0.]);
    }

    #[test]
    fn spins_trigger_once_without_contact_and_normal_turning_is_quiet() {
        for (driver, clip) in [("norris", Broken), ("hadjar", Destroyed), ("leclerc", No)] {
            let mut s = field(driver, "");
            let mut director = Director::default();
            let channel = Channel::default();
            let mut playback = Playback::default();
            let car = &mut s.race.entrants[1].car;
            car.velocity = DVec2::Y * 35.;
            car.yaw_rate = 2.;
            director.update(&s, &channel, 1., DVec3::X);
            playback.read(&channel);
            assert!(playback.0[0].clip.is_empty());
            s.race.entrants[1].car.velocity = DVec2::X * 35.;
            director.update(&s, &channel, 1., DVec3::X);
            playback.read(&channel);
            assert!(playback.0[0].clip == CLIPS[clip as usize]);
            s.race.time = 14.;
            director.update(&s, &channel, 1., DVec3::X);
            playback.read(&channel);
            assert!(playback.0[0].clip.is_empty());
        }
    }

    #[test]
    fn contact_and_approach_use_the_rival_identity() {
        for (driver, team, clip) in [
            ("alonso", "astonmartin", Space),
            ("antonelli", "mercedes", Mercedes),
            ("leclerc", "ferrari", Stupid),
        ] {
            let mut s = field(driver, team);
            let channel = Channel::default();
            s.race.events.push(RaceEvent::Contact {
                a: 1,
                b: Some(0),
                impulse: 2500.,
            });
            Director::default().update(&s, &channel, 1., DVec3::X);
            assert_eq!(
                channel.0[0].command.load(Ordering::Relaxed),
                clip as u32 + 1
            );
        }
        for (driver, team, clip) in [
            ("verstappen", "redbull", Dutch),
            ("russell", "mercedes", Mercedes),
        ] {
            let mut s = field(driver, team);
            let channel = Channel::default();
            s.race.entrants[1].car.position.z -= 15.;
            s.race.entrants[1].car.velocity = DVec2::Y * 25.;
            Director::default().update(&s, &channel, 1., DVec3::X);
            assert_eq!(
                channel.0[0].command.load(Ordering::Relaxed),
                clip as u32 + 1
            );
        }
    }

    #[test]
    fn a_pass_tracks_pitch_side_pause_and_distance() {
        let mut s = field("verstappen", "redbull");
        let mut director = Director::default();
        let channel = Channel::default();
        let mut playback = Playback::default();
        let origin = s.race.entrants[0].car.position;
        s.race.entrants[1].car.position = origin + DVec3::new(4., 0., -12.);
        s.race.entrants[1].car.velocity = DVec2::Y * 30.;
        director.update(&s, &channel, 1., DVec3::X);
        playback.read(&channel);
        assert!(playback.0[0].step > 1. / 3.);
        assert_eq!(playback.sample(true), (0., 0.));
        assert_eq!(playback.0[0].cursor, 0.);
        let mut energy = [0., 0.];
        for _ in 0..24000 {
            let (l, r) = playback.sample(false);
            energy[0] += l * l;
            energy[1] += r * r;
        }
        assert!(energy[1] > energy[0] && energy[1] > 1.);
        s.race.entrants[1].car.position.z += 24.;
        s.race.events.push(RaceEvent::Overtake {
            entrant: 1,
            passed: 0,
        });
        director.update(&s, &channel, 1., DVec3::X);
        playback.read(&channel);
        assert!(playback.0[0].target_step < 1. / 3.);
        assert!(playback.0[0].cursor > 0.);
        assert!(playback.0[1].clip.is_empty());
        s.race.entrants[1].car.position.z += 50.;
        director.update(&s, &channel, 1., DVec3::X);
        playback.read(&channel);
        assert_eq!(playback.sample(false), (0., 0.));
    }

    #[test]
    #[ignore = "writes a stereo listening sample"]
    fn export_proximity_demo() {
        let mut samples = Vec::new();
        for (driver, team, side) in [("verstappen", "redbull", 3.), ("russell", "mercedes", -3.)] {
            let mut s = field(driver, team);
            let mut director = Director::default();
            let channel = Channel::default();
            let mut playback = Playback::default();
            let origin = s.race.entrants[0].car.position;
            s.race.entrants[1].car.velocity = DVec2::Y * 20.;
            for frame in 0..240 {
                s.race.time = frame as f64 / 60.;
                s.race.entrants[1].car.position =
                    origin + DVec3::new(side, 0., 20. * s.race.time - 23.);
                director.update(&s, &channel, 1., DVec3::X);
                playback.read(&channel);
                for _ in 0..800 {
                    let (l, r) = playback.sample(false);
                    samples.extend([(l * 32767.) as i16, (r * 32767.) as i16]);
                }
            }
        }
        std::fs::write(
            std::env::temp_dir().join("racecraft-proximity.wav"),
            super::super::tests::wav(&samples),
        )
        .unwrap();
    }
}
