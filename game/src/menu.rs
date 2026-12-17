//! Race setup and pause menus. Racing keeps controls on keyboard/gamepad.
//! Setup stays editable; only Start replaces a race.

mod benchmark;
pub(crate) mod car_preview;
mod compare;
mod design;
mod preview;
pub(crate) use preview::TrackPreview;
#[cfg(test)]
mod proof;

use crate::{
    assets,
    camera::{ChaseCamera, Mode},
    controls::Controls,
    hud,
    options::Options,
    Session,
};
use bevy::prelude::*;
use bevy_egui::{
    egui::{self, Color32, RichText},
    EguiContexts,
};
use racecraft_sim::{Assists, Compound};
use serde::Deserialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Main,
    Loading,
    Racing,
    Paused,
    CameraEditor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Tab {
    Join,
    Host,
    Room,
    Track,
    Event,
    Car,
    Setup,
    Camera,
    Controls,
    Aids,
    Energy,
    Graphics,
    Effects,
    Audio,
    Hud,
    Benchmark,
}

impl Tab {
    const ALL: [Self; 13] = [
        Self::Track,
        Self::Event,
        Self::Car,
        Self::Setup,
        Self::Energy,
        Self::Aids,
        Self::Controls,
        Self::Camera,
        Self::Hud,
        Self::Audio,
        Self::Graphics,
        Self::Effects,
        Self::Benchmark,
    ];

    /// The pages in the navigation: the solo list, or the room tabs followed
    /// by the settings that apply to an online race.
    fn nav(online: Option<&crate::online::Online>) -> Vec<Self> {
        match online.filter(|o| o.active()) {
            None => Self::ALL.to_vec(),
            Some(online) => {
                let mut tabs = if online.in_room() {
                    vec![Self::Room]
                } else {
                    vec![Self::Join, Self::Host]
                };
                tabs.extend(Self::ALL.into_iter().filter(|tab| {
                    !matches!(
                        tab,
                        Self::Track | Self::Event | Self::Setup | Self::Benchmark
                    )
                }));
                tabs
            }
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Join => "Join room",
            Self::Host => "Host room",
            Self::Room => "Room",
            Self::Track => "Race setup",
            Self::Event => "Race format",
            Self::Car => "Team & driver",
            Self::Setup => "Tyres & wings",
            Self::Camera => "Camera",
            Self::Controls => "Controls",
            Self::Aids => "Driver assists",
            Self::Energy => "Battery & ERS",
            Self::Graphics => "Graphics",
            Self::Effects => "Image effects",
            Self::Audio => "Sound",
            Self::Hud => "Race HUD",
            Self::Benchmark => "Benchmark",
        }
    }
}

pub struct Circuit {
    pub id: String,
    pub name: String,
    pub outline: Vec<[f64; 3]>,
    pub unavailable: Option<String>,
}

pub struct CarChoice {
    pub id: String,
}

#[derive(Default)]
pub struct Catalog {
    pub circuits: Vec<Circuit>,
    pub cars: Vec<CarChoice>,
}

#[derive(Deserialize)]
struct TrackSummary {
    name: String,
    centerline: Vec<[f64; 3]>,
}

impl Catalog {
    pub fn discover(root: &Path) -> Self {
        let mut catalog = Self::default();
        let path = root.join("tracks/spa");
        if let Some(summary) = std::fs::read(path.join("track.json"))
            .ok()
            .and_then(|data| serde_json::from_slice::<TrackSummary>(&data).ok())
        {
            let missing = !path.join("visual.glb").is_file()
                || !path.join("collision.bin").is_file()
                || summary.centerline.len() < 8;
            catalog.circuits.push(Circuit {
                id: "spa".into(),
                name: summary.name,
                outline: summary.centerline,
                unavailable: missing
                    .then(|| "Missing converted scene, collision geometry or centerline.".into()),
            });
        }
        let car = root.join("cars/gen26");
        if car.join("car.glb").is_file()
            && car.join("car.json").is_file()
            && crate::teams::Teams::load(root).is_ok()
        {
            catalog.cars.push(CarChoice { id: "gen26".into() });
        }
        catalog
    }

    fn car_available(&self, options: &Options) -> bool {
        self.cars.iter().any(|car| car.id == options.car)
            && (options.opponents == 0 || options.assets.join("cars/gen26/car_lod1.glb").is_file())
    }
}

#[derive(Resource)]
pub struct Frontend {
    /// The first scene has loaded; until then a loading screen replaces the menu.
    pub launched: bool,
    pub rewind: bool,
    pub catalog: Catalog,
    pub teams: crate::teams::Teams,
    pub draft: Options,
    pub aids: Assists,
    pub corner_braking: f64,
    pub show_racing_line: bool,
    pub graphics: crate::graphics::Quality,
    pub video: crate::graphics::Video,
    pub vsync: bool,
    pub display: hud::Settings,
    pub audio: crate::audio::Settings,
    pub(crate) audition: Option<f32>,
    /// Session-only; M toggles it in a race.
    pub muted: bool,
    pub views: std::collections::BTreeMap<String, crate::camera::Tuning>,
    benchmark: benchmark::Benchmark,
    compare: Option<compare::Comparison>,
    preview: compare::Preview,
    store: crate::preferences::Store,
    pub pending: bool,
    pub error: Option<String>,
    pub race_started: bool,
    pub(crate) tab: Tab,
    #[cfg(test)]
    pub widgets: std::collections::HashMap<&'static str, egui::Rect>,
}

impl Frontend {
    pub(crate) fn cancel_compare(&mut self) -> bool {
        if let Some(state) = self.compare.take() {
            (self.graphics, self.video) = state.original;
            self.preview.cancel();
            true
        } else {
            false
        }
    }

    pub(crate) fn leave_race(&mut self, session: &mut Session) {
        self.race_started = false;
        self.tab = Tab::Track;
        self.pending = false;
        session.paused = true;
        session.screen = Screen::Main;
        session.controls = Controls::default();
    }

    pub fn new(options: &Options) -> Self {
        let (store, prefs) = crate::preferences::Store::load(options);
        let mut draft = options.clone();
        draft.ai_power = prefs.ai_power;
        draft.ai_style = prefs.ai_style;
        draft.engine_only = prefs.engine_only;
        draft.camera = prefs.camera;
        draft.weather = prefs.weather;
        let teams = crate::teams::Teams::load(&options.assets).unwrap_or_default();
        if !options.quick_race && options.frames.is_none() {
            if options.team.is_empty() {
                draft.team = prefs.team.clone();
            }
            if options.driver.is_empty() && (options.team.is_empty() || options.team == prefs.team)
            {
                draft.driver = prefs.driver.clone();
            }
        }
        if let Ok((team, driver)) = teams
            .selection(&draft.team, &draft.driver)
            .or_else(|_| teams.selection(&draft.team, ""))
            .or_else(|_| teams.selection("", ""))
        {
            draft.team = team.id.clone();
            draft.driver = driver.id.clone();
        }
        Self {
            launched: false,
            rewind: prefs.rewind,
            catalog: Catalog::discover(&options.assets),
            teams,
            draft,
            aids: prefs.aids,
            corner_braking: prefs.corner_braking,
            show_racing_line: prefs.racing_line,
            graphics: prefs.graphics,
            video: video_override().unwrap_or_else(|| prefs.video()),
            vsync: prefs.vsync,
            display: prefs.display,
            audio: prefs.audio,
            audition: None,
            muted: options.mute,
            views: prefs.views,
            store,
            benchmark: default(),
            compare: None,
            preview: default(),
            pending: false,
            error: None,
            race_started: options.quick_race || options.frames.is_some(),
            tab: Tab::Track,
            #[cfg(test)]
            widgets: default(),
        }
    }
}

/// `F1_VIDEO` (a JSON `graphics::Video`) overrides the video settings,
/// including for capture and benchmark runs.
fn video_override() -> Option<crate::graphics::Video> {
    let json = std::env::var("F1_VIDEO").ok()?;
    match serde_json::from_str::<crate::graphics::Video>(&json) {
        Ok(mut video) => {
            video.sanitize();
            Some(video)
        }
        Err(error) => {
            warn!("ignoring F1_VIDEO: {error}");
            None
        }
    }
}

pub fn resume(session: &mut Session) {
    session.screen = Screen::Racing;
    session.paused = false;
    session.controls = Controls::default();
}

pub fn edit_camera(session: &mut Session) {
    session.camera.reset_look();
    session.screen = Screen::CameraEditor;
    session.paused = true;
}

