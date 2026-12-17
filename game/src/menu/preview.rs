//! Copy the post-processed game camera before egui draws. Only one target is
//! written per frame. Swapping targets freezes the reference without a readback.
use super::*;
use bevy::{
    camera::NormalizedRenderTarget,
    core_pipeline::{
        blit::{self, BlitPipeline, BlitPipelineKey},
        Core3d, Core3dSystems,
    },
    render::{
        camera::ExtractedCamera,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::*,
        renderer::{RenderContext, ViewQuery},
        texture::GpuImage,
        view::ViewTarget,
        RenderApp, RenderStartup,
    },
    window::PrimaryWindow,
};
use bevy_egui::{EguiTextureHandle, EguiUserTextures};

pub(crate) struct TrackPreview;
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
struct Capture(Option<AssetId<Image>>);

#[derive(Resource)]
struct Pipeline(CachedRenderPipelineId);

const FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

impl Plugin for TrackPreview {
    fn build(&self, app: &mut App) {
        app.init_resource::<Capture>()
            .add_plugins(ExtractResourcePlugin::<Capture>::default())
            .add_systems(Last, prepare);
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .add_systems(RenderStartup, setup.after(blit::init_blit_pipeline))
                .add_systems(
                    Core3d,
                    copy_scene
                        .after(Core3dSystems::PostProcess)
                        .before(bevy_egui::render::egui_pass),
                );
        }
    }
}

#[derive(Default)]
struct Targets {
    size: UVec2,
    images: Option<[Handle<Image>; 2]>,
}

#[allow(clippy::too_many_arguments)]
fn prepare(
    mut menu: ResMut<Frontend>,
    session: Res<Session>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut targets: Local<Targets>,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<EguiUserTextures>,
    mut capture: ResMut<Capture>,
    pipelines: Option<Res<crate::graphics::PipelinesSettled>>,
    textures_pending: Option<Res<crate::textures::TextureJobs>>,
    meshes_pending: Option<Res<crate::meshes::MeshJobs>>,
) {
    let enabled = matches!(menu.tab, Tab::Graphics | Tab::Effects)
        && matches!(session.screen, Screen::Main | Screen::Paused)
        && session.ready
        && menu.benchmark.child.is_none();
    if enabled && menu.preview.settling > 0 {
        let ready = pipelines.is_none_or(|p| p.ready())
            && textures_pending.is_none_or(|jobs| jobs.pending == 0)
            && meshes_pending.is_none_or(|jobs| jobs.pending == 0);
        menu.preview.settling = if ready { menu.preview.settling - 1 } else { 4 };
    }
    let mut size = windows
        .single()
        .ok()
        .filter(|_| enabled)
        .map_or(UVec2::ZERO, |w| w.physical_size());
    if size.max_element() > 2560 {
        size = (size.as_vec2() * (2560. / size.max_element() as f32))
            .round()
            .as_uvec2();
    }
    // Keep the frozen frame and its live counterpart at the same resolution
    // until Undo or a row change ends this comparison.
    if enabled && menu.preview.baseline.is_some() && targets.images.is_some() {
        if size.min_element() > 0 {
            let p = &mut menu.preview;
            p.live_aspect = size.x as f32 / size.y as f32;
            p.aspect = p.live_aspect.min(p.frozen_aspect);
        }
        size = targets.size;
    }
    if size != targets.size {
        if let Some(old) = targets.images.take() {
            for image in old {
                textures.remove_image(image.id());
            }
        }
        targets.size = size;
        menu.preview.ids = None;
        menu.preview.baseline = None;
        if size.min_element() > 0 {
            let pair = std::array::from_fn(|_| {
                let mut image = Image::new_target_texture(size.x, size.y, FORMAT, None);
                image.asset_usage = bevy::asset::RenderAssetUsages::RENDER_WORLD;
                images.add(image)
            });
            menu.preview.ids = Some(
                pair.clone()
                    .map(|h| textures.add_image(EguiTextureHandle::Strong(h))),
            );
            menu.preview.aspect = size.x as f32 / size.y as f32;
            menu.preview.frozen_aspect = menu.preview.aspect;
            menu.preview.live_aspect = menu.preview.aspect;
            targets.images = Some(pair);
        }
    }
    let next = targets
        .images
        .as_ref()
        .map(|pair| pair[menu.preview.live].id());
    if next != capture.0 {
        capture.0 = next;
    }
}

