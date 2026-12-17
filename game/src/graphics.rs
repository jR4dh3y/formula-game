//! Graphics presets and detailed video settings. Presets fill every field of
//! [`Video`]; the menu can then tweak any of them ("Custom").

use bevy::{
    anti_alias::{
        contrast_adaptive_sharpening::ContrastAdaptiveSharpening,
        fxaa::Fxaa,
        smaa::{Smaa, SmaaPreset},
        taa::TemporalAntiAliasing,
    },
    core_pipeline::{
        prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass},
        tonemapping::Tonemapping,
    },
    light::{
        AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder, DirectionalLightShadowMap,
        ShadowFilteringMethod,
    },
    pbr::{
        ContactShadows, DistanceFog, FogFalloff, ScreenSpaceAmbientOcclusion,
        ScreenSpaceAmbientOcclusionQualityLevel,
    },
    post_process::{
        bloom::Bloom,
        dof::{DepthOfField, DepthOfFieldMode},
        effect_stack::{ChromaticAberration, Vignette},
        motion_blur::MotionBlur,
    },
    prelude::*,
    render::{camera::TemporalJitter, view::ColorGrading},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Quality {
    Low,
    Medium,
    #[default]
    High,
    Ultra,
}

impl Quality {
    pub const ALL: [Self; 4] = [Self::Low, Self::Medium, Self::High, Self::Ultra];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }

    /// Every detailed setting for this preset.
    pub fn video(self) -> Video {
        use Quality::*;
        Video {
            anti_alias: if self == Low {
                AntiAlias::Fxaa
            } else {
                AntiAlias::Taa
            },
            sharpening: if self >= Medium { 0.18 } else { 0. },
            shadow_resolution: match self {
                Low => 1024,
                Medium | High => 2048,
                Ultra => 4096,
            },
            shadow_cascades: match self {
                Low => 2,
                Medium | High | Ultra => 4,
            },
            shadow_distance: match self {
                Low => 120.,
                Medium => 240.,
                High => 320.,
                Ultra => 480.,
            },
            shadow_filter: if self == Low {
                ShadowFilter::Hard
            } else {
                ShadowFilter::Soft
            },
            contact_shadows: self >= High,
            ambient_occlusion: match self {
                Low | Medium => Level::Off,
                High => Level::Medium,
                Ultra => Level::High,
            },
            sky: if self >= Medium {
                Level::High
            } else {
                Level::Medium
            },
            // Full-resolution maps add about 800 MB and push Ultra past a 4 GB
            // card once a desktop is using it; they stay a manual choice.
            texture: match self {
                Low => TextureDetail::Quarter,
                Medium | High | Ultra => TextureDetail::Half,
            },
            ai_detail: match self {
                Low => Level::Low,
                Medium | High => Level::Medium,
                Ultra => Level::High,
            },
            saturation: if self >= Medium { 1.035 } else { 1. },
            surface_detail: self >= Medium,
            cinematic_lighting: self >= Medium,
            camera_motion: self >= Medium,
            mirrors: self >= Medium,
            effects: match self {
                Low => Level::Off,
                Medium => Level::Low,
                High => Level::High,
                Ultra => Level::Ultra,
            },
            // Bloom causes visible bands across dark tyre treads. Keep it opt-in.
            haze: if self >= Medium { 0.105 } else { 0. },
            contrast: if self >= Medium { 1.018 } else { 1. },
            motion_blur: match self {
                Low => 0.,
                Medium => 0.17,
                High | Ultra => 0.24,
            },
            ..Video::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AntiAlias {
    Off,
    Fxaa,
    Smaa,
    Taa,
    Msaa4,
}

impl AntiAlias {
    pub const ALL: [Self; 5] = [Self::Off, Self::Fxaa, Self::Smaa, Self::Taa, Self::Msaa4];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Fxaa => "FXAA",
            Self::Smaa => "SMAA",
            Self::Taa => "TAA",
            Self::Msaa4 => "MSAA 4x",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    Off,
    Low,
    Medium,
    High,
    Ultra,
}

impl Level {
    pub const ALL: [Self; 5] = [Self::Off, Self::Low, Self::Medium, Self::High, Self::Ultra];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShadowFilter {
    Hard,
    Soft,
    Temporal,
}

impl ShadowFilter {
    pub const ALL: [Self; 3] = [Self::Hard, Self::Soft, Self::Temporal];
    pub fn label(self) -> &'static str {
        match self {
            Self::Hard => "Hard",
            Self::Soft => "Soft",
            Self::Temporal => "Temporal",
        }
    }
}

/// Texture resolution kept when car and track textures load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextureDetail {
    Full,
    Half,
    Quarter,
}

impl TextureDetail {
    pub const ALL: [Self; 3] = [Self::Full, Self::Half, Self::Quarter];
    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::Half => "Half",
            Self::Quarter => "Quarter",
        }
    }
    /// Top mip levels dropped at load.
    pub fn dropped_mips(self) -> u32 {
        match self {
            Self::Full => 0,
            Self::Half => 1,
            Self::Quarter => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToneMap {
    AcesFitted,
    AgX,
    TonyMcMapface,
    BlenderFilmic,
    Reinhard,
    Neutral,
}

impl ToneMap {
    pub const ALL: [Self; 6] = [
        Self::AcesFitted,
        Self::AgX,
        Self::TonyMcMapface,
        Self::BlenderFilmic,
        Self::Reinhard,
        Self::Neutral,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::AcesFitted => "ACES",
            Self::AgX => "AgX",
            Self::TonyMcMapface => "Tony McMapface",
            Self::BlenderFilmic => "Blender Filmic",
            Self::Reinhard => "Reinhard",
            Self::Neutral => "Neutral",
        }
    }
    fn component(self) -> Tonemapping {
        match self {
            Self::AcesFitted => Tonemapping::AcesFitted,
            Self::AgX => Tonemapping::AgX,
            Self::TonyMcMapface => Tonemapping::TonyMcMapface,
            Self::BlenderFilmic => Tonemapping::BlenderFilmic,
            Self::Reinhard => Tonemapping::ReinhardLuminance,
            Self::Neutral => Tonemapping::SomewhatBoringDisplayTransform,
        }
    }
}

/// Detailed video settings. Strength values of 0 turn an effect off.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Video {
    pub anti_alias: AntiAlias,
    /// Contrast-adaptive sharpening, 0..1.
    pub sharpening: f32,
    pub shadow_resolution: usize,
    pub shadow_cascades: usize,
    /// Metres from the camera that receive sun shadows.
    pub shadow_distance: f32,
    pub shadow_filter: ShadowFilter,
    pub contact_shadows: bool,
    pub ambient_occlusion: Level,
    /// Sky lighting table resolution (Off is treated as Low).
    pub sky: Level,
    pub texture: TextureDetail,
    /// How far AI cars keep their nearer model (Low/Medium/High).
    pub ai_detail: Level,
    pub tonemapping: ToneMap,
    /// Exposure offset in stops.
    pub exposure: f32,
    pub saturation: f32,
    pub contrast: f32,
    /// Colour temperature shift, -1 (cool) .. 1 (warm).
    pub temperature: f32,
    pub bloom: f32,
    pub vignette: f32,
    pub chromatic_aberration: f32,
    /// Motion blur shutter angle in turns, 0..1.
    pub motion_blur: f32,
    pub depth_of_field: bool,
    pub bokeh: bool,
    /// Metres the depth of field keeps sharp.
    pub focus_distance: f32,
    /// Atmospheric haze density, 0..1.
    pub haze: f32,
    pub effects: Level,
    pub surface_detail: bool,
    pub cinematic_lighting: bool,
    pub camera_motion: bool,
    /// Live rear view in the cockpit mirrors.
    pub mirrors: bool,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            anti_alias: AntiAlias::Taa,
            sharpening: 0.,
            shadow_resolution: 2048,
            shadow_cascades: 4,
            shadow_distance: 240.,
            shadow_filter: ShadowFilter::Soft,
            contact_shadows: true,
            ambient_occlusion: Level::Medium,
            sky: Level::Medium,
            texture: TextureDetail::Half,
            ai_detail: Level::Medium,
            tonemapping: ToneMap::AcesFitted,
            exposure: 0.,
            saturation: 1.,
            contrast: 1.,
            temperature: 0.,
            bloom: 0.,
            vignette: 0.,
            chromatic_aberration: 0.,
            motion_blur: 0.,
            depth_of_field: false,
            bokeh: false,
            focus_distance: 30.,
            haze: 0.,
            effects: Level::Off,
            surface_detail: false,
            cinematic_lighting: false,
            camera_motion: true,
            mirrors: true,
        }
    }
}