/// Commit the pending selection transactionally: CPU-load failures leave the old race intact.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    run: Option<ResMut<crate::race_loop::Run>>,
    mut commands: Commands,
    server: Res<AssetServer>,
    mut frontend: ResMut<Frontend>,
    mut options: ResMut<Options>,
    mut session: ResMut<Session>,
    roots: Query<Entity, With<assets::RaceVisualRoot>>,
    mut lights: Query<&mut Transform, With<DirectionalLight>>,
    mut windows: Query<&mut Window>,
    cameras: Query<
        (Entity, Option<&bevy::camera::visibility::RenderLayers>),
        With<bevy_egui::PrimaryEguiContext>,
    >,
    online: Option<Res<crate::online::Online>>,
) {
    let editing = matches!(frontend.tab, Tab::Graphics | Tab::Effects)
        && matches!(session.screen, Screen::Main | Screen::Paused)
        && !frontend.pending;
    compare::flush(&mut frontend, !editing);
    // Only the comparison inspector needs the race scene behind the menu.
    let opaque = matches!(session.screen, Screen::Main | Screen::Paused)
        && !matches!(frontend.tab, Tab::Graphics | Tab::Effects)
        && session.ready;
    let layers = if frontend.benchmark.child.is_some() || (opaque && !frontend.pending) {
        bevy::camera::visibility::RenderLayers::none()
    } else {
        bevy::camera::visibility::RenderLayers::default()
    };
    for (camera, current) in &cameras {
        if current != Some(&layers) {
            commands.entity(camera).insert(layers.clone());
        }
    }
    // Persist the actual active camera, not the next race's draft selection.
    if frontend.race_started {
        frontend
            .views
            .insert(options.car.clone(), session.camera.tuning.clone());
        if matches!(session.screen, Screen::Racing | Screen::CameraEditor) {
            frontend.draft.camera = session.camera.mode;
        }
    }
    let prefs = crate::preferences::Preferences {
        rewind: frontend.rewind,
        team: frontend.draft.team.clone(),
        weather: frontend.draft.weather,
        driver: frontend.draft.driver.clone(),
        aids: frontend.aids,
        corner_braking: frontend.corner_braking,
        racing_line: frontend.show_racing_line,
        ai_power: frontend.draft.ai_power,
        ai_style: frontend.draft.ai_style,
        engine_only: frontend.draft.engine_only,
        camera: frontend.draft.camera,
        views: frontend.views.clone(),
        graphics: frontend.graphics,
        video: (frontend.video != frontend.graphics.video()).then_some(frontend.video),
        vsync: frontend.vsync,
        display: frontend.display,
        audio: frontend.audio,
    };
    if frontend.compare.is_none() && !online.as_ref().is_some_and(|o| o.client.is_some()) {
        if let Err(error) = frontend.store.save(prefs) {
            frontend.error = Some(error);
        }
    }
    if !frontend.pending {
        return;
    }
    frontend.pending = false;
    let available = frontend
        .catalog
        .circuits
        .iter()
        .any(|track| track.id == frontend.draft.track && track.unavailable.is_none());
    if !available {
        frontend.error = Some("This circuit is not ready. Select an available circuit.".into());
        return;
    }
    if !frontend.catalog.car_available(&frontend.draft) {
        frontend.error = Some("This car is not available in the asset directory.".into());
        return;
    }
    let mut selected = frontend.draft.clone();
    selected.driver_aids = Some(frontend.aids);
    selected.automatic_gears = frontend.aids.automatic_gears;
    selected.corner_braking = frontend.corner_braking;
    selected.grid_slot = selected.grid_slot.clamp(1, selected.opponents + 1);
    let lobby = online.as_ref().and_then(|online| online.install.as_ref());
    let race = match lobby.map_or_else(
        || assets::load_race(&selected),
        |lobby| racecraft_net::load_race(&selected.assets, &lobby.settings, &lobby.players),
    ) {
        Ok(race) => race,
        Err(error) => {
            frontend.error = Some(error);
            return;
        }
    };
    let player = selected.grid_slot - 1;
    let rig = match crate::teams::Rig::load(&selected) {
        Ok(rig) => rig,
        Err(error) => {
            frontend.error = Some(error);
            return;
        }
    };
    let identities = match lobby.map_or_else(
        || frontend.teams.field(&selected),
        |lobby| {
            frontend
                .teams
                .online_field(&lobby.players, race.entrants.len())
        },
    ) {
        Ok(field) => field,
        Err(error) => {
            frontend.error = Some(error);
            return;
        }
    };
    let mut camera = ChaseCamera::new(&race, player);
    camera.set_cockpit_eye(rig.cockpit_eye);
    camera.select(selected.camera);
    camera.configure(
        frontend
            .views
            .get(&selected.car)
            .cloned()
            .unwrap_or_else(|| crate::camera::Tuning::for_car(&selected.car)),
    );
    for root in &roots {
        commands.entity(root).despawn();
    }
    let sun = race.track.sun_direction;
    for mut light in &mut lights {
        *light = Transform::IDENTITY.looking_to(crate::sky::afternoon(sun), Vec3::Y);
    }
    for mut window in &mut windows {
        window.title = if selected.host.is_some() || selected.join.is_some() {
            format!("F1 Racecraft - {} - {}", race.track.name, selected.name)
        } else {
            format!("F1 Racecraft - {}", race.track.name)
        };
    }
    *session = Session {
        identities,
        rig,
        guidance: crate::driving::Guidance::new(&race, player),
        corner_braking: frontend.corner_braking,
        show_racing_line: frontend.show_racing_line,
        show_performance: session.show_performance,
        minimap: hud::Minimap::new(&race.track),
        poses: crate::pose::Poses::new(&race),
        race,
        player,
        camera,
        controls: default(),
        paused: true,
        messages: default(),
        delta: default(),
        telemetry: default(),
        ready: false,
        pings: Vec::new(),
        impact: 0.,
        pending_impact: 0.,
        contacts: Vec::new(),
        screen: Screen::Loading,
    };
    if let Some(mut run) = run {
        run.start(&session.race);
    }
    *options = selected;
    frontend.error = None;
    frontend.race_started = false;
    assets::spawn_visuals(&mut commands, &server, &options, &session);
}

pub(crate) const RED: Color32 = Color32::from_rgb(232, 22, 48);
pub(crate) const DIM: Color32 = Color32::from_rgb(209, 216, 229);
pub(crate) const LABEL: Color32 = Color32::from_rgb(170, 187, 211);
pub(crate) const BACKDROP: Color32 = Color32::from_rgb(7, 11, 19);
pub(crate) const HOUSING: Color32 = Color32::from_rgb(17, 25, 39);
pub(crate) const HOUSING_EDGE: Color32 = Color32::from_rgb(43, 59, 82);
pub(crate) const WELL: Color32 = Color32::from_rgb(7, 11, 16);
pub(crate) const WELL_RIM: Color32 = Color32::from_rgb(61, 77, 99);

/// Full-screen loader shown from launch until the first scene is ready.
fn launch_screen(ui: &mut egui::Ui, track: &str, textures: usize) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(BACKDROP))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            design::photo(ui, rect, Color32::from_gray(146));
            design::shade(ui.painter(), rect, 80, 138);
            let painter = ui.painter();
            let time = ui.input(|input| input.time) as f32;
            let centre = rect.center();
            painter.text(
                centre - egui::vec2(0., 70.),
                egui::Align2::CENTER_CENTER,
                "F1 RACECRAFT",
                design::bold(54.),
                Color32::WHITE,
            );
            painter.text(
                centre - egui::vec2(0., 22.),
                egui::Align2::CENTER_CENTER,
                format!("Loading {track}"),
                egui::FontId::proportional(20.),
                DIM,
            );
            // An indeterminate sweep: loading time depends on the texture
            // cache, so a percentage would only guess.
            let width = (rect.width() * 0.4).clamp(220., 520.);
            let bar =
                egui::Rect::from_center_size(centre + egui::vec2(0., 22.), egui::vec2(width, 6.));
            painter.rect_filled(bar, 3., Color32::from_gray(45));
            let phase = (time * 0.7).fract();
            let run = width * 0.28;
            let start = bar.left() - run + (width + run) * phase;
            let sweep = egui::Rect::from_x_y_ranges(
                start.max(bar.left())..=(start + run).min(bar.right()),
                bar.y_range(),
            );
            if sweep.width() > 0. {
                painter.rect_filled(sweep, 3., RED);
            }
            let status = if textures == 0 {
                "Reading circuit and cars".to_string()
            } else {
                format!("Preparing textures ({textures})")
            };
            painter.text(
                centre + egui::vec2(0., 52.),
                egui::Align2::CENTER_CENTER,
                status,
                egui::FontId::proportional(15.),
                DIM,
            );
        });
}

pub(crate) fn housing() -> egui::Frame {
    egui::Frame::new()
        .fill(HOUSING)
        .stroke(egui::Stroke::new(1.5, HOUSING_EDGE))
        .corner_radius(3)
        .inner_margin(16)
}

/// Short inline section labels.
pub(crate) fn section(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text.to_uppercase())
            .font(design::bold(16.))
            .color(LABEL),
    );
}

/// Sizes shared by every full-screen menu, offline and online.
pub(crate) struct Chrome {
    pub margin: f32,
    pub content_max_width: f32,
    pub footer_height: f32,
    pub action: egui::Vec2,
}
impl Chrome {
    pub(crate) fn new(size: egui::Vec2) -> Self {
        let margin = (size.x * 0.018).clamp(10., 24.);
        let content_max_width = (size.x * 0.94).clamp(720., 1600.);
        let footer_height = if size.y < 520. {
            56.
        } else if size.x < 720. || size.y < 640. {
            66.
        } else {
            82.
        };
        let action = egui::vec2(
            ((content_max_width.min(size.x) - margin * 2. - 24.) / 3.).clamp(120., 190.),
            44.,
        );
        Self {
            margin,
            content_max_width,
            footer_height,
            action,
        }
    }
}

fn title_bar(
    ui: &mut egui::Ui,
    title: &str,
    mode: Option<(bool, bool)>,
    menu: &mut Frontend,
    nav: &[Tab],
) -> Option<bool> {
    let mut chosen = None;
    let width = ui.available_width();
    let split = width < 810.;
    ui.horizontal(|ui| {
        ui.set_height(48.);
        design::wordmark(ui, title, width < 1240.);
        if !split {
            ui.add_space(20.);
            let w = ui.available_width() - if mode.is_some() { 152. } else { 0. };
            ui.allocate_ui_with_layout(
                egui::vec2(w, 44.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| design::navigation(ui, menu, nav),
            );
        }
        if let Some((multiplayer, enabled)) = mode {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                chosen = mode_switch(ui, multiplayer, enabled);
            });
        }
    });
    if split {
        design::navigation(ui, menu, nav);
    }
    chosen
}

fn mode_switch(ui: &mut egui::Ui, multiplayer: bool, enabled: bool) -> Option<bool> {
    let label = if multiplayer {
        "GO SOLO"
    } else {
        "MULTIPLAYER"
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .font(design::bold(16.))
                .color(Color32::WHITE),
        )
        .min_size(egui::vec2(138., 38.)),
    )
    .on_disabled_hover_text("Leave the room to race solo")
    .clicked()
    .then_some(!multiplayer)
}