fn setup(mut commands: Commands, blit: Res<BlitPipeline>, cache: Res<PipelineCache>) {
    commands.insert_resource(Pipeline(cache.queue_render_pipeline(blit.specialize(
        BlitPipelineKey {
            target_format: FORMAT,
            blend_state: None,
            samples: 1,
            source_space: None,
        },
    ))));
}

fn copy_scene(
    view: ViewQuery<(&ViewTarget, &ExtractedCamera)>,
    capture: Res<Capture>,
    images: Res<RenderAssets<GpuImage>>,
    cache: Res<PipelineCache>,
    pipeline: Res<Pipeline>,
    blit: Res<BlitPipeline>,
    mut ctx: RenderContext,
) {
    let Some(dst) = capture.0.and_then(|id| images.get(id)) else {
        return;
    };
    let (target, camera) = view.into_inner();
    if !matches!(
        camera.target.as_ref(),
        Some(NormalizedRenderTarget::Window(_))
    ) {
        return;
    }
    let Some(pipe) = cache.get_render_pipeline(pipeline.0) else {
        return;
    };
    let bind = blit.create_bind_group(ctx.render_device(), target.main_texture_view(), &cache);
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("Spa graphics preview"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &dst.texture_view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(pipe);
    pass.set_bind_group(0, &bind, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_follow_the_settings_page_and_release_the_egui_handles() {
        let mut app = App::new();
        let mut session = crate::tests::session();
        session.screen = Screen::Paused;
        session.ready = true;
        let mut menu = Frontend::new(&Options::parse(std::iter::empty()).unwrap());
        menu.tab = Tab::Graphics;
        app.insert_resource(session)
            .insert_resource(menu)
            .init_resource::<Assets<Image>>()
            .init_resource::<EguiUserTextures>()
            .init_resource::<Capture>()
            .add_systems(Last, prepare);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution: (320, 180).into(),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.update();
        let active = |app: &App| app.world().resource::<Capture>().0;
        let first = active(&app).unwrap();
        app.world_mut().resource_mut::<Frontend>().preview.live = 1;
        app.update();
        let second = active(&app).unwrap();
        assert_ne!(first, second);
        let baseline = app.world().resource::<Frontend>().video;
        app.world_mut().resource_mut::<Frontend>().preview.baseline = Some(baseline);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set_physical_resolution(640, 480);
        app.update();
        assert_eq!(active(&app), Some(second));
        let preview = &app.world().resource::<Frontend>().preview;
        assert_eq!(preview.frozen_aspect, 16. / 9.);
        assert_eq!(preview.live_aspect, 4. / 3.);
        assert_eq!(preview.aspect, 4. / 3.);
        assert_eq!(
            app.world().resource::<Frontend>().preview.baseline,
            Some(baseline)
        );
        app.world_mut().resource_mut::<Frontend>().preview.baseline = None;
        app.update();
        let resized = active(&app).unwrap();
        assert_ne!(second, resized);
        assert_eq!(app.world().resource::<Frontend>().preview.aspect, 4. / 3.);
        app.world_mut().resource_mut::<Frontend>().tab = Tab::Hud;
        app.update();
        assert_eq!(active(&app), None);
        let textures = app.world().resource::<EguiUserTextures>();
        for id in [first, second, resized] {
            assert!(textures.image_id(id).is_none());
        }
    }
}
