//! Isolated studio view of the selected car, rendered into the setup menu.
use super::{Frontend, Screen, Tab};
use crate::Session;
use bevy::{
    asset::{LoadState, RecursiveDependencyLoadState},
    camera::{visibility::RenderLayers, Exposure, RenderTarget, ScalingMode},
    core_pipeline::tonemapping::Tonemapping,
    prelude::*,
    render::render_resource::TextureFormat,
    world_serialization::{WorldAsset, WorldInstanceReady},
};
use bevy_egui::{egui, EguiTextureHandle, EguiUserTextures};
use racecraft_sim::Compound;

const LAYER: usize = 2;
const SIZE: (u32, u32) = (1200, 620);

#[derive(Component)]
pub(crate) struct PreviewCamera;

#[derive(Component)]
pub(crate) struct PreviewLight;

#[derive(Resource)]
pub(crate) struct CarPreview {
    texture: egui::TextureId,
    selected: Option<(String, Compound, String, String)>,
    root: Option<Entity>,
    asset: Option<Handle<WorldAsset>>,
    textures: Vec<Handle<Image>>,
    scene_ready: bool,
    pub(super) ready: bool,
    failed: bool,
    retry_at: f64,
    rendered_frames: u8,
}

impl CarPreview {
    #[cfg(test)]
    pub(super) fn test_stub() -> Self {
        Self {
            texture: egui::TextureId::default(),
            selected: None,
            root: None,
            asset: None,
            textures: Vec::new(),
            scene_ready: false,
            ready: false,
            failed: false,
            retry_at: 0.,
            rendered_frames: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn root(&self) -> Option<Entity> {
        self.root
    }

    #[cfg(test)]
    pub(super) fn selected_car(&self) -> Option<&str> {
        self.selected.as_ref().map(|(car, ..)| car.as_str())
    }

    #[cfg(test)]
    pub(super) fn model_path(&self) -> Option<&std::path::Path> {
        Some(self.asset.as_ref()?.path()?.path())
    }

    pub(super) fn show(&self, ui: &mut egui::Ui) {
        let aspect = SIZE.0 as f32 / SIZE.1 as f32;
        let width = ui
            .available_width()
            .min(ui.available_height().max(150.) * aspect);
        let size = egui::vec2(width, width / aspect);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        self.paint(ui, rect);
    }

    fn paint(&self, ui: &egui::Ui, rect: egui::Rect) {
        let painter = ui.painter_at(rect);
        if self.ready {
            // A soft contact shadow on the team-coloured studio floor.
            for i in 0..18 {
                let extent = 1. - i as f32 * 0.029;
                let points = (0..48)
                    .map(|n| {
                        let a = n as f32 * std::f32::consts::TAU / 48.;
                        let x = a.cos() * 0.45 * extent;
                        rect.center()
                            + egui::vec2(
                                x * rect.width(),
                                (0.16 - x * 0.38 + a.sin() * 0.133 * extent) * rect.height(),
                            )
                    })
                    .collect();
                painter.add(egui::Shape::convex_polygon(
                    points,
                    egui::Color32::from_black_alpha(18),
                    egui::Stroke::NONE,
                ));
            }
            painter.image(
                self.texture,
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
        }
        if !self.ready {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                if self.failed {
                    "Car preview unavailable. Check the car assets."
                } else {
                    "Loading car…"
                },
                egui::FontId::proportional(17.),
                super::DIM,
            );
        }
    }
}

pub(crate) fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<EguiUserTextures>,
) {
    let image = images.add(Image::new_target_texture(
        SIZE.0,
        SIZE.1,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let texture = textures.add_image(EguiTextureHandle::Strong(image.clone()));
    commands.insert_resource(CarPreview {
        texture,
        selected: None,
        root: None,
        asset: None,
        textures: Vec::new(),
        scene_ready: false,
        ready: false,
        failed: false,
        retry_at: 0.,
        rendered_frames: 0,
    });
    commands.spawn((
        PreviewCamera,
        Camera3d::default(),
        Camera {
            order: -2,
            is_active: false,
            clear_color: Color::NONE.into(),
            ..default()
        },
        RenderTarget::Image(image.into()),
        RenderLayers::layer(LAYER),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 3.24,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(9., 4.3, 8.).looking_at(Vec3::new(0., 0.56, 0.14), Vec3::Y),
        Exposure { ev100: 8.9 },
        Tonemapping::AcesFitted,
        Msaa::Sample4,
    ));
    for (position, intensity) in [
        (Vec3::new(4., 7., 6.), 4_000_000.),
        (Vec3::new(-5., 3., -4.), 3_400_000.),
        (Vec3::new(0., 6., -2.), 1_600_000.),
    ] {
        commands.spawn((
            PreviewLight,
            PointLight {
                intensity,
                range: 30.,
                radius: 3.,
                shadow_maps_enabled: position.x > 0.,
                ..default()
            },
            Transform::from_translation(position),
            Visibility::Hidden,
            RenderLayers::layer(LAYER),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn update(
    mut commands: Commands,
    frontend: Res<Frontend>,
    session: Res<Session>,
    server: Res<AssetServer>,
    time: Res<Time>,
    mut preview: ResMut<CarPreview>,
    pipelines: Res<crate::graphics::PipelinesSettled>,
    textures: Res<crate::textures::TextureJobs>,
    meshes: Res<crate::meshes::MeshJobs>,
    mut cameras: Query<&mut Camera, With<PreviewCamera>>,
    mut lights: Query<&mut Visibility, With<PreviewLight>>,
) {
    // Prewarm while on the grid page. Once complete this is a static
    // studio photograph, so leave the render target untouched between visits.
    let visible = matches!(session.screen, Screen::Main | Screen::Paused)
        && matches!(frontend.tab, Tab::Track | Tab::Car | Tab::Setup)
        && frontend.benchmark.child.is_none();
    if !visible || preview.ready {
        for mut camera in &mut cameras {
            camera.is_active = false;
        }
        for mut light in &mut lights {
            light.set_if_neq(Visibility::Hidden);
        }
        if !visible {
            if !preview.ready {
                preview.rendered_frames = 0;
            }
            return;
        }
    }
    let selected = (
        frontend.draft.car.clone(),
        frontend.draft.setup.compound,
        frontend.draft.team.clone(),
        frontend.draft.driver.clone(),
    );
    if preview.ready && preview.selected.as_ref() == Some(&selected) {
        return;
    }
    let retry = preview.failed && time.elapsed_secs_f64() >= preview.retry_at;
    let model = || {
        let team = frontend
            .teams
            .selection(&frontend.draft.team, &frontend.draft.driver)
            .ok()
            .map(|(team, _)| team.id.as_str());
        crate::assets::model_path(&frontend.draft, team, false)
    };
    if retry {
        server.reload(model());
        for texture in &preview.textures {
            if let Some(path) = server.get_path(texture.id()) {
                server.reload(path);
            }
        }
    }
    if retry
        || preview
            .selected
            .as_ref()
            .is_none_or(|previous| *previous != selected)
    {
        if let Some(root) = preview.root.take() {
            commands.entity(root).despawn();
        }
        let scene = server.load(GltfAssetLabel::Scene(0).from_asset(model()));
        preview.root = Some(
            commands
                .spawn((WorldAssetRoot(scene.clone()), Transform::default()))
                .observe(ready)
                .id(),
        );
        preview.asset = Some(scene);
        preview.selected = Some(selected);
        preview.ready = false;
        preview.rendered_frames = 0;
        preview.scene_ready = false;
        preview.textures.clear();
        preview.failed = false;
        preview.retry_at = time.elapsed_secs_f64() + 5.;
    }
    preview.failed = preview.asset.as_ref().is_some_and(|asset| {
        matches!(
            server.get_load_state(asset.id()),
            Some(LoadState::Failed(_))
        ) || matches!(
            server.get_recursive_dependency_load_state(asset.id()),
            Some(RecursiveDependencyLoadState::Failed(_))
        )
    }) || preview.textures.iter().any(|texture| {
        matches!(
            server.get_load_state(texture.id()),
            Some(LoadState::Failed(_))
        )
    });
    let loaded = preview.scene_ready
        && textures.pending == 0
        && meshes.pending == 0
        && !preview.failed
        && preview
            .textures
            .iter()
            .all(|texture| server.is_loaded_with_dependencies(texture.id()));
    for mut camera in &mut cameras {
        camera.is_active = loaded;
    }
    for mut light in &mut lights {
        light.set_if_neq(if loaded {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    // Asset readiness precedes GPU upload and pipeline specialization.
    // Keep the first incomplete render passes out of the UI.
    preview.rendered_frames = if loaded {
        preview.rendered_frames.saturating_add(1)
    } else {
        0
    };
    preview.ready = preview.rendered_frames >= 5 && pipelines.ready();
}

#[allow(clippy::too_many_arguments)]
fn ready(
    event: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    surfaces: Query<(
        &bevy::gltf::GltfMaterialName,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    server: Res<AssetServer>,
    frontend: Res<Frontend>,
    mut preview: ResMut<CarPreview>,
) {
    if preview.root != Some(event.entity) {
        return;
    }
    for entity in children.iter_descendants(event.entity) {
        commands.entity(entity).insert(RenderLayers::layer(LAYER));
        if let Ok((name, handle)) = surfaces.get(entity) {
            if let Some(source) = materials.get(&handle.0) {
                let mut material = source.clone();
                crate::materials::calibrate(&name.0, &mut material);
                if let Some((car, compound, team, driver)) = preview
                    .selected
                    .clone()
                    .filter(|(car, ..)| matches!(car.as_str(), "gen22" | "gen26"))
                {
                    if car == "gen22" && name.0 == "tyre" {
                        let texture = server.load(crate::materials::tyre_texture(None, compound));
                        material.base_color_texture = Some(texture.clone());
                        preview.textures.push(texture);
                    } else if let Some(path) = frontend
                        .teams
                        .selection(&team, &driver)
                        .ok()
                        .and_then(|(team, driver)| {
                            crate::materials::car_texture(
                                &frontend.draft,
                                &crate::teams::Teams::identity(team, driver),
                                // 2048² is plenty for the preview and keeps a
                                // paused race plus preview inside 4 GB GPUs.
                                Some("lod1"),
                                &name.0,
                            )
                        })
                    {
                        let texture = server.load(path);
                        material.base_color = Color::WHITE;
                        material.base_color_texture = Some(texture.clone());
                        material.base_color_channel = bevy::mesh::UvChannel::Uv0;
                        preview.textures.push(texture);
                    }
                }
                commands
                    .entity(entity)
                    .insert(MeshMaterial3d(materials.add(material)));
            }
        }
    }
    preview.scene_ready = true;
}