impl Video {
    /// Clamp values loaded from disk into supported ranges.
    pub fn sanitize(&mut self) {
        fn clean(value: &mut f32, lo: f32, hi: f32, default: f32) {
            *value = if value.is_finite() {
                value.clamp(lo, hi)
            } else {
                default
            };
        }
        self.shadow_resolution = self.shadow_resolution.clamp(512, 8192).next_power_of_two();
        self.shadow_cascades = self.shadow_cascades.clamp(1, 4);
        clean(&mut self.shadow_distance, 30., 600., 240.);
        clean(&mut self.sharpening, 0., 1., 0.);
        clean(&mut self.exposure, -3., 3., 0.);
        clean(&mut self.saturation, 0., 2., 1.);
        clean(&mut self.contrast, 0.5, 1.5, 1.);
        clean(&mut self.temperature, -1., 1., 0.);
        clean(&mut self.bloom, 0., 1., 0.);
        clean(&mut self.vignette, 0., 1., 0.);
        clean(&mut self.chromatic_aberration, 0., 1., 0.);
        clean(&mut self.motion_blur, 0., 1., 0.);
        clean(&mut self.focus_distance, 1., 500., 30.);
        clean(&mut self.haze, 0., 1., 0.);
    }

    /// The preset these settings match exactly, if any.
    pub fn preset(&self) -> Option<Quality> {
        Quality::ALL
            .into_iter()
            .find(|quality| quality.video() == *self)
    }