/// Form rows keep labels, dropdowns, sliders, and value boxes on shared axes.
pub(crate) fn setting_row(ui: &mut egui::Ui, label: &str, add_control: impl FnOnce(&mut egui::Ui)) {
    sized_setting_row(ui, label, 44., add_control);
}

fn sized_setting_row(
    ui: &mut egui::Ui,
    label: &str,
    row_height: f32,
    add_control: impl FnOnce(&mut egui::Ui),
) {
    let width = ui.available_width();
    let row_height = design::row_height(ui, row_height);
    let label_width = (width * 0.38).clamp(96., 190.);
    let layout = if width < 300. {
        egui::Layout::top_down(egui::Align::Min)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    // A fixed-height box: a centred row layout would otherwise centre itself
    // in all of a scroll area's remaining height.
    let height = if width < 300. { 0. } else { row_height };
    let background = ui.painter().add(egui::Shape::Noop);
    let response = ui.allocate_ui_with_layout(egui::vec2(width, height), layout, |row| {
        row.spacing_mut().item_spacing.x = 8.;
        row.style_mut().visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
        row.style_mut().visuals.widgets.inactive.bg_fill = Color32::WHITE;
        row.style_mut().visuals.widgets.inactive.weak_bg_fill = HOUSING;
        row.style_mut().visuals.selection.bg_fill = RED;
        row.style_mut().visuals.widgets.hovered.bg_fill = DIM;
        row.style_mut().visuals.widgets.active.bg_fill = Color32::WHITE;
        row.spacing_mut().button_padding = egui::vec2(9., 1.);
        row.spacing_mut().interact_size.y = 28.;
        row.style_mut().drag_value_text_style = egui::TextStyle::Button;
        row.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, design::bold(16.));
        let (label_rect, _) = row.allocate_exact_size(
            egui::vec2(if width < 300. { width } else { label_width }, row_height),
            egui::Sense::hover(),
        );
        row.painter().text(
            label_rect.left_center() + egui::vec2(12., 0.),
            egui::Align2::LEFT_CENTER,
            label,
            design::bold(if label_width < 160. { 14. } else { 16. }),
            DIM,
        );
        // egui's slider_width sizes only the rail, excluding the editable value.
        let font = row.style().drag_value_text_style.resolve(row.style());
        let value_width = row.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap("-300.00 EV".into(), font, Color32::WHITE)
                .size()
                .x
        }) + 2. * row.spacing().button_padding.x;
        // Font metrics are empty on the first pass, before the atlas is ready.
        row.spacing_mut().slider_width =
            (row.available_width() - value_width.max(96.) - row.spacing().item_spacing.x).max(0.);
        add_control(row);
    });
    let mut rect = response.response.rect;
    rect.max.y = rect.max.y.max(rect.min.y + height);
    rect.max.x = rect.left() + width;
    let tint = if ui.is_enabled() && ui.rect_contains_pointer(rect) {
        HOUSING_EDGE
    } else {
        BACKDROP
    };
    ui.painter()
        .set(background, egui::Shape::rect_filled(rect, 0, tint));
    #[cfg(test)]
    assert!(
        response.response.rect.width() <= width + 0.5,
        "{label} row exceeds its {width}-point column: {:?}",
        response.response.rect
    );
    #[cfg(not(test))]
    let _ = response;
}

#[allow(clippy::too_many_arguments)]
pub fn ui(
    mut contexts: EguiContexts,
    mut frontend: ResMut<Frontend>,
    mut session: ResMut<Session>,
    mut options: ResMut<Options>,
    mut styled: Local<bool>,
    mut warmed: Local<bool>,
    car_preview: Res<car_preview::CarPreview>,
    mut exit: MessageWriter<AppExit>,
    mut online: Option<ResMut<crate::online::Online>>,
    textures: Res<crate::textures::TextureJobs>,
    mut run: ResMut<crate::race_loop::Run>,
    pads: Query<&Gamepad>,
) -> Result {
    frontend.benchmark.poll();
    let context = contexts.ctx_mut()?;
    if !*styled {
        let mut style = (*context.style_of(egui::Theme::Dark)).clone();
        style.visuals = egui::Visuals::dark();
        let visuals = &mut style.visuals;
        visuals.panel_fill = BACKDROP;
        visuals.window_fill = HOUSING;
        visuals.window_stroke = egui::Stroke::new(1.5, HOUSING_EDGE);
        visuals.extreme_bg_color = WELL;
        visuals.faint_bg_color = HOUSING;
        visuals.selection.bg_fill = RED;
        visuals.selection.stroke = egui::Stroke::new(1., Color32::WHITE);
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.28 };
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1., WELL_RIM);
        visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1., DIM);
        // Controls read as black inset windows; hover lifts the rim and
        // pressed or selected states light up in the race red.
        for (widget, rim) in [
            (&mut visuals.widgets.inactive, WELL_RIM),
            (
                &mut visuals.widgets.hovered,
                Color32::from_rgb(120, 124, 134),
            ),
            (&mut visuals.widgets.active, RED),
            (&mut visuals.widgets.open, HOUSING_EDGE),
        ] {
            widget.bg_fill = WELL;
            widget.weak_bg_fill = WELL;
            widget.bg_stroke = egui::Stroke::new(1., rim);
            widget.corner_radius = egui::CornerRadius::ZERO;
            widget.expansion = 0.;
        }
        visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1., Color32::from_gray(225));
        visuals.widgets.hovered.weak_bg_fill = HOUSING_EDGE;
        visuals.widgets.active.bg_fill = RED;
        visuals.widgets.active.weak_bg_fill = RED;
        style.spacing.item_spacing = egui::vec2(14., 8.);
        style.spacing.button_padding = egui::vec2(14., 6.);
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(17.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, design::bold(17.));
        context.set_theme(egui::Theme::Dark);
        context.set_style_of(egui::Theme::Dark, style);
        *styled = true;
        // HUD font definitions become available on the next egui pass.
        context.request_repaint();
        return Ok(());
    }
    if !*warmed {
        warm_fonts(context);
        *warmed = true;
    }
    if let Some(online) = online.as_mut() {
        online.prepare();
    }
    let multiplayer = online.as_ref().is_some_and(|o| o.active());
    let nav = Tab::nav(online.as_deref());
    if !nav.contains(&frontend.tab) {
        frontend.tab = nav[0];
    }
    let mut viewport = egui::Ui::new(
        context.clone(),
        "menu-viewport".into(),
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::background())
            .max_rect(context.viewport_rect()),
    );
    if frontend.compare.is_some() {
        if !multiplayer && matches!(session.screen, Screen::Main | Screen::Paused) {
            compare::show(&mut viewport, &mut frontend);
            return Ok(());
        }
        frontend.cancel_compare();
    }
    if session.screen == Screen::Racing && !online.as_ref().is_some_and(|o| o.owns_racing_screen())
    {
        if !session.ready {
            launch_screen(&mut viewport, &session.race.track.name, textures.finished);
            context.request_repaint();
        }
        frontend.draft.camera = session.camera.mode;
        return Ok(());
    }
    if session.screen == Screen::CameraEditor {
        camera_editor(&viewport, &mut session, &options.car);
        return Ok(());
    }
    // From launch until the first scene is ready, a loading screen replaces
    // the menu, which would otherwise sit half-drawn while the scene loads.
    frontend.launched |= session.ready || frontend.error.is_some() || cfg!(test) || multiplayer;
    if !frontend.launched && session.screen == Screen::Main {
        launch_screen(&mut viewport, &session.race.track.name, textures.finished);
        context.request_repaint();
        return Ok(());
    }
    // Online loading stays on the Room page, where the roster and Leave live.
    if session.screen == Screen::Loading && !multiplayer {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKDROP))
            .show(&mut viewport, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.38);
                    housing().inner_margin(28).show(ui, |ui| {
                        ui.spinner();
                        ui.strong("Loading circuit and cars");
                    });
                });
            });
        return Ok(());
    }
    let size = context.content_rect().size();
    // Keep tab navigation independent of which slider has focus.
    if !multiplayer || !context.egui_wants_keyboard_input() {
        let step = if context.input(|i| i.key_pressed(egui::Key::PageDown))
            || pads
                .iter()
                .any(|p| p.just_pressed(GamepadButton::RightTrigger))
        {
            1
        } else if context.input(|i| i.key_pressed(egui::Key::PageUp))
            || pads
                .iter()
                .any(|p| p.just_pressed(GamepadButton::LeftTrigger))
        {
            nav.len() - 1
        } else {
            0
        };
        if step != 0 {
            let index = nav.iter().position(|t| *t == frontend.tab).unwrap_or(0);
            frontend.tab = nav[(index + step) % nav.len()];
        }
    }
    let chrome = Chrome::new(size);
    let (margin, content_max_width, footer_height) = (
        chrome.margin,
        chrome.content_max_width,
        chrome.footer_height,
    );
    let available = frontend
        .catalog
        .circuits
        .iter()
        .any(|track| track.id == frontend.draft.track && track.unavailable.is_none())
        && frontend.catalog.car_available(&frontend.draft);

    // Every footer action shares one size.
    let mut action = chrome.action;
    let paused = session.screen == Screen::Paused && !multiplayer;
    let compact_actions = size.x < 800.;
    if paused {
        action.x = action
            .x
            .min(((size.x.min(content_max_width) - 2. * margin - 42.) / 4.).max(110.));
    }
    let home = frontend.tab == Tab::Track;
    design::studio(&viewport, &frontend);
    egui::Panel::bottom("settings-actions")
        .exact_size(footer_height)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(Color32::TRANSPARENT)
                .inner_margin(egui::Margin::symmetric(
                    margin as i8,
                    ((footer_height - 44.) * 0.5) as i8,
                )),
        )
        .show(&mut viewport, |ui| {
            let width = ui.available_width().min(content_max_width);
            ui.vertical_centered(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(width, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.;
                            if let Some(online) = online.as_mut().filter(|o| o.active()) {
                                online.actions(ui, frontend.tab, &session, action);
                            } else {
                                if paused && frontend.race_started && session.ready {
                                    let resume_button = ui.add_enabled(
                                        frontend.benchmark.child.is_none(),
                                        egui::Button::new(
                                            RichText::new(if compact_actions {
                                                "Resume"
                                            } else {
                                                "Resume race"
                                            })
                                            .strong(),
                                        )
                                        .fill(RED)
                                        .min_size(action),
                                    );
                                    if resume_button.clicked() {
                                        resume(&mut session);
                                    }
                                }
                                let start = ui.add_enabled(
                                    available
                                        && !frontend.pending
                                        && frontend.benchmark.child.is_none(),
                                    egui::Button::new(
                                        RichText::new(if paused {
                                            if compact_actions {
                                                "Apply & race"
                                            } else {
                                                "Race with changes"
                                            }
                                        } else {
                                            "START RACE"
                                        })
                                        .italics()
                                        .font(design::bold(if compact_actions { 16. } else { 20. }))
                                        .color(Color32::WHITE),
                                    )
                                    .stroke(egui::Stroke::NONE)
                                    .fill(if paused { HOUSING } else { RED })
                                    .min_size(action),
                                );
                                #[cfg(test)]
                                frontend.widgets.insert("start", start.rect);
                                if start.clicked() {
                                    frontend.pending = true;
                                }
                            }
                            if paused {
                                let restart = if compact_actions {
                                    "Restart"
                                } else {
                                    "Restart race"
                                };
                                if ui
                                    .add_enabled(
                                        frontend.benchmark.child.is_none(),
                                        egui::Button::new(restart).min_size(action),
                                    )
                                    .clicked()
                                {
                                    run.restart = true;
                                }
                                let back = ui.add(egui::Button::new("Main menu").min_size(action));
                                #[cfg(test)]
                                frontend.widgets.insert("back-to-menu", back.rect);
                                if back.clicked() {
                                    frontend.leave_race(&mut session);
                                }
                            } else {
                                if !multiplayer {
                                    if size.x >= 970. {
                                        let key = format!(
                                            "{}/{}",
                                            frontend.draft.track, frontend.draft.car
                                        );
                                        let best = run
                                            .progress
                                            .best
                                            .get(&key)
                                            .map(|t| crate::hud::format_time(*t));
                                        ui.add_space(24.);
                                        design::record(ui, &run.progress, best);
                                    }
                                    ui.add_space(
                                        (ui.available_size_before_wrap().x - action.x - 1.).max(0.),
                                    );
                                }
                                let quit = ui.add(
                                    egui::Button::new(
                                        RichText::new(if home || multiplayer {
                                            "QUIT GAME"
                                        } else {
                                            "BACK"
                                        })
                                        .font(design::bold(15.))
                                        .color(DIM),
                                    )
                                    .frame(false)
                                    .min_size(action),
                                );
                                #[cfg(test)]
                                frontend.widgets.insert("quit", quit.rect);
                                if quit.clicked() && !home && !multiplayer {
                                    frontend.tab = Tab::Track;
                                } else if quit.clicked() {
                                    if let Some(child) = frontend.benchmark.child.as_mut() {
                                        let _ = child.kill();
                                        let _ = child.wait();
                                    }
                                    exit.write(AppExit::Success);
                                }
                            }
                        });
                    },
                );
            });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().inner_margin(margin as i8))
        .show(&mut viewport, |ui| {
            let width = ui.available_width().min(content_max_width);
            ui.vertical_centered(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(width, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        let title = if session.screen == Screen::Paused {
                            "Race paused"
                        } else {
                            "F1 Racecraft"
                        };
                        let title = if multiplayer { "F1 Racecraft" } else { title };
                        let toggle = online.as_ref().map(|o| (multiplayer, !o.in_room()));

                        if let (Some(choice), Some(online)) = (
                            title_bar(ui, title, toggle, &mut frontend, &nav),
                            online.as_mut(),
                        ) {
                            if choice {
                                online.show();
                                frontend.tab = Tab::Join;
                            } else {
                                online.close();
                                frontend.tab = Tab::Track;
                            }
                        }
                        if let Some(error) = online.as_ref().and_then(|o| o.error.as_ref()) {
                            ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                        }
                        if let Some(error) = &frontend.error {
                            ui.colored_label(Color32::from_rgb(255, 150, 150), error);
                        }
                        ui.add_space(8.);
                        if let Some(online) = online.as_ref().filter(|_| frontend.tab == Tab::Room)
                        {
                            let (room, status) = online.heading(frontend.tab);
                            ui.horizontal(|ui| {
                                ui.strong(room);
                                ui.label(status);
                            });
                        }
                        design::pages(ui, &mut frontend, &nav);
                        ui.add_space(if size.y < 640. {
                            3.
                        } else {
                            12. + ((size.y - 760.) * 0.1).clamp(0., 32.)
                        });
                        let body = ui.scope(|ui| {
                            ui.spacing_mut().item_spacing.y = 5.;
                            render_settings_page(
                                ui,
                                &mut frontend,
                                &mut session,
                                size,
                                context.pixels_per_point(),
                                &car_preview,
                                online.as_deref_mut(),
                            );
                        });
                        #[cfg(test)]
                        frontend.widgets.insert("settings-body", body.response.rect);
                        #[cfg(not(test))]
                        let _ = body;
                    },
                );
            });
        });
    if let Some(online) = online.as_mut() {
        online.finish(&frontend, &mut session, &options);
    }
    if frontend.race_started {
        let player = session.player;
        session.race.entrants[player].car.assists = frontend.aids;
        options.driver_aids = Some(frontend.aids);
        options.automatic_gears = frontend.aids.automatic_gears;
        options.corner_braking = frontend.corner_braking;
        session.corner_braking = frontend.corner_braking;
        session.show_racing_line = frontend.show_racing_line;
    }
    Ok(())
}

