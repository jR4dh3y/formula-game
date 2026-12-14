//! Offline driving rewards, bounded rewind history and repeat races.
use crate::{
    menu::{Frontend, Screen},
    options::Options,
    Session,
};
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use racecraft_sim::{race::RaceEvent, Phase, Race};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Progress {
    pub xp: u64,
    pub best: BTreeMap<String, f64>,
}
impl Progress {
    fn save(&self, path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
    pub(crate) fn level(&self) -> u64 {
        1 + self.xp / 2000
    }
}
#[derive(Clone, Default)]
pub struct Score {
    pub banked: u64,
    seen_events: usize,
    chain: u64,
    feats: u64,
    last: u64,
    pub label: String,
    clean_sector: bool,
    clean_lap: bool,
    pub clean_laps: u32,
    sector: usize,
    best: Option<f64>,
    pass: u64,
    tow: u32,
    close: u32,
    speed: u32,
    start: bool,
    /// Latest race tick seen, and the tick the label was set on.
    now: u64,
    shown: u64,
}
/// Ticks a banked or lost notice stays up (2.5 s at 360 Hz).
const NOTICE_TICKS: u64 = 900;
impl Score {
    fn award(&mut self, label: &str, points: u64, tick: u64) {
        self.chain += points;
        self.feats += 1;
        self.last = tick;
        self.label = label.into();
        self.shown = tick;
    }
    fn bank(&mut self) {
        let earned = self.chain * self.feats.clamp(1, 5);
        if earned > 0 {
            self.label = format!("BANKED +{earned}");
            self.shown = self.now;
        }
        self.banked += earned;
        self.chain = 0;
        self.feats = 0;
    }
    fn lose(&mut self) {
        // Only a chain that held points is worth a notice.
        if self.chain > 0 {
            self.label = "CHAIN LOST".into();
            self.shown = self.now;
        }
        self.chain = 0;
        self.feats = 0;
        self.clean_sector = false;
        self.clean_lap = false;
    }
    /// The label to show now: the live chain's feat, or a brief notice.
    fn notice(&self) -> Option<&str> {
        (!self.label.is_empty()
            && (self.chain > 0 || self.now.saturating_sub(self.shown) < NOTICE_TICKS))
            .then_some(self.label.as_str())
    }
    fn tick(&mut self, session: &Session) {
        let race = &session.race;
        let e = &race.entrants[session.player];
        if !matches!(
            race.phase,
            Phase::Racing | Phase::Finishing | Phase::Finished
        ) {
            return;
        }
        let tick = race.tick;
        self.now = tick;
        let dirty = e.car.impact > 0.
            || e.ghost > 0.
            || e.car.track_position.lateral.abs()
                > race.track.stations[e.car.track_position.station].half_width;
        if dirty {
            self.lose();
            self.pass = session.telemetry.reward_pass().unwrap_or(self.pass);
            self.tow = 0;
            self.close = 0;
        }
        if e.timing.sector != self.sector {
            if self.clean_sector {
                self.award("CLEAN SECTOR", 100, tick);
            }
            if session.telemetry.reward_sector_best(self.sector) {
                self.award("PERSONAL SECTOR", 150, tick);
            }
            self.sector = e.timing.sector;
            self.clean_sector = !dirty;
        }
        for event in &race.events[self.seen_events.min(race.events.len())..] {
            if let RaceEvent::LapCompleted { entrant, time, .. } = event {
                if *entrant == session.player {
                    if self.clean_lap {
                        self.clean_laps += 1;
                        self.award("CLEAN LAP", 300, tick);
                    }
                    if self.best.is_none_or(|best| *time < best) {
                        self.award("PERSONAL LAP", 400, tick);
                        self.best = Some(*time);
                    }
                    self.clean_lap = !dirty;
                }
            }
        }
        self.seen_events = race.events.len();
        if !dirty {
            if let Some(until) = session
                .telemetry
                .reward_pass()
                .filter(|until| *until != self.pass)
            {
                self.pass = until;
                self.award("CLEAN PASS", 200, tick);
            }
            let (speed, tow) = session.telemetry.reward_values();
            self.tow = if tow > 0.05 && speed > 100. {
                self.tow + 1
            } else {
                0
            };
            if self.tow >= 1080 {
                self.tow = 0;
                self.award("IN THE TOW", 100, tick);
            }
            let close = race.entrants.iter().enumerate().any(|(i, rival)| {
                i != session.player
                    && rival.car.position.distance(e.car.position) < 12.
                    && speed > 100.
            });
            self.close = if close { self.close + 1 } else { 0 };
            if self.close >= 1800 {
                self.close = 0;
                self.award("CLOSE RACING", 100, tick);
            }
            let band = (speed / 50.) as u32;
            if band >= 4 && band > self.speed {
                self.speed = band;
                self.award("SPEED MARK", 100, tick);
            }
            if !self.start && race.time >= 8. {
                self.start = true;
                if speed > 100. && self.clean_lap {
                    self.award("GOOD START", 150, tick);
                }
            }
        }
        if self.chain > 0 && tick.saturating_sub(self.last) >= 1440 {
            self.bank();
        }
    }
}
struct Snapshot {
    race: Race,
    score: Score,
}
#[derive(Resource, Default)]
pub struct Run {
    last_tick: u64,
    initial: Option<Race>,
    history: VecDeque<Snapshot>,
    pub score: Score,
    pub progress: Progress,
    path: Option<PathBuf>,
    loaded: bool,
    resume: f32,
    held: f32,
    settled: bool,
    show_points: bool,
    earned: u64,
    breakdown: Vec<(String, u64)>,
    error: Option<String>,
    pub restart: bool,
    pub next: bool,
}
fn offline(options: &Options) -> bool {
    options.host.is_none() && options.join.is_none() && options.benchmark.is_none()
}
impl Run {
    pub(crate) fn summary(&self) -> bool {
        self.settled
    }
    pub(crate) fn resuming(&self) -> bool {
        self.resume > 0.
    }
    pub(crate) fn start(&mut self, race: &Race) {
        self.initial = Some(race.clone());
        self.last_tick = race.tick;
        self.score = Score {
            clean_sector: true,
            clean_lap: true,
            ..default()
        };
        self.history.clear();
        self.breakdown.clear();
        self.earned = 0;
        self.settled = false;
        self.show_points = false;
        self.resume = 0.;
        self.held = 0.;
        self.restart = false;
        self.next = false;
    }
    pub fn sample(&mut self, session: &Session, options: &Options, rewind: bool) {
        if !offline(options) {
            return;
        }
        if self.initial.is_none() || session.race.tick < self.last_tick {
            self.start(&session.race);
        }
        if self.settled {
            return;
        }
        self.last_tick = session.race.tick;
        self.score.tick(session);
        if rewind && options.frames.is_none() && session.race.tick.is_multiple_of(180) {
            self.history.push_back(Snapshot {
                race: session.race.clone(),
                score: self.score.clone(),
            });
            while self.history.len() > 13 {
                self.history.pop_front();
            }
        }
    }
    fn load(&mut self, options: &Options) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if cfg!(test)
            || options.quick_race
            || options.frames.is_some()
            || !offline(options)
            || std::env::var_os("F1_SETTINGS").is_some()
        {
            return;
        }
        self.path = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .map(|p| p.join("f1-racecraft/progress.json"));
        if let Some(path) = &self.path {
            match std::fs::read(path) {
                Ok(bytes) => match serde_json::from_slice(&bytes) {
                    Ok(progress) => self.progress = progress,
                    Err(e) => {
                        self.error = Some(format!("Progress unreadable: {e}"));
                        self.path = None;
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    self.error = Some(format!("Progress unavailable: {e}"));
                    self.path = None;
                }
            }
        }
    }
}
fn jump(session: &mut Session, race: Race) {
    session.race = race;
    session.poses = crate::pose::Poses::new(&session.race);
    let mut camera = crate::camera::ChaseCamera::new(&session.race, session.player);
    camera.select(session.camera.mode);
    camera.configure(session.camera.tuning.clone());
    camera.set_cockpit_eye(session.rig.cockpit_eye);
    session.camera = camera;
    session.guidance = crate::driving::Guidance::new(&session.race, session.player);
    session.controls = default();
    session.messages = default();
    session.delta = default();
    session.telemetry = default();
    session.impact = 0.;
    session.pending_impact = 0.;
    session.contacts.clear();
    session.screen = Screen::Racing;
}
pub fn update(
    mut run: ResMut<Run>,
    mut session: ResMut<Session>,
    mut options: ResMut<Options>,
    mut frontend: ResMut<Frontend>,
    input: (Res<ButtonInput<KeyCode>>, Query<&Gamepad>, Res<Time>),
    online: Option<Res<crate::online::Online>>,
) {
    if !offline(&options) || online.as_ref().is_some_and(|o| o.active()) {
        return;
    }
    let (keys, pads, time) = input;
    run.load(&options);
    if matches!(session.screen, Screen::Loading | Screen::Main) {
        return;
    }
    if run.settled && session.screen == Screen::Racing {
        if keys.just_pressed(KeyCode::Escape)
            || pads.iter().any(|p| p.just_pressed(GamepadButton::East))
        {
            frontend.leave_race(&mut session);
            return;
        }
        if keys.just_pressed(KeyCode::ArrowLeft)
            || pads
                .iter()
                .any(|p| p.just_pressed(GamepadButton::LeftTrigger))
        {
            run.show_points = false;
        }
        if keys.just_pressed(KeyCode::ArrowRight)
            || pads
                .iter()
                .any(|p| p.just_pressed(GamepadButton::RightTrigger))
        {
            run.show_points = true;
        }
        if keys.just_pressed(KeyCode::Enter)
            || pads.iter().any(|p| p.just_pressed(GamepadButton::South))
        {
            run.restart = true;
        }
    }
    if !session.ready {
        return;
    }
    if !frontend.rewind {
        run.history.clear();
    }
    if run.resume > 0. {
        run.resume = (run.resume - time.delta_secs()).max(0.);
        session.paused = run.resume > 0. || session.screen != Screen::Racing;
    }
    let available = options.frames.is_none();
    if available && session.screen == Screen::Racing && !run.settled {
        let rewind = keys.just_pressed(KeyCode::KeyZ)
            || pads
                .iter()
                .any(|p| p.just_pressed(GamepadButton::RightThumb));
        if rewind
            && frontend.rewind
            && run.resume == 0.
            && session.race.entrants[session.player]
                .timing
                .finish_time
                .is_none()
        {
            if let Some(snapshot) = run.history.pop_front() {
                jump(&mut session, snapshot.race);
                run.last_tick = session.race.tick;
                run.score = snapshot.score;
                run.score.lose();
                run.history.clear();
                run.resume = 2.;
                session.paused = true;
            }
        }
        let held =
            keys.pressed(KeyCode::KeyT) || pads.iter().any(|p| p.pressed(GamepadButton::LeftThumb));
        run.held = if held {
            run.held + time.delta_secs()
        } else {
            0.
        };
        if run.held >= 1.5 {
            run.restart = true;
            run.held = -1000.;
        }
    }
    if available && (run.restart || run.next) {
        if let Some(mut race) = run.initial.clone() {
            if run.next {
                race.laps = (race.laps + 1).min(30);
                frontend.draft.laps = race.laps;
                options.laps = race.laps;
            }
            race.entrants[session.player].car.assists = frontend.aids;
            let held = run.held.min(0.);
            run.start(&race);
            run.held = held;
            jump(&mut session, race);
            session.paused = false;
        }
        run.restart = false;
        run.next = false;
    }
    if session.race.phase == Phase::Finished {
        session.paused = true;
        if !run.settled
            && session.race.entrants[session.player]
                .timing
                .finish_time
                .is_none()
        {
            run.settled = true;
            run.breakdown.clear();
            run.earned = 0;
        }
    }
    if !run.settled
        && session.race.entrants[session.player]
            .timing
            .finish_time
            .is_some()
    {
        run.score.bank();
        run.settled = true;
        let position = session.race.position_of(session.player);
        let gained = options.grid_slot.saturating_sub(position) as u64;
        let aids = session.race.entrants[session.player].car.assists;
        let bonus =
            ((4. - aids.steering - aids.braking - aids.traction - aids.stability) * 100.) as u64;
        run.breakdown = vec![
            (
                format!("Finish P{position}"),
                500 + (session.race.entrants.len() - position) as u64 * 50,
            ),
            (format!("Positions gained: {gained}"), gained * 100),
            (
                format!("Clean laps: {}", run.score.clean_laps),
                run.score.clean_laps as u64 * 100,
            ),
            ("Banked driving points".into(), run.score.banked),
            ("Aid bonus".into(), bonus),
            (
                "Laps completed".into(),
                session.race.entrants[session.player].timing.laps_completed as u64 * 100,
            ),
        ];
        run.earned = run.breakdown.iter().map(|(_, n)| n).sum();
        run.progress.xp += run.earned;
        if available && session.race.phase == Phase::Finishing {
            let player = session.player;
            session.race.ai_takeover(player);
        }
        if let Some(best) = session.race.entrants[session.player].timing.best_lap {
            let key = format!("{}/{}", options.track, options.car);
            let old = run.progress.best.entry(key).or_insert(best);
            *old = old.min(best);
        }
        if let Some(path) = &run.path {
            if let Err(e) = run.progress.save(path) {
                run.error = Some(format!("Progress not saved: {e}"));
            }
        }
    }
}
fn classification(race: &Race, index: usize) -> String {
    let t = &race.entrants[index].timing;
    let Some(finish) = t.finish_time else {
        return if race.phase == Phase::Finished {
            "DNF".into()
        } else {
            "Racing".into()
        };
    };
    let leader = &race.entrants[race.order()[0]].timing;
    let down = leader.laps_completed.saturating_sub(t.laps_completed);
    match (down, leader.finish_time) {
        (0, Some(first)) if index != race.order()[0] => format!("+{:.3}", (finish - first).max(0.)),
        (0, _) => crate::hud::format_time(finish),
        (1, _) => "+1 lap".into(),
        (laps, _) => format!("+{laps} laps"),
    }
}

fn standings(ui: &mut egui::Ui, session: &Session) {
    use crate::menu::{DIM, RED, WELL};
    use egui::{Color32, RichText};
    let race = &session.race;
    let fastest = race
        .entrants
        .iter()
        .filter_map(|e| e.timing.best_lap)
        .min_by(f64::total_cmp);
    let width = ui.available_width();
    let wide = width > 680.;
    let lap = width > 410.;
    let pos = if wide { 60. } else { 36. };
    let time = if wide { 136. } else { 96. };
    let team = if wide { width * 0.22 } else { 0. };
    let driver = width - pos - time * if lap { 2. } else { 1. } - team - 18.;
    let row = |ui: &mut egui::Ui, entry: Option<(usize, usize)>| {
        let me = entry.is_some_and(|(_, i)| i == session.player);
        let fill = if me {
            Color32::from_rgb(79, 27, 37)
        } else if entry.is_some_and(|(n, _)| n % 2 == 0) {
            WELL
        } else {
            Color32::TRANSPARENT
        };
        let ink = if entry.is_some() { Color32::WHITE } else { DIM };
        egui::Frame::new()
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                ui.horizontal(|ui| {
                    let mut cell = |w: f32, label: &str, color| {
                        let text = RichText::new(label)
                            .size(if wide { 17. } else { 15. })
                            .color(color);
                        ui.add_sized(
                            [w, 28.],
                            egui::Label::new(if me { text.strong() } else { text }).truncate(),
                        );
                    };
                    if let Some((n, i)) = entry {
                        let e = &race.entrants[i];
                        cell(
                            pos,
                            &format!("{}", n + 1),
                            if me {
                                Color32::from_rgb(255, 149, 155)
                            } else {
                                DIM
                            },
                        );
                        let name = if me {
                            format!("You  /  {}", e.name)
                        } else {
                            e.name.clone()
                        };
                        cell(driver, &name, ink);
                        if wide {
                            cell(
                                team,
                                session
                                    .identities
                                    .get(i)
                                    .and_then(Option::as_ref)
                                    .map_or("—", |id| id.team_short.as_str()),
                                DIM,
                            );
                        }
                        if lap {
                            let best = e.timing.best_lap;
                            let tint = if best.is_some() && best == fastest {
                                Color32::from_rgb(220, 151, 255)
                            } else {
                                ink
                            };
                            cell(
                                time,
                                &best
                                    .map(crate::hud::format_time)
                                    .unwrap_or_else(|| "—".into()),
                                tint,
                            );
                        }
                        cell(time, &classification(race, i), ink);
                    } else {
                        cell(pos, "Pos", ink);
                        cell(driver, "Driver", ink);
                        if wide {
                            cell(team, "Team", ink);
                        }
                        if lap {
                            cell(time, "Best lap", ink);
                        }
                        cell(time, "Time / gap", ink);
                    }
                });
            })
            .response
    };
    ui.spacing_mut().item_spacing.y = 2.;
    row(ui, None);
    for (rank, &i) in race.order().iter().enumerate() {
        let r = row(ui, Some((rank, i)));
        if i == session.player {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(r.rect.min, egui::vec2(3., r.rect.height())),
                0.,
                RED,
            );
        }
    }
}