    /// Metres at which AI cars switch to their distant model.
    pub fn ai_lod_distance(&self) -> f32 {
        match self.ai_detail {
            Level::Off | Level::Low => 20.,
            Level::Medium => crate::assets::OPPONENT_LOD_DISTANCE,
            Level::High | Level::Ultra => 90.,
        }
    }

    fn ambient_occlusion(&self) -> Option<ScreenSpaceAmbientOcclusionQualityLevel> {
        use ScreenSpaceAmbientOcclusionQualityLevel as Q;
        // Bevy's SSAO does not support multisampled targets.
        if self.anti_alias == AntiAlias::Msaa4 {
            return None;
        }
        match self.ambient_occlusion {
            Level::Off => None,
            Level::Low => Some(Q::Low),
            Level::Medium => Some(Q::Medium),
            Level::High => Some(Q::High),
            Level::Ultra => Some(Q::Ultra),
        }
    }

    fn color_grading(&self) -> ColorGrading {
        let mut grading = ColorGrading::default();
        grading.global.exposure = self.exposure;
        // Bevy shifts the CIE x white point directly; keep the slider range subtle.
        grading.global.temperature = self.temperature * 0.05;
        grading.global.post_saturation = self.saturation;
        for section in [
            &mut grading.shadows,
            &mut grading.midtones,
            &mut grading.highlights,
        ] {
            section.contrast = self.contrast;
        }
        if self.cinematic_lighting {
            // Bevy centres contrast around 0.5 in linear HDR. Compensate the
            // negative offset in the toe so dark paint retains its hue.
            grading.shadows.lift = (self.contrast - 1.).max(0.) * 0.48;
            grading.shadows.gamma = 1.06;
        }
        grading
    }
}