fn render_settings_page(
    ui: &mut egui::Ui,
    frontend: &mut Frontend,
    session: &mut Session,
    size: egui::Vec2,
    pixels_per_point: f32,
    car_preview: &car_preview::CarPreview,
    mut online: Option<&mut crate::online::Online>,
) {
    let content = egui::ScrollArea::vertical()
        .id_salt(("settings-content", frontend.tab))
        .auto_shrink([false, false])
        .show(ui, |ui| match frontend.tab {
            Tab::Join => {
                if let Some(online) = online.as_mut() {
                    online.join_tab(ui, frontend);
                }
            }
            Tab::Host => page(ui, |ui, part| match part {
                Part::Settings => {
                    if let Some(online) = online.as_mut() {
                        online.host_tab(ui, frontend);
                    }
                }
                Part::Preview => track_preview(ui, &frontend.catalog, &frontend.draft),
            }),
            Tab::Room => {
                if let Some(online) = online.as_mut() {
                    online.room_tab(ui, frontend, session);
                }
            }
            Tab::Track => design::home(ui, frontend),
            Tab::Event => page(ui, |ui, part| match part {
                Part::Settings => selection(ui, &frontend.catalog, &mut frontend.draft),
                Part::Preview => {
                    track_preview(ui, &frontend.catalog, &frontend.draft);
                    let draft = &frontend.draft;
                    if let Ok((team, driver)) = frontend.teams.selection(&draft.team, &draft.driver) {
                        let name = format!("#{}   {}       {}", driver.number, driver.name, team.short);
                        if choice_row(ui, &name, false, 42.).clicked() {
                            frontend.tab = Tab::Car;
                        }
                    }
                },
            }),
            Tab::Car => {
                let editable = !online.as_ref().is_some_and(|o| o.in_room());
                ui.add_enabled_ui(editable, |ui| {
                    car_driver_page(ui, frontend, car_preview);
                });
                if !editable {
                    ui.label("Your room has assigned this car and driver. Leave the room to change them.");
                }
            }
            Tab::Setup => garage(ui, car_preview, |ui| setup_choice(ui, frontend)),
            Tab::Aids => {
                let presets = aids_panel(ui, frontend);
                #[cfg(test)]
                for (name, rect) in ["beginner", "balanced", "unassisted"]
                    .into_iter()
                    .zip(presets)
                {
                    frontend.widgets.insert(name, rect);
                }
                #[cfg(not(test))]
                let _ = presets;
            }
            Tab::Camera => camera_panel(ui, frontend, session),
            Tab::Controls => controls_panel(ui),
            Tab::Energy => energy_page(ui, frontend, online.as_ref().is_some_and(|o| o.active())),
            Tab::Graphics | Tab::Effects => compare::panel(ui, frontend, session, online.as_ref().is_some_and(|o| o.active())),

            Tab::Audio => audio_panel(ui, frontend),
            Tab::Hud => display_panel(ui, frontend, session),
            Tab::Benchmark => benchmark::panel(ui, frontend, size * pixels_per_point),
        });
    #[cfg(test)]
    frontend
        .widgets
        .insert("settings-content", content.inner_rect);
    #[cfg(not(test))]
    let _ = content;
}

/// Which half of a page is being drawn.
#[derive(Clone, Copy)]
enum Part {
    Settings,
    Preview,
}

/// Settings on the left and the page's own preview on the right, stacked when
/// the window is narrow.
fn page(ui: &mut egui::Ui, mut draw: impl FnMut(&mut egui::Ui, Part)) {
    if ui.available_width() > 882. {
        ui.columns(2, |columns| {
            draw(&mut columns[0], Part::Settings);
            draw(&mut columns[1], Part::Preview);
        });
    } else {
        draw(ui, Part::Settings);
        ui.add_space(12.);
        draw(ui, Part::Preview);
    }
}