fn results(ctx: &egui::Context, run: &mut Run, session: &mut Session, frontend: &mut Frontend) {
    use crate::menu::{BACKDROP, DIM, HOUSING, RED};
    use egui::{Color32, RichText};
    let rect = ctx.content_rect();
    let mut root = egui::Ui::new(
        ctx.clone(),
        "results".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(rect),
    );
    let small = rect.width() < 670. || rect.height() < 570.;
    let margin = if small { 10 } else { 24 };
    let race = &session.race;
    let t = &race.entrants[session.player].timing;
    let finished = t.finish_time.is_some();
    let outcome = if finished {
        format!(
            "P{}  /  {}",
            race.position_of(session.player),
            race.entrants.len()
        )
    } else {
        "DNF".into()
    };
    let pending = race
        .entrants
        .iter()
        .filter(|e| e.timing.finish_time.is_none())
        .count();
    let mut leave = false;
    egui::Panel::bottom("results-actions")
        .exact_size(68.)
        .frame(egui::Frame::new().fill(BACKDROP).inner_margin(10))
        .show(&mut root, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                let w = ((ui.available_width() - 16.) / 3.).min(220.);
                let extra = format!("{} laps", race.laps + 1);
                ui.add_space(((ui.available_width() - 3. * w - 16.) / 2.).max(0.));
                let button = |label: &str, fill| {
                    egui::Button::new(RichText::new(label).strong())
                        .min_size(egui::vec2(w, 44.))
                        .fill(fill)
                };
                if ui
                    .add(button(
                        if small {
                            "Race again"
                        } else {
                            "Race again  ·  Enter / A"
                        },
                        RED,
                    ))
                    .clicked()
                {
                    run.restart = true;
                }
                if ui
                    .add_enabled(race.laps < 30, button(&format!("Race {extra}"), HOUSING))
                    .clicked()
                {
                    run.next = true;
                }
                leave = ui
                    .add(button(
                        if small {
                            "Main menu"
                        } else {
                            "Main menu  ·  Esc / B"
                        },
                        HOUSING,
                    ))
                    .clicked();
            });
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BACKDROP).inner_margin(margin))
        .show(&mut root, |ui| {
            let width = ui.available_width().min(1140.);
            ui.vertical_centered(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(width, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let result = if !finished {
                            "Did not finish"
                        } else if race.phase == Phase::Finished {
                            "Race results"
                        } else {
                            "Provisional results"
                        };
                        ui.label(
                            RichText::new(format!(
                                "{outcome}   ·   {}   ·   {result}",
                                race.track.name
                            ))
                            .size(if small { 19. } else { 24. })
                            .strong()
                            .color(Color32::WHITE),
                        );
                        if race.phase != Phase::Finished {
                            ui.colored_label(DIM, format!("{pending} still racing"));
                        }
                        ui.horizontal_wrapped(|ui| {
                            if let Some(best) = t.best_lap {
                                ui.label(format!("Best lap   {}", crate::hud::format_time(best)));
                            }
                            if !small {
                                ui.label(format!("Laps   {} / {}", t.laps_completed, race.laps));
                            }
                            ui.label(
                                RichText::new(format!("+{} XP", run.earned))
                                    .strong()
                                    .color(Color32::from_rgb(103, 232, 183)),
                            );
                            if !run.show_points {
                                ui.label(format!("Level {}", run.progress.level()));
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut run.show_points, false, "Standings");
                            ui.selectable_value(&mut run.show_points, true, "Points & progress");
                            if !small {
                                ui.colored_label(DIM, "Switch with arrow keys or LB / RB");
                            }
                        });
                        if let Some(error) = &run.error {
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                        egui::ScrollArea::vertical()
                            .id_salt(("finish", run.show_points))
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if run.show_points {
                                    crate::menu::housing().show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let xp = run.progress.xp % 2000;
                                        crate::hud::progress(
                                            ui,
                                            &format!(
                                                "Level {}    ·    {xp} / 2000 XP",
                                                run.progress.level()
                                            ),
                                            xp as f32 / 2000.,
                                            Color32::from_rgb(103, 232, 183),
                                        );
                                        ui.separator();
                                        for (label, n) in &run.breakdown {
                                            ui.horizontal(|ui| {
                                                ui.label(label);
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.strong(format!("+{n} XP"));
                                                    },
                                                );
                                            });
                                        }
                                        if !finished {
                                            ui.label("Finish the race to earn race XP.");
                                        }
                                    });
                                } else {
                                    standings(ui, session);
                                }
                            });
                    },
                );
            });
        });
    if leave {
        frontend.leave_race(session);
    }
}