/// Applies the video settings whenever they change, including on the first frame.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    mut commands: Commands,
    server: Res<AssetServer>,
    frontend: Res<crate::menu::Frontend>,
    session: Res<crate::Session>,
    mut applied: Local<Option<(Video, bool, bool)>>,
    mut windows: Query<&mut Window>,
    cameras: Query<Entity, (With<Camera3d>, With<bevy_egui::PrimaryEguiContext>)>,
    mut lights: Query<(Entity, &mut DirectionalLight)>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
    mut textures: ResMut<crate::textures::TextureDetail>,
    mut ai_lod: ResMut<crate::assets::OpponentLodDistance>,
) {
    // Texture resolution is baked into each imported mesh's images. Keep the
    // existing scene intact while editing, then refresh once at race load.
    let mut video = frontend.video;
    if let Some((previous, _, _)) = *applied {
        if session.screen != crate::menu::Screen::Loading {
            video.texture = previous.texture;
        }
    }
    let storm = frontend.draft.weather == crate::sky::Weather::Storm;
    let current = Some((video, frontend.vsync, storm));
    if *applied == current || cameras.is_empty() {
        return;
    }
    let present_mode = if frontend.vsync {
        bevy::window::PresentMode::AutoVsync
    } else {
        bevy::window::PresentMode::AutoNoVsync
    };
    for mut window in &mut windows {
        if window.present_mode != present_mode {
            window.present_mode = present_mode;
        }
    }
    if applied.is_some_and(|(previous, _, overcast)| previous == video && overcast == storm) {
        *applied = current;
        return;
    }
    // Colour grading only changes uniforms. Preserve shadow maps, prepasses
    // and the existing temporal history when adjusting the image.
    if let Some((previous, _, overcast)) = *applied {
        let graded = Video {
            exposure: video.exposure,
            saturation: video.saturation,
            contrast: video.contrast,
            temperature: video.temperature,
            tonemapping: video.tonemapping,
            ..previous
        };
        if graded == video && overcast == storm {
            for camera in &cameras {
                commands
                    .entity(camera)
                    .insert((video.tonemapping.component(), video.color_grading()));
            }
            *applied = current;
            return;
        }
    }
    let texture_changed = applied
        .as_ref()
        .is_some_and(|(previous, ..)| previous.texture != video.texture);
    *applied = current;
    if texture_changed {
        // Bevy otherwise keeps the old GLB and image handles alive, so a new
        // race would reuse the previous mip selection from the asset cache.
        for path in [
            format!("cars/{}/car.glb", frontend.draft.car),
            "cars/gen26/car_lod1.glb".into(),
            format!("tracks/{}/visual.glb", frontend.draft.track),
        ] {
            server.reload(path);
        }
    }
    textures.0 = video.texture.dropped_mips();
    ai_lod.set_if_neq(crate::assets::OpponentLodDistance(video.ai_lod_distance()));
    shadow_map.size = video.shadow_resolution;
    for (entity, mut light) in &mut lights {
        light.contact_shadows_enabled =
            video.contact_shadows && video.anti_alias != AntiAlias::Msaa4;
        commands.entity(entity).insert(
            CascadeShadowConfigBuilder {
                num_cascades: video.shadow_cascades,
                first_cascade_far_bound: (video.shadow_distance * 0.16).min(18.0),
                overlap_proportion: 0.18,
                maximum_distance: video.shadow_distance,
                ..default()
            }
            .build(),
        );
    }
    let temporal = video.anti_alias == AntiAlias::Taa;
    for camera in &cameras {
        let mut camera = commands.entity(camera);
        // Start from a clean slate so prepasses only run when an effect needs them.
        camera.remove::<(
            TemporalAntiAliasing,
            TemporalJitter,
            Fxaa,
            Smaa,
            ContrastAdaptiveSharpening,
            ScreenSpaceAmbientOcclusion,
            ContactShadows,
            AtmosphereEnvironmentMapLight,
            DepthPrepass,
            NormalPrepass,
            MotionVectorPrepass,
        )>();
        camera.remove::<(
            Bloom,
            Vignette,
            ChromaticAberration,
            MotionBlur,
            DepthOfField,
            DistanceFog,
        )>();
        camera.insert((
            match video.shadow_filter {
                ShadowFilter::Hard => ShadowFilteringMethod::Hardware2x2,
                ShadowFilter::Temporal if temporal => ShadowFilteringMethod::Temporal,
                _ => ShadowFilteringMethod::Gaussian,
            },
            if video.anti_alias == AntiAlias::Msaa4 {
                Msaa::Sample4
            } else {
                Msaa::Off
            },
            video.tonemapping.component(),
            video.color_grading(),
        ));
        // The selected weather sky supplies matching environment lighting.
        match video.anti_alias {
            AntiAlias::Off | AntiAlias::Msaa4 => {}
            AntiAlias::Fxaa => {
                camera.insert(Fxaa::default());
            }
            AntiAlias::Smaa => {
                camera.insert(Smaa {
                    preset: SmaaPreset::High,
                });
            }
            AntiAlias::Taa => {
                camera.insert(TemporalAntiAliasing::default());
            }
        }
        if video.effects != Level::Off {
            // Smoke is cut against the scene's depth; see `particles.wesl`.
            camera.insert(DepthPrepass);
        }
        if video.sharpening > 0. {
            camera.insert(ContrastAdaptiveSharpening {
                enabled: true,
                sharpening_strength: video.sharpening,
                denoise: true,
            });
        }
        if let Some(quality_level) = video.ambient_occlusion() {
            camera.insert(ScreenSpaceAmbientOcclusion {
                quality_level,
                radius: 0.56,
                constant_object_thickness: 0.20,
            });
        }
        if video.contact_shadows && video.anti_alias != AntiAlias::Msaa4 {
            camera.insert(ContactShadows {
                linear_steps: if video.ambient_occlusion >= Level::High {
                    12
                } else {
                    6
                },
                ..default()
            });
        }

        if video.bloom > 0. {
            camera.insert(Bloom {
                intensity: 0.05 + video.bloom * 0.3,
                ..Bloom::NATURAL
            });
        }
        if video.vignette > 0. {
            camera.insert(Vignette {
                intensity: video.vignette,
                ..default()
            });
        }
        if video.chromatic_aberration > 0. {
            camera.insert(ChromaticAberration {
                intensity: video.chromatic_aberration * 0.04,
                ..default()
            });
        }
        if video.motion_blur > 0. {
            camera.insert(MotionBlur {
                shutter_angle: video.motion_blur,
                samples: 4,
            });
        }
        if video.depth_of_field {
            camera.insert(DepthOfField {
                mode: if video.bokeh {
                    DepthOfFieldMode::Bokeh
                } else {
                    DepthOfFieldMode::Gaussian
                },
                focal_distance: video.focus_distance,
                aperture_f_stops: 2.8,
                ..default()
            });
        }
        if video.haze > 0. {
            camera.insert(DistanceFog {
                // Keep the racing surface clear while successive tree lines
                // lose warm tones and take on skylight in the distance.
                color: if storm {
                    Color::srgba(0.44, 0.49, 0.56, 0.9)
                } else {
                    Color::srgba(0.56, 0.66, 0.76, 0.83)
                },
                falloff: FogFalloff::Atmospheric {
                    extinction: if storm {
                        Vec3::splat(0.016)
                    } else {
                        Vec3::new(0.011, 0.009, 0.008)
                    } * video.haze,
                    inscattering: if storm {
                        Vec3::splat(0.015)
                    } else {
                        Vec3::new(0.007, 0.0085, 0.010)
                    } * video.haze,
                },
                ..default()
            });
        }
    }
}