fn selection(ui: &mut egui::Ui, catalog: &Catalog, draft: &mut Options) {
    if let [track] = catalog.circuits.as_slice() {
        ui.label(
            RichText::new(track.name.to_uppercase())
                .font(design::bold(27.))
                .italics()
                .color(Color32::WHITE),
        );
        if let Some(reason) = &track.unavailable {
            ui.colored_label(Color32::LIGHT_RED, reason);
        }
    } else {
        circuit_choice(ui, catalog, draft);
    }
    ui.add_space(10.);
    setting_row(ui, "Weather", |ui| {
        for weather in crate::sky::Weather::ALL {
            ui.selectable_value(&mut draft.weather, weather, weather.label());
        }
    });
    selection_rest(ui, draft);
}

/// The circuit dropdown, shared with the multiplayer Host page.
pub(crate) fn circuit_choice(ui: &mut egui::Ui, catalog: &Catalog, draft: &mut Options) {
    let selected = catalog
        .circuits
        .iter()
        .find(|track| track.id == draft.track)
        .map_or("Select a circuit", |track| track.name.as_str());
    egui::ComboBox::from_id_salt("circuit")
        .width(ui.available_width())
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for track in &catalog.circuits {
                ui.add_enabled_ui(track.unavailable.is_none(), |ui| {
                    ui.selectable_value(&mut draft.track, track.id.clone(), &track.name);
                });
                if let Some(reason) = &track.unavailable {
                    ui.small(reason);
                }
            }
        });
}

fn selection_rest(ui: &mut egui::Ui, draft: &mut Options) {
    if ui.available_width() >= 720. {
        ui.columns(2, |columns| {
            setting_row(&mut columns[0], "Laps", |ui| {
                ui.add_sized(
                    egui::vec2(ui.available_width(), 28.),
                    egui::Slider::new(&mut draft.laps, 1..=30),
                );
            });
            setting_row(&mut columns[1], "AI opponents", |ui| {
                ui.add_sized(
                    egui::vec2(ui.available_width(), 28.),
                    egui::Slider::new(&mut draft.opponents, 0..=crate::options::MAX_OPPONENTS),
                );
            });
        });
    } else {
        setting_row(ui, "Laps", |ui| {
            ui.add_sized(
                egui::vec2(ui.available_width(), 28.),
                egui::Slider::new(&mut draft.laps, 1..=30),
            );
        });
        setting_row(ui, "AI opponents", |ui| {
            ui.add_sized(
                egui::vec2(ui.available_width(), 28.),
                egui::Slider::new(&mut draft.opponents, 0..=crate::options::MAX_OPPONENTS),
            );
        });
    }
    if draft.opponents == 0 {
        draft.grid_slot = 1;

        return;
    }
    ai_power_slider(ui, &mut draft.ai_power);
    ai_style_choice(ui, &mut draft.ai_style);
    draft.grid_slot = draft.grid_slot.clamp(1, draft.opponents + 1);
    setting_row(ui, "Grid position", |ui| {
        ui.add_sized(
            egui::vec2(ui.available_width(), 28.),
            egui::Slider::new(&mut draft.grid_slot, 1..=draft.opponents + 1),
        );
    });
}

/// Shared by solo setup and the multiplayer host rules.
pub(crate) fn ai_power_slider(ui: &mut egui::Ui, power: &mut f64) {
    setting_row(ui, "AI engine power", |ui| {
        ui.add(
            egui::Slider::new(power, 0.5..=1.)
                .step_by(0.01)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.))
                .custom_parser(|s| {
                    s.trim_end_matches('%')
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .map(|v| v / 100.)
                }),
        );
    });
}

/// Shared by solo setup and the multiplayer host rules.
pub(crate) fn ai_style_choice(ui: &mut egui::Ui, style: &mut racecraft_sim::AiStyle) {
    use racecraft_sim::AiStyle;
    setting_row(ui, "AI driving", |ui| {
        ui.selectable_value(style, AiStyle::F1ce, "Classic")
            .on_hover_text("Follows the racing line and avoids traffic.");
        ui.selectable_value(style, AiStyle::Racecraft, "Racecraft")
            .on_hover_text("Plans passes and defends into corners.");
    });
}

/// Tyres and wings.
fn setup_choice(ui: &mut egui::Ui, frontend: &mut Frontend) {
    let draft = &mut frontend.draft;
    section(ui, "Tyre compound");
    ui.columns(3, |columns| {
        for (ui, (compound, label, hint, color)) in columns.iter_mut().zip([
            (Compound::Soft, "Soft", "Fastest wear", RED),
            (
                Compound::Medium,
                "Medium",
                "Balanced",
                Color32::from_rgb(255, 209, 43),
            ),
            (Compound::Hard, "Hard", "Longest life", Color32::WHITE),
        ]) {
            let response = design::tyre(ui, label, hint, color, draft.setup.compound == compound);
            if response.clicked() {
                draft.setup.compound = compound;
            }
        }
    });
    ui.add_space(16.);
    section(ui, "Aero balance");
    for (label, value) in [
        ("Front wing", &mut draft.setup.front_wing),
        ("Rear wing", &mut draft.setup.rear_wing),
    ] {
        setting_row(ui, label, |ui| {
            ui.add_sized(
                egui::vec2(ui.available_width(), 28.),
                egui::Slider::new(value, 0.0..=10.0)
                    .step_by(1.)
                    .fixed_decimals(0),
            );
        });
    }
    ui.add_space(12.);

    if ui.button("Reset setup").clicked() {
        draft.setup = Default::default();
    }
}

/// Use the short team name so both columns fit alongside the preview.
fn driver_choice(ui: &mut egui::Ui, frontend: &mut Frontend) {
    let draft = &mut frontend.draft;
    let teams = &frontend.teams;
    section(ui, "Team");
    ui.columns(2, |columns| {
        for (index, team) in teams.teams.iter().enumerate() {
            let column = &mut columns[index % 2];
            let response = choice_row(column, &team.short, draft.team == team.id, 32.)
                .on_hover_text(&team.name);
            #[cfg(test)]
            if team.id == "ferrari" {
                frontend.widgets.insert("team-ferrari", response.rect);
            }
            if response.clicked() {
                select_team(draft, team);
            }
        }
    });
    ui.add_space(16.);
    section(ui, "Driver");
    if let Some(team) = teams.teams.iter().find(|team| team.id == draft.team) {
        for driver in &team.drivers {
            if choice_row(
                ui,
                &format!("{:02}     {}", driver.number, driver.name),
                driver.id == draft.driver,
                39.,
            )
            .clicked()
            {
                draft.driver.clone_from(&driver.id);
            }
        }
    } else {
        ui.label("No team available. Check the car assets.");
    }
}

fn garage(
    ui: &mut egui::Ui,
    preview: &car_preview::CarPreview,
    controls: impl FnOnce(&mut egui::Ui),
) {
    let width = ui.available_width();
    let height = ui.available_height();
    if width >= 830. {
        let stage = (width * 0.61).min(width - 375.);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(stage, height),
                egui::Layout::top_down(egui::Align::Center),
                |ui| {
                    preview.show(ui);
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), height),
                egui::Layout::top_down(egui::Align::Min),
                controls,
            );
        });
    } else {
        preview.show(ui);
        ui.add_space(10.);
        controls(ui);
    }
}

fn car_driver_page(ui: &mut egui::Ui, frontend: &mut Frontend, preview: &car_preview::CarPreview) {
    if let Ok((team, driver)) = frontend
        .teams
        .selection(&frontend.draft.team, &frontend.draft.driver)
    {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{:02}    {}",
                    driver.number,
                    driver.name.to_uppercase()
                ))
                .font(design::bold(26.))
                .italics()
                .color(Color32::WHITE),
            );
            ui.label(RichText::new(&team.name).size(18.).color(DIM));
        });
    }
    ui.add_space(8.);
    garage(ui, preview, |ui| driver_choice(ui, frontend));
}

fn select_team(draft: &mut Options, team: &crate::teams::Team) {
    if draft.team != team.id {
        draft.team.clone_from(&team.id);
        draft.driver.clone_from(&team.drivers[0].id);
    }
}