pub fn ui(
    mut contexts: EguiContexts,
    mut run: ResMut<Run>,
    mut session: ResMut<Session>,
    options: Res<Options>,
    mut frontend: ResMut<Frontend>,
    online: Option<Res<crate::online::Online>>,
) -> Result {
    if !offline(&options) || online.as_ref().is_some_and(|o| o.active()) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    if session.screen != Screen::Racing || !session.ready {
        return Ok(());
    }
    if run.settled {
        results(ctx, &mut run, &mut session, &mut frontend);
    } else if run.score.notice().is_some() || run.held > 0. || run.resume > 0. {
        egui::Area::new("driving-rewards".into())
            .anchor(
                egui::Align2::RIGHT_TOP,
                [
                    -16.,
                    (match frontend.display.map {
                        crate::hud::MapMode::FullCircuit => 272.,
                        crate::hud::MapMode::Nearby => 362.,
                    }) * crate::hud::scale(ctx.content_rect().size()),
                ],
            )
            .show(ctx, |ui| {
                crate::menu::housing().inner_margin(10).show(ui, |ui| {
                    ui.set_width(190.);
                    if let Some(notice) = run.score.notice() {
                        ui.label(egui::RichText::new(notice).strong());
                        if run.score.chain > 0 {
                            ui.label(format!(
                                "+{} ×{}",
                                run.score.chain,
                                run.score.feats.clamp(1, 5)
                            ));
                        } else {
                            ui.label(format!("{} points", run.score.banked));
                        }
                    }
                    if run.held > 0. {
                        crate::hud::progress(
                            ui,
                            "Hold to restart",
                            run.held / 1.5,
                            egui::Color32::from_rgb(255, 184, 38),
                        );
                    }
                    if run.resume > 0. {
                        ui.label(format!("Resume in {:.0}", run.resume.ceil()));
                    }
                });
            });
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn finish_app() -> App {
        let mut session = crate::tests::session();
        session.ready = true;
        let mut run = Run::default();
        run.start(&session.race);
        let options = Options::parse(["--quick-race"].into_iter().map(str::to_owned)).unwrap();
        let mut app = App::new();
        app.insert_resource(run)
            .insert_resource(Frontend::new(&options))
            .insert_resource(options)
            .insert_resource(session)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time>()
            .add_systems(Update, update);
        app
    }

    #[test]
    fn finish_pays_once_and_next_race_resets_only_the_session() {
        let mut app = finish_app();
        {
            let mut session = app.world_mut().resource_mut::<Session>();
            session.race.phase = Phase::Finishing;
            let timing = &mut session.race.entrants[0].timing;
            timing.finish_time = Some(60.);
            timing.best_lap = Some(55.);
            timing.laps_completed = 1;
        }
        app.update();
        let earned = app.world().resource::<Run>().earned;
        assert!(earned > 0);
        app.world_mut().resource_mut::<Session>().race.phase = Phase::Finished;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        let run = app.world().resource::<Run>();
        assert_eq!(run.progress.xp, earned);
        assert!(run.show_points && run.summary());
        assert!(app.world().resource::<Session>().paused);
        app.world_mut().resource_mut::<Run>().next = true;
        app.update();
        let run = app.world().resource::<Run>();
        assert_eq!(run.progress.xp, earned);
        assert_eq!(run.progress.best.values().next(), Some(&55.));
        assert!(!run.summary() && !run.show_points && run.breakdown.is_empty());
        let session = app.world().resource::<Session>();
        assert!(!session.paused);
        assert_eq!(session.race.laps, 2);
        assert!(session.race.entrants[0].timing.finish_time.is_none());
        assert_eq!(app.world().resource::<Frontend>().draft.laps, 2);
        assert_eq!(app.world().resource::<Options>().laps, 2);
    }

    #[test]
    fn timeout_has_no_finish_bonus_and_escape_returns_to_setup() {
        let mut app = finish_app();
        app.world_mut().resource_mut::<Session>().race.phase = Phase::Finishing;
        app.update();
        assert!(!app.world().resource::<Run>().summary());
        assert_eq!(
            classification(&app.world().resource::<Session>().race, 0),
            "Racing"
        );
        app.world_mut().resource_mut::<Session>().race.phase = Phase::Finished;
        app.update();
        let run = app.world().resource::<Run>();
        assert!(run.summary());
        assert_eq!(run.progress.xp, 0);
        assert_eq!(
            classification(&app.world().resource::<Session>().race, 0),
            "DNF"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert_eq!(app.world().resource::<Session>().screen, Screen::Main);
        assert!(!app.world().resource::<Frontend>().race_started);
    }

    #[test]
    fn chain_banks_and_contact_loses_only_pending() {
        let mut s = Score::default();
        s.award("a", 100, 0);
        s.award("b", 200, 1);
        s.bank();
        assert_eq!(s.banked, 600);
        s.award("c", 500, 2);
        s.lose();
        s.bank();
        assert_eq!(s.banked, 600);
    }
    #[test]
    fn progression_round_trip() {
        let mut p = Progress {
            xp: 4300,
            ..default()
        };
        p.best.insert("spa/rb6".into(), 100.);
        let path = std::env::temp_dir().join(format!(
            "racecraft-progress-test-{}.json",
            std::process::id()
        ));
        p.save(&path).unwrap();
        let restored: Progress = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(!path.with_extension("json.tmp").exists());
        assert_eq!(restored.level(), 3);
        assert_eq!(restored.best["spa/rb6"], 100.);
    }
}

#[cfg(test)]
mod rewind_tests {
    use super::*;
    #[test]
    fn restore_resimulation_and_hud_reset() {
        let mut session = crate::tests::session();
        let initial = session.race.clone();
        let input = racecraft_sim::CarInput {
            throttle: 0.8,
            ..default()
        };
        for _ in 0..720 {
            session.race.step(&[input]);
            session.sample_hud();
        }
        let expected = session.race.entrants[0].car.position;
        let time = session.race.time;
        jump(&mut session, initial);
        assert!(session.delta.is_reset());
        assert!(session.telemetry.reward_pass().is_none());
        for _ in 0..720 {
            session.race.step(&[input]);
            session.sample_hud();
        }
        assert_eq!(session.race.entrants[0].car.position, expected);
        assert_eq!(session.race.time, time);
    }
    #[test]
    fn multiplier_caps_at_five() {
        let mut score = Score::default();
        for tick in 0..10 {
            score.award("pass", 100, tick);
        }
        score.bank();
        assert_eq!(score.banked, 5000);
    }
}

#[cfg(test)]
mod proof {
    use super::*;
    use bevy::render::view::screenshot::{save_to_disk, Screenshot};
    #[test]
    #[ignore = "requires Vulkan and converted assets; synthetic presentation states"]
    fn rendered_loop_states() {
        let size = std::env::var("F1_TEST_SIZE").unwrap_or_else(|_| "1600x900".into());
        let options = Options::parse(
            [
                "--quick-race",
                "--mute",
                "--assets",
                concat!(env!("CARGO_MANIFEST_DIR"), "/../assets"),
                "--size",
                &size,
                "--frames",
                "10000",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .unwrap();
        let mut app = crate::build_app(options).unwrap();
        app.world_mut().resource_mut::<Frontend>().video.texture =
            crate::graphics::TextureDetail::Half;
        app.add_systems(Update, fixture.after(update));
        assert!(app.run().is_success());
    }
    fn fixture(
        mut commands: Commands,
        mut run: ResMut<Run>,
        mut session: ResMut<Session>,
        mut frame: Local<u32>,
        mut exit: MessageWriter<AppExit>,
    ) {
        if !session.ready {
            return;
        }
        session.paused = true;
        *frame += 1;
        if *frame == 1 {
            session.race.phase = Phase::Racing;
            run.score.award("CLEAN PASS", 200, 0);
            run.score.award("IN THE TOW", 100, 0);
        }
        if (40..80).contains(&*frame) {
            run.resume = 2.;
        }
        if *frame == 80 {
            let player = session.player;
            session.race.phase = Phase::Finishing;
            let laps = session.race.laps;
            let order = session.race.order().to_vec();
            let count = order.len();
            for (n, index) in order.into_iter().enumerate() {
                let timing = &mut session.race.entrants[index].timing;
                timing.best_lap = Some(107.135 + n as f64 * 0.34);
                timing.laps_completed = laps;
                if n + 1 != count || index == player {
                    timing.finish_time = Some(328.451 + n as f64 * 1.378);
                }
            }
            session.race.entrants[player].timing.best_lap = Some(108.432);
            run.resume = 0.;
            run.score.clean_laps = 1;
        }
        if *frame == 95 {
            session.race.phase = Phase::Finished;
            for e in &mut session.race.entrants {
                e.timing.finish_time.get_or_insert(341.085);
            }
        }
        if *frame == 110 {
            run.show_points = true;
        }
        let name = match *frame {
            30 => "reward",
            50 => "rewind",
            90 => "provisional",
            105 => "summary",
            120 => "points",
            145 => {
                exit.write(AppExit::Success);
                return;
            }
            _ => return,
        };
        let dir = std::env::var("F1_TEST_OUTPUT").unwrap_or_else(|_| "/tmp/f1-loop-proof".into());
        std::fs::create_dir_all(&dir).unwrap();
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{dir}/{name}.png")));
    }
}

#[cfg(test)]
mod scoring_tests {
    use super::*;
    #[test]
    fn lap_events_are_consumed_once_and_cursor_rewinds_with_score() {
        let mut session = crate::tests::session();
        session.race.phase = Phase::Racing;
        session.race.events.push(RaceEvent::LapCompleted {
            entrant: session.player,
            lap: 1,
            time: 100.,
        });
        let mut score = Score {
            clean_lap: true,
            ..default()
        };
        score.tick(&session);
        let snapshot = score.clone();
        let chain = score.chain;
        score.tick(&session);
        assert_eq!(score.clean_laps, 1);
        assert_eq!(score.chain, chain);
        score = snapshot;
        session.race.events.push(RaceEvent::LapCompleted {
            entrant: session.player,
            lap: 2,
            time: 101.,
        });
        score.tick(&session);
        assert_eq!(score.clean_laps, 2);
    }
    #[test]
    fn quiet_banks_and_off_track_breaks_clean_credit() {
        let mut session = crate::tests::session();
        session.race.phase = Phase::Racing;
        session.race.tick = 1441;
        let mut score = Score {
            clean_lap: true,
            clean_sector: true,
            ..default()
        };
        score.award("pass", 200, 1);
        score.tick(&session);
        assert_eq!(score.banked, 200);
        score.award("tow", 100, 1441);
        session.race.entrants[session.player]
            .car
            .track_position
            .lateral = 100.;
        score.tick(&session);
        assert_eq!(score.chain, 0);
        assert!(!score.clean_lap);
    }
    #[test]
    fn snapshot_history_is_bounded_and_automation_excluded() {
        let mut session = crate::tests::session();
        let options = Options::parse(["--quick-race"].into_iter().map(str::to_owned)).unwrap();
        let mut run = Run::default();
        for i in 1..30 {
            session.race.tick = i * 180;
            run.sample(&session, &options, true);
        }
        assert_eq!(run.history.len(), 13);
        let automated = Options::parse(["--frames", "100"].into_iter().map(str::to_owned)).unwrap();
        let mut capture = Run::default();
        capture.sample(&session, &automated, true);
        assert!(capture.history.is_empty());
    }
}