/// Frames the sky lighting must be generated with every pipeline ready before
/// it is frozen. Covers pipelined rendering's one-frame lag with margin.
const ENVIRONMENT_SETTLE_FRAMES: u32 = 3;

/// Consecutive rendered frames with no pipeline still compiling, shared from
/// the render world.
#[derive(Resource, Clone, Default)]
pub(crate) struct PipelinesSettled(std::sync::Arc<std::sync::atomic::AtomicU32>);

impl PipelinesSettled {
    pub(crate) fn ready(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed) > ENVIRONMENT_SETTLE_FRAMES
    }
}

/// Filter the selected sky into diffuse/specular lighting until pipelines settle,
/// then keep the generated textures. Weather or sky-quality changes regenerate it.
pub struct StaticSkyLighting;

impl Plugin for StaticSkyLighting {
    fn build(&self, app: &mut App) {
        let settled = PipelinesSettled::default();
        if std::env::var_os("F1_VISUAL_TRACE").is_some() {
            app.add_systems(Last, trace_frames);
        }
        app.insert_resource(settled.clone())
            .add_systems(Update, freeze_sky_lighting.after(crate::sky::update));
        if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render_app.insert_resource(settled).add_systems(
                bevy::render::Render,
                track_pipelines.in_set(bevy::render::RenderSystems::Cleanup),
            );
        }
    }
}

fn track_pipelines(
    cache: Res<bevy::render::render_resource::PipelineCache>,
    settled: Res<PipelinesSettled>,
) {
    use std::sync::atomic::Ordering;
    if cache.waiting_pipelines().next().is_some() {
        settled.0.store(0, Ordering::Relaxed);
    } else {
        settled.0.fetch_add(1, Ordering::Relaxed);
    }
}

type GeneratingProbes<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, bevy::light::GeneratedEnvironmentMapLight>,
        &'static bevy::light::EnvironmentMapLight,
        Has<crate::sky::ProbeWarmup>,
    ),
    Or<(
        With<crate::sky::ProbeWarmup>,
        With<bevy_egui::PrimaryEguiContext>,
    )>,
>;