fn track_preview(ui: &mut egui::Ui, catalog: &Catalog, draft: &Options) {
    let Some(track) = catalog
        .circuits
        .iter()
        .find(|track| track.id == draft.track)
    else {
        ui.label("No converted circuits found in the asset directory.");
        return;
    };
    let width = ui.available_width();
    let height = (width * 0.49).clamp(160., 340.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    design::photo(ui, rect, Color32::from_rgb(102, 121, 149));
    design::shade(ui.painter(), rect, 92, 142);
    ui.painter().rect_stroke(
        rect,
        0.,
        egui::Stroke::new(1., WELL_RIM),
        egui::StrokeKind::Inside,
    );
    if !track.outline.is_empty() {
        let (mut min, mut max) = (
            egui::pos2(f32::MAX, f32::MAX),
            egui::pos2(f32::MIN, f32::MIN),
        );
        for point in &track.outline {
            min.x = min.x.min(point[0] as f32);
            min.y = min.y.min(point[2] as f32);
            max.x = max.x.max(point[0] as f32);
            max.y = max.y.max(point[2] as f32);
        }
        let bounds = max - min;
        let scale =
            ((rect.width() - 40.) / bounds.x.max(1.)).min((rect.height() - 40.) / bounds.y.max(1.));
        let points: Vec<_> = track
            .outline
            .iter()
            .step_by(3)
            .map(|p| {
                rect.center()
                    + egui::vec2(
                        (p[0] as f32 - (min.x + max.x) * 0.5) * scale,
                        (p[2] as f32 - (min.y + max.y) * 0.5) * scale,
                    )
            })
            .collect();
        if let Some(start) = points.first() {
            ui.painter().circle_filled(*start, 5., RED);
        }
        ui.painter().add(egui::Shape::closed_line(
            points,
            egui::Stroke::new(3., Color32::from_rgb(217, 225, 238)),
        ));
    }
}

fn aids_panel(ui: &mut egui::Ui, frontend: &mut Frontend) -> [egui::Rect; 3] {
    let aids = &mut frontend.aids;
    let presets = [
        ("Beginner", 1., 1., true),
        ("Balanced", 0.5, 0.6, true),
        ("Unassisted", 0., 0., false),
    ];
    let mut buttons = [egui::Rect::NOTHING; 3];
    section(ui, "Assist preset");
    ui.columns(3, |columns| {
        for (i, (name, steering, braking, auto)) in presets.into_iter().enumerate() {
            let target = Assists {
                steering,
                braking,
                traction: braking,
                stability: steering,
                automatic_gears: auto,
                drs_anywhere: aids.drs_anywhere,
                auto_drs: auto,
            };
            let active = *aids == target
                && frontend.corner_braking == braking
                && frontend.show_racing_line == auto;
            let column = &mut columns[i];
            let button = choice_row(column, name, active, 52.);
            if column.available_width() >= 270. {
                let detail = [
                    "Full assistance",
                    "Steering and braking support",
                    "Manual gears and braking",
                ][i];
                column.painter().text(
                    button.rect.right_center() - egui::vec2(12., 0.),
                    egui::Align2::RIGHT_CENTER,
                    detail,
                    design::bold(14.),
                    LABEL,
                );
            }
            buttons[i] = button.rect;
            if button.clicked() {
                *aids = target;
                frontend.corner_braking = braking;
                frontend.show_racing_line = auto;
            }
        }
    });
    ui.add_space(20.);
    let count = if ui.available_width() >= 750. { 2 } else { 1 };
    ui.columns(count, |columns| {
        let left = &mut columns[0];
        section(left, "Driving guidance");
        design::switch(left, "Automatic gears", &mut aids.automatic_gears)
            .on_hover_text("Manual shifts use E and Q.");
        design::switch(left, "Racing line", &mut frontend.show_racing_line);
        design::switch(left, "Rewind", &mut frontend.rewind)
            .on_hover_text("Hold Z or press the right stick.");
        corner_braking_slider(left, &mut frontend.corner_braking);
        let right = &mut columns[count - 1];
        if count == 1 {
            right.add_space(14.);
        }
        car_control_sliders(right, aids);
    });
    buttons
}

fn corner_braking_slider(ui: &mut egui::Ui, value: &mut f64) {
    setting_row(ui, "Corner braking", |ui| {
        ui.add_sized(
            egui::vec2(ui.available_width(), 28.),
            egui::Slider::new(value, 0.0..=1.0)
                .custom_formatter(|value, _| format!("{:.0}%", value * 100.)),
        )
        .on_hover_text("Brakes for bends. Reduces your throttle only while adding brake pressure.");
    });
}

fn car_control_sliders(ui: &mut egui::Ui, aids: &mut Assists) {
    section(ui, "Car control");
    for (value, label, help) in [
        (
            &mut aids.steering,
            "Steering assistance",
            "Up to 50% steadies the wheel and limits steering lock with speed; you do all \
             the steering. Above 50% it also guides the car towards the racing line.",
        ),
        (
            &mut aids.braking,
            "Anti-lock braking",
            "Helps prevent wheel lock-ups while braking.",
        ),
        (
            &mut aids.traction,
            "Traction control",
            "Reduces wheelspin when applying power.",
        ),
        (
            &mut aids.stability,
            "Stability assistance",
            "Helps recover a developing slide. With steering at least 50% and stability at least 50%, also steadies turn-in at the grip limit.",
        ),
    ] {
        setting_row(ui, label, |ui| {
            ui.add_sized(
                egui::vec2(ui.available_width(), 28.),
                egui::Slider::new(value, 0.0..=1.0)
                    .step_by(0.05)
                    .custom_formatter(|value, _| format!("{:.0}%", value * 100.)),
            )
            .on_hover_text(help);
        });
    }
}

fn camera_editor(viewport: &egui::Ui, session: &mut Session, car: &str) {
    egui::Area::new("camera-editor".into())
        .anchor(egui::Align2::RIGHT_CENTER, egui::vec2(-18., 0.))
        .show(viewport, |ui| {
            egui::ScrollArea::both()
                .max_width((viewport.max_rect().width() - 18.).max(80.))
                .id_salt("camera-editor-scroll")
                .max_height((viewport.max_rect().height() - 48.).max(80.))
                .show(ui, |ui| {
                    housing().fill(HOUSING.gamma_multiply(0.96)).show(ui, |ui| {
                        ui.set_width((viewport.max_rect().width() - 76.).clamp(180., 330.));
                        section(ui, "Camera position");

                        ui.horizontal(|ui| {
                            for mode in Mode::ALL {
                                if ui
                                    .selectable_label(session.camera.mode == mode, mode.label())
                                    .clicked()
                                {
                                    session.camera.select(mode);
                                }
                            }
                        });
                        let mut tuning = session.camera.tuning.clone();
                        let view = tuning.view_mut(session.camera.mode);
                        setting_row(ui, "Height", |ui| {
                            ui.add_sized(
                                egui::vec2(ui.available_width(), 28.),
                                egui::Slider::new(&mut view.height, 0.65..=4.),
                            );
                        });
                        let range = if session.camera.mode == Mode::Chase {
                            -10.0..=-3.5
                        } else {
                            -1.5..=0.7
                        };
                        setting_row(ui, "Longitudinal", |ui| {
                            ui.add_sized(
                                egui::vec2(ui.available_width(), 28.),
                                egui::Slider::new(&mut view.fore_aft, range),
                            );
                        });
                        setting_row(ui, "Look down", |ui| {
                            ui.add_sized(
                                egui::vec2(ui.available_width(), 28.),
                                egui::Slider::new(&mut view.pitch, -10.0..=20.),
                            );
                        });
                        setting_row(ui, "Field of view", |ui| {
                            ui.add_sized(
                                egui::vec2(ui.available_width(), 28.),
                                egui::Slider::new(&mut view.fov, 40.0..=95.),
                            );
                        });
                        ui.separator();
                        setting_row(ui, "Vibration", |ui| {
                            ui.add_sized(
                                egui::vec2(ui.available_width(), 28.),
                                egui::Slider::new(&mut tuning.shake, 0.0..=1.),
                            );
                        });
                        setting_row(ui, "Chase dynamics", |ui| {
                            ui.add(egui::Slider::new(&mut tuning.dynamics, 0.0..=1.));
                        });
                        setting_row(ui, "Stable horizon", |ui| {
                            ui.add_sized(
                                egui::vec2(ui.available_width(), 28.),
                                egui::Slider::new(&mut tuning.horizon, 0.0..=1.),
                            );
                        });
                        if ui.button("Reset this view").clicked() {
                            *tuning.view_mut(session.camera.mode) =
                                crate::camera::Tuning::for_car(car).view(session.camera.mode);
                        }
                        session.camera.configure(tuning);
                        ui.separator();
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Resume  [F4 or Esc]").strong())
                                    .fill(RED)
                                    .min_size(egui::vec2(ui.available_width(), 36.)),
                            )
                            .clicked()
                        {
                            resume(session);
                        }
                    });
                });
        });
}

fn warm_fonts(context: &egui::Context) {
    let glyphs: String = (32u8..=126).map(char::from).chain("°·—ü".chars()).collect();
    let mut fonts: Vec<_> = context
        .style_of(egui::Theme::Dark)
        .text_styles
        .values()
        .cloned()
        .collect();
    fonts.extend([15., 16., 18., 22., 26., 32., 36., 40.].map(egui::FontId::proportional));
    let scale = hud::scale(context.viewport_rect().size());
    for family in [
        egui::FontFamily::Name("regular".into()),
        egui::FontFamily::Name("bold".into()),
    ] {
        for size in [
            10., 11., 12., 13., 14., 15., 16., 18., 20., 22., 24., 26., 28., 30., 32., 36., 40.,
            43., 44.,
        ] {
            fonts.push(egui::FontId::new(size * scale, family.clone()));
        }
    }
    context.fonts_mut(|atlas| {
        for font in fonts {
            atlas.layout_no_wrap(glyphs.clone(), font, Color32::WHITE);
        }
    });
}

fn reset_image_effects(video: &mut crate::graphics::Video) {
    let base = crate::graphics::Video::default();
    video.tonemapping = base.tonemapping;
    video.exposure = base.exposure;
    video.saturation = base.saturation;
    video.contrast = base.contrast;
    video.temperature = base.temperature;
    video.bloom = base.bloom;
    video.vignette = base.vignette;
    video.chromatic_aberration = base.chromatic_aberration;
    video.motion_blur = base.motion_blur;
    video.depth_of_field = base.depth_of_field;
    video.bokeh = base.bokeh;
    video.focus_distance = base.focus_distance;
    video.haze = base.haze;
}
fn volume_row(ui: &mut egui::Ui, label: &str, value: &mut f32, max: f32) {
    sized_setting_row(ui, label, 39., |ui| {
        ui.add_sized(
            egui::vec2(ui.available_width(), 28.),
            egui::Slider::new(value, 0.0..=max)
                .custom_formatter(|value, _| format!("{:.0}%", value * 100.)),
        );
    });
}

fn audio_panel(ui: &mut egui::Ui, frontend: &mut Frontend) {
    let column_count = if ui.available_width() >= 616. { 2 } else { 1 };
    ui.spacing_mut().item_spacing.y = 3.;
    ui.columns(column_count, |columns| {
        let ui = &mut columns[0];
        section(ui, "Engine sound");
        ui.add_space(6.);
        for choice in crate::audio::EngineChoice::ALL {
            let _response = choice_row(ui, choice.label(), frontend.audio.engine == choice, 42.);
            if ui.available_width() > 375. {
                let detail = match choice {
                    crate::audio::EngineChoice::MatchCar => "GEN26",
                    crate::audio::EngineChoice::V6Hybrid => "2026",
                    _ => choice.description(),
                };
                ui.painter().text(
                    _response.rect.right_center() - egui::vec2(14., 0.),
                    egui::Align2::RIGHT_CENTER,
                    detail,
                    design::bold(15.),
                    LABEL,
                );
            }
            if _response.clicked() {
                frontend.audio.engine = choice;
                if frontend.audition.is_some() {
                    frontend.audition = Some(0.);
                }
            }
            #[cfg(test)]
            frontend.widgets.insert(choice.label(), _response.rect);
            _response.on_hover_text(choice.description());
        }
        ui.add_space(6.);
        let previewing = frontend.audition.is_some();
        let label = if previewing {
            "Stop preview"
        } else {
            "Listen to engine"
        };
        if ui
            .add_enabled(
                !frontend.muted,
                egui::Button::new(label)
                    .min_size(egui::vec2(174., 38.))
                    .fill(HOUSING_EDGE),
            )
            .on_disabled_hover_text("Unmute to listen")
            .clicked()
        {
            frontend.audition = (!previewing).then_some(0.);
        }
        ui.add_space(10.);
        section(ui, "Driver chatter");
        let toggle = design::switch(ui, "Proximity chat", &mut frontend.audio.proximity_chat);
        #[cfg(test)]
        frontend.widgets.insert("prox-toggle", toggle.rect);
        toggle.on_hover_text("Nearby drivers’ voices, music and captions. Keeps your chat volume.");
        volume_row(ui, "Chat volume", &mut frontend.audio.radio, 1.);
        let ui = &mut columns[column_count - 1];
        if column_count == 1 {
            ui.add_space(16.);
        }
        section(ui, "Mix");
        ui.add_space(6.);
        let audio = &mut frontend.audio;
        for (value, label) in [
            (&mut audio.master, "Master"),
            (&mut audio.engine_volume, "Your engine"),
            (&mut audio.opponents, "Other cars"),
            (&mut audio.effects, "Tyres, wind & kerbs"),
        ] {
            volume_row(ui, label, value, 1.);
        }
        design::switch(ui, "Mute", &mut frontend.muted).on_hover_text("Press M to mute all audio.");
        ui.add_space(8.);
        ui.horizontal(|ui| {
            section(ui, "Engine detail");
            if ui.small_button("Reset").clicked() {
                audio.exhaust = 1.;
                audio.intake = 1.;
                audio.gearbox = 1.;
                audio.turbo = 1.;
            }
        });
        volume_row(ui, "Exhaust", &mut audio.exhaust, 1.5);
        volume_row(ui, "Air intake", &mut audio.intake, 1.5);
        volume_row(ui, "Gearbox & shifts", &mut audio.gearbox, 1.5);
        let hybrid = matches!(
            audio.engine,
            crate::audio::EngineChoice::V6Hybrid | crate::audio::EngineChoice::MatchCar
        );
        ui.add_enabled_ui(hybrid, |ui| {
            volume_row(ui, "Turbo & motor", &mut audio.turbo, 1.5)
        })
        .response
        .on_disabled_hover_text("Only available with the hybrid V6");
    });
}

fn display_panel(ui: &mut egui::Ui, frontend: &mut Frontend, session: &Session) {
    let column_count = if ui.available_width() >= 620. { 2 } else { 1 };
    ui.columns(column_count, |columns| {
        let instruments = &mut columns[0];
        section(instruments, "In-race instruments");
        instruments.add_space(4.);
        for (layout, label, description, _key) in [
            (
                hud::Layout::Segments,
                "Digital cockpit",
                "Segment readouts with tyre and aero instruments.",
                "hud-segments",
            ),
            (
                hud::Layout::Gauges,
                "Analog telemetry",
                "Needle gauges for revs, speed, pedals and tyres.",
                "hud-gauges",
            ),
        ] {
            let response = option_card(
                instruments,
                frontend.display.layout == layout,
                label,
                description,
            );
            if response.clicked() {
                frontend.display.layout = layout;
            }
            #[cfg(test)]
            frontend.widgets.insert(_key, response.rect);
            instruments.add_space(8.);
        }

        hud::preview(instruments, session, frontend.display, false);
        let minimap = &mut columns[column_count - 1];
        if column_count == 1 {
            minimap.add_space(10.);
        }
        section(minimap, "Minimap");
        minimap.add_space(4.);
        for (mode, label, description, _key) in [
            (
                hud::MapMode::FullCircuit,
                "Full circuit",
                "The whole circuit and every car.",
                "map-full",
            ),
            (
                hud::MapMode::Nearby,
                "Nearby track",
                "Zoomed in around you, your car pointing up.",
                "map-nearby",
            ),
        ] {
            let response = option_card(minimap, frontend.display.map == mode, label, description);
            if response.clicked() {
                frontend.display.map = mode;
            }
            #[cfg(test)]
            frontend.widgets.insert(_key, response.rect);
            minimap.add_space(8.);
        }
        hud::preview(minimap, session, frontend.display, true);
    });
}