fn freeze_sky_lighting(
    mut commands: Commands,
    settled: Res<PipelinesSettled>,
    probes: GeneratingProbes,
    session: Res<crate::Session>,
    mut storm: Option<ResMut<crate::sky::Storm>>,
    mut generated_frames: Local<u32>,
) {
    if !session.ready
        || probes.is_empty()
        || probes.iter().any(|(_, light, _, _)| light.is_changed())
    {
        *generated_frames = 0;
        return;
    }
    *generated_frames += 1;
    if *generated_frames <= ENVIRONMENT_SETTLE_FRAMES || !settled.ready() {
        return;
    }
    for (entity, source, baked, warmup) in &probes {
        if let Some(storm) = storm.as_deref_mut() {
            storm
                .env_cache
                .insert(source.environment_map.id(), baked.clone());
        }
        if warmup {
            commands.entity(entity).despawn();
        } else {
            commands
                .entity(entity)
                .remove::<bevy::light::GeneratedEnvironmentMapLight>();
        }
    }
}

/// Optional hitch evidence; enabled only for a separate diagnostic run.
fn trace_frames(
    settled: Res<PipelinesSettled>,
    time: Res<Time<Real>>,
    session: Res<crate::Session>,
    particles: Query<&crate::effects::Particle>,
    mut images: MessageReader<AssetEvent<Image>>,
    mut file: Local<Option<std::fs::File>>,
) {
    use std::io::Write;
    let uploads = images
        .read()
        .filter(|event| {
            matches!(
                event,
                AssetEvent::Added { .. } | AssetEvent::Modified { .. }
            )
        })
        .count();
    let frames_ready = settled.0.load(std::sync::atomic::Ordering::Relaxed);
    let file = file.get_or_insert_with(|| {
        std::fs::File::create(std::env::var_os("F1_VISUAL_TRACE").unwrap()).unwrap()
    });
    let mut sparks = 0;
    let mut smoke = 0;
    for particle in &particles {
        sparks += usize::from(particle.is_spark());
        smoke += usize::from(particle.is_smoke());
    }
    let value = serde_json::json!({
        "elapsed": time.elapsed_secs_f64(),
        "dt_ms": time.delta_secs_f64() * 1000.,
        "pipelines_settled_frames": frames_ready,
        "image_events": uploads,
        "particles": particles.iter().len(),
        "sparks": sparks,
        "smoke": smoke,
        "speed": session.race.entrants[session.player].car.speed(),
        "race_time": session.race.time,
    });
    writeln!(file, "{value}").unwrap();
}

/// Reduce the shutter at low speeds; the chased car's motion vectors remain near zero.
pub fn speed_blur(
    session: Res<crate::Session>,
    frontend: Res<crate::menu::Frontend>,
    mut cameras: Query<&mut MotionBlur, With<bevy_egui::PrimaryEguiContext>>,
) {
    let speed = session.race.entrants[session.player].car.speed() as f32;
    for mut blur in &mut cameras {
        blur.shutter_angle = frontend.video.motion_blur * ((speed - 15.) / 60.).clamp(0., 1.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_configs_match_real_presets() {
        let output = std::process::Command::new("python3")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["-c", "import runpy,json; v=runpy.run_path('../tools/verify_visuals.py')['video']; print(json.dumps([v(p,True) for p in ['low','medium','high','ultra']]))"])
            .output().unwrap();
        assert!(output.status.success());
        let configs: Vec<Video> = serde_json::from_slice(&output.stdout).unwrap();
        for (config, preset) in configs.iter().zip(Quality::ALL) {
            assert_eq!(
                *config,
                preset.video(),
                "verification settings drifted for {preset:?}"
            );
        }
    }

    #[test]
    fn presets_round_trip_and_tweaks_become_custom() {
        for quality in Quality::ALL {
            assert_eq!(quality.video().preset(), Some(quality));
        }
        let mut video = Quality::High.video();
        video.bloom = 0.4;
        assert_eq!(video.preset(), None);
    }

    #[test]
    fn sanitize_clamps_loaded_settings_and_msaa_disables_ssao() {
        let mut video = Video {
            shadow_resolution: 3000,
            shadow_cascades: 9,
            exposure: f32::NAN,
            saturation: 5.,
            anti_alias: AntiAlias::Msaa4,
            ambient_occlusion: Level::Ultra,
            ..Video::default()
        };
        video.sanitize();
        assert_eq!(video.shadow_resolution, 4096);
        assert_eq!(video.shadow_cascades, 4);
        assert_eq!(video.exposure, 0.);
        assert_eq!(video.saturation, 2.);
        assert!(video.ambient_occlusion().is_none());
    }
}