/// Shared selection row for team, camera, HUD and sound choices.
fn choice_row(ui: &mut egui::Ui, title: &str, selected: bool, height: f32) -> egui::Response {
    let width = ui.available_width();
    let height = design::row_height(ui, height);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            title,
        )
    });
    let focus = response.hovered() || response.has_focus();
    let painter = ui.painter_at(rect);
    painter.rect_filled(
        rect,
        0,
        if selected && focus {
            Color32::from_rgb(75, 94, 120)
        } else if selected {
            Color32::from_rgb(47, 64, 86)
        } else if focus {
            HOUSING_EDGE
        } else {
            BACKDROP
        },
    );
    painter.text(
        rect.left_center() + egui::vec2(15., 0.),
        egui::Align2::LEFT_CENTER,
        title,
        design::bold(17.),
        if selected || focus {
            Color32::WHITE
        } else {
            DIM
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn option_card(
    ui: &mut egui::Ui,
    selected: bool,
    title: &str,
    description: &str,
) -> egui::Response {
    choice_row(ui, title, selected, 48.).on_hover_text(description)
}

fn camera_panel(ui: &mut egui::Ui, frontend: &mut Frontend, session: &mut Session) {
    let selected = &mut frontend.draft.camera;
    let count = if ui.available_width() >= 520. { 3 } else { 1 };
    ui.columns(count, |columns| {
        for (index, mode) in Mode::ALL.into_iter().enumerate() {
            let column = &mut columns[index % count];
            let photo = design::camera_photo(column, mode);
            let response = choice_row(column, mode.label(), *selected == mode, 48.);
            if (photo.clicked() || response.clicked()) && *selected != mode {
                *selected = mode;
                session.camera.select(mode);
            }
        }
    });
    ui.add_space(20.);
    ui.horizontal_wrapped(|ui| {
        if ui.button("Reset chase view").clicked() {
            let car = &frontend.draft.car;
            let defaults = crate::camera::Tuning::for_car(car);
            let mut tuning = if frontend.race_started {
                session.camera.tuning.clone()
            } else {
                frontend
                    .views
                    .get(car)
                    .cloned()
                    .unwrap_or_else(|| defaults.clone())
            };
            tuning.chase = defaults.chase;
            frontend.views.insert(car.clone(), tuning.clone());
            session.camera.configure(tuning);
            *selected = Mode::Chase;
            session.camera.select(*selected);
        }
        if session.ready && ui.button("Adjust camera   [F4]").clicked() {
            edit_camera(session);
        }
    });
}

fn energy_page(ui: &mut egui::Ui, frontend: &mut Frontend, online: bool) {
    if !online && frontend.draft.car == "gen26" {
        ui.columns(2, |columns| {
            for (i, (label, detail, power)) in [
                ("Hybrid", "390 kW V6   +   350 kW MGU-K", [390., 350.]),
                ("Engine only", "500 kW V6   Long-ratio gearbox", [500., 0.]),
            ]
            .into_iter()
            .enumerate()
            {
                let column = &mut columns[i];
                if choice_row(column, label, frontend.draft.engine_only == (i == 1), 46.).clicked()
                {
                    frontend.draft.engine_only = i == 1;
                }
                column.label(detail);
                design::power_bar(column, power);
            }
        });
        ui.add_space(18.);
        if frontend.draft.engine_only {
            ui.label("Active aero stays automatic. The entire grid runs without battery deployment or recovery.");
            return;
        }
    }
    let columns = if ui.available_width() > 800. { 2 } else { 1 };
    ui.columns(columns, |cols| {
        let ui = &mut cols[0];
        section(ui, "Energy management");
        let aids = &mut frontend.aids;
        design::switch(ui, "Automatic overtake", &mut aids.auto_drs);
        if !online {
            design::switch(ui, "Overtake anywhere", &mut aids.drs_anywhere)
                .on_hover_text("Bypass detection. Energy limits still apply.");
        } else {
            ui.label("Overtake rules set by host");
        }
        let ui = &mut cols[columns - 1];
        section(ui, "Deployment modes");
        for (mode, key, hint) in [
            (
                racecraft_sim::hybrid::DeployMode::Normal,
                "Auto",
                "Recover energy under braking.",
            ),
            (
                racecraft_sim::hybrid::DeployMode::Boost,
                "F    or    B",
                "Uses stored charge. Brake to stop.",
            ),
            (
                racecraft_sim::hybrid::DeployMode::Overtake,
                "F    or    B",
                "Higher speed limit after detection.",
            ),
            (
                racecraft_sim::hybrid::DeployMode::Harvest,
                "H    or    D-pad down",
                "Recharges until full or lap limit.",
            ),
        ] {
            hud::energy_example(ui, mode, key, hint);
        }
    });
}

fn controls_panel(ui: &mut egui::Ui) {
    let driving = [
        ["Throttle", "W", "RT"],
        ["Brake", "S", "LT"],
        ["Steer", "A   D", "Left stick"],
        ["Shift up", "E", "RB"],
        ["Shift down", "Q", "LB"],
        ["Boost or overtake", "F", "B"],
        ["Harvest", "H", "D-pad down"],
        ["Rewind", "Z", "Press right stick"],
    ];
    let session = [
        ["Look around", "Arrow keys", "Right stick"],
        ["Look back", "Hold B", "Right stick back"],
        ["Change camera", "C   1   2   3", "Y"],
        ["Adjust camera", "F4", "—"],
        ["Pause", "Esc   P", "Start"],
        ["Restart", "Hold T", "Press left stick"],
        ["Recover car", "R", "Select"],
        ["Mute", "M", "—"],
    ];
    let count = if ui.available_width() >= 920. { 2 } else { 1 };
    let height = ((ui.available_height() - 90.) / 8.).clamp(32., 54.);
    ui.columns(count, |cols| {
        for (i, (name, rows)) in [("Driving", driving), ("Session", session)]
            .into_iter()
            .enumerate()
        {
            let column = &mut cols[i % count];
            for (j, row) in std::iter::once([name, "Keyboard", "Gamepad"])
                .chain(rows)
                .enumerate()
            {
                let header = j == 0;
                let w = column.available_width();
                let (r, _) =
                    column.allocate_exact_size(egui::vec2(w, height), egui::Sense::hover());
                let p = column.painter_at(r);
                if !header {
                    p.rect_filled(
                        r,
                        0,
                        if column.rect_contains_pointer(r) {
                            HOUSING_EDGE
                        } else {
                            BACKDROP
                        },
                    );
                }
                for (k, text) in row.into_iter().enumerate() {
                    let x = r.left() + [12., w * 0.4, w * 0.66][k];
                    p.text(
                        egui::pos2(x, r.center().y),
                        egui::Align2::LEFT_CENTER,
                        if header {
                            text.to_uppercase()
                        } else {
                            text.to_owned()
                        },
                        design::bold(if w < 450. || header { 14. } else { 16. }),
                        if header {
                            LABEL
                        } else if k == 0 {
                            Color32::WHITE
                        } else {
                            DIM
                        },
                    );
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_online_settings(
        context: &egui::Context,
        frontend: &mut Frontend,
        session: &mut Session,
        preview: &car_preview::CarPreview,
        online: &mut crate::online::Online,
        events: Vec<egui::Event>,
    ) {
        context.begin_pass(egui::RawInput {
            events,
            ..Default::default()
        });
        let mut ui = egui::Ui::new(
            context.clone(),
            "online-settings".into(),
            egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 900.),
            )),
        );
        render_settings_page(
            &mut ui,
            frontend,
            session,
            egui::vec2(1100., 900.),
            1.,
            preview,
            Some(online),
        );
        context.end_pass().textures_delta.clear();
    }

    #[test]
    fn cancelling_comparison_restores_custom_video_settings() {
        let options = Options::parse(std::iter::empty()).unwrap();
        let mut menu = Frontend::new(&options);
        menu.video.haze = 0.137;
        let original = (menu.graphics, menu.video);
        menu.compare = Some(compare::Comparison::begin(&menu));
        menu.graphics = crate::graphics::Quality::Low;
        menu.video = menu.graphics.video();
        assert!(menu.cancel_compare());
        assert_eq!((menu.graphics, menu.video), original);
        assert!(!menu.cancel_compare());
    }

    #[test]
    fn online_navigation_renders_and_applies_player_settings() {
        let mut options = Options::parse(std::iter::empty()).unwrap();
        options.join = Some("127.0.0.1:7777".into());
        let mut online = crate::online::Online::new(&options);
        assert!(online.active());
        let nav = Tab::nav(Some(&online));
        let mut frontend = Frontend::new(&options);
        let mut session = crate::tests::session();
        let preview = car_preview::CarPreview::test_stub();
        let context = egui::Context::default();
        context.set_fonts(hud::fonts());

        for tab in [
            Tab::Car,
            Tab::Camera,
            Tab::Controls,
            Tab::Aids,
            Tab::Energy,
            Tab::Graphics,
            Tab::Effects,
            Tab::Audio,
            Tab::Hud,
        ] {
            assert!(nav.contains(&tab), "{} is unavailable online", tab.label());
            frontend.widgets.clear();
            frontend.tab = tab;
            render_online_settings(
                &context,
                &mut frontend,
                &mut session,
                &preview,
                &mut online,
                Vec::new(),
            );
            assert!(frontend
                .widgets
                .get("settings-content")
                .is_some_and(|rect| rect.height() > 0.));
        }
        for tab in [Tab::Track, Tab::Event, Tab::Setup, Tab::Benchmark] {
            assert!(
                !nav.contains(&tab),
                "{} should stay excluded from online navigation",
                tab.label()
            );
        }

        frontend.widgets.clear();
        frontend.tab = Tab::Aids;
        render_online_settings(
            &context,
            &mut frontend,
            &mut session,
            &preview,
            &mut online,
            Vec::new(),
        );
        let position = frontend.widgets["balanced"].center();
        for pressed in [true, false] {
            render_online_settings(
                &context,
                &mut frontend,
                &mut session,
                &preview,
                &mut online,
                vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::default(),
                    },
                ],
            );
        }
        assert!((frontend.aids.steering - 0.5).abs() < 1e-9);
        assert!((frontend.aids.braking - 0.6).abs() < 1e-9);
        assert!((frontend.corner_braking - 0.6).abs() < 1e-9);
    }

    #[test]
    fn switching_teams_selects_a_valid_driver_and_reselecting_keeps_the_driver() {
        let team: crate::teams::Team = serde_json::from_value(serde_json::json!({
            "id": "ferrari", "name": "Scuderia Ferrari", "short": "Ferrari",
            "colors": {"primary": "#ff0000", "secondary": "#000000", "accent": "#ffffff", "carbon": "#111111"},
            "drivers": [
                {"id": "leclerc", "name": "Charles Leclerc", "abbr": "LEC", "number": 16},
                {"id": "sainz", "name": "Carlos Sainz", "abbr": "SAI", "number": 55}
            ]
        })).unwrap();
        let mut draft = Options::parse(std::iter::empty()).unwrap();
        draft.team = "redbull".into();
        draft.driver = "verstappen".into();
        select_team(&mut draft, &team);
        assert_eq!((&*draft.team, &*draft.driver), ("ferrari", "leclerc"));
        draft.driver = "sainz".into();
        select_team(&mut draft, &team);
        assert_eq!(draft.driver, "sainz");
    }

    #[test]
    fn settings_sliders_fit_their_columns() {
        let context = egui::Context::default();
        context.set_fonts(hud::fonts());
        let mut style = (*context.style_of(egui::Theme::Dark)).clone();
        style.spacing.button_padding = egui::vec2(14., 6.);
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(17.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, design::bold(17.));
        context.set_style_of(egui::Theme::Dark, style);
        for width in [180., 260., 320., 440., 657., 900.] {
            context.begin_pass(egui::RawInput::default());
            let mut ui = egui::Ui::new(
                context.clone(),
                "slider-layout".into(),
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 400.),
                )),
            );
            let mut value = 300.;
            setting_row(&mut ui, "Shadow distance", |ui| {
                let bounds = ui.available_rect_before_wrap();
                assert!(
                    ui.spacing().slider_width > 0.,
                    "slider rail collapsed at {width}"
                );
                let response = ui.add_sized(
                    egui::vec2(ui.available_width(), 28.),
                    egui::Slider::new(&mut value, 30.0..=300.0).suffix(" m"),
                );
                assert!(
                    response.rect.left() >= bounds.left()
                        && response.rect.right() <= bounds.right(),
                    "slider overflows {width}-point column: {bounds:?}, {:?}",
                    response.rect
                );
            });
            assert!(ui.min_rect().right() <= width + 0.5);
            context.end_pass().textures_delta.clear();
        }
    }

    #[test]
    fn gen26_requires_roster_and_opponent_lod_for_the_selected_field() {
        let root = std::env::temp_dir().join(format!("f1-car-catalog-{}", std::process::id()));
        let car = root.join("cars/gen26");
        std::fs::create_dir_all(&car).unwrap();
        for name in ["car.glb", "car.json"] {
            std::fs::write(car.join(name), []).unwrap();
        }
        let mut options = Options::parse(std::iter::empty()).unwrap();
        options.assets = root.clone();
        options.opponents = 0;
        assert!(!Catalog::discover(&root).car_available(&options));
        std::fs::write(car.join("teams.json"), []).unwrap();
        assert!(!Catalog::discover(&root).car_available(&options));
        std::fs::write(car.join("teams.json"), br#"{"teams":[]}"#).unwrap();
        assert!(!Catalog::discover(&root).car_available(&options));
        std::fs::write(
            car.join("teams.json"),
            include_bytes!("../../tools/car/teams.json"),
        )
        .unwrap();
        let catalog = Catalog::discover(&root);
        assert!(catalog.car_available(&options));
        options.opponents = 1;
        assert!(!catalog.car_available(&options));
        std::fs::write(car.join("car_lod1.glb"), []).unwrap();
        assert!(catalog.car_available(&options));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn discovery_distinguishes_complete_incomplete_and_deferred_tracks() {
        let root = std::env::temp_dir().join(format!(
            "f1-catalog-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for (directory, complete) in [
            ("tracks/spa", true),
            ("tracks/silverstone", true),
            ("tracks/missing", false),
            ("deferred/needs-repair", true),
        ] {
            let path = root.join(directory);
            std::fs::create_dir_all(&path).unwrap();
            let track = serde_json::json!({"name":directory, "centerline":vec![[0.,0.,0.];8]});
            std::fs::write(path.join("track.json"), track.to_string()).unwrap();
            if complete {
                std::fs::write(path.join("visual.glb"), []).unwrap();
                std::fs::write(path.join("collision.bin"), []).unwrap();
            }
        }
        let catalog = Catalog::discover(&root);
        assert_eq!(catalog.circuits.len(), 1);
        assert_eq!(catalog.circuits[0].id, "spa");
        assert!(catalog.circuits[0].unavailable.is_none());
        std::fs::remove_file(root.join("tracks/spa/visual.glb")).unwrap();
        assert!(Catalog::discover(&root).circuits[0].unavailable.is_some());
        std::fs::remove_dir_all(root).unwrap();
    }
}
