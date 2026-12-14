//! Compare a clean frame from this camera with the same paused scene.
//! Only the reference is read back. Moving the divider crops the texture.
use super::*;
use crate::graphics::{Quality, Video};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};

pub(super) struct Comparison {
    pub(super) original: (Quality, Video),
    requested: Option<Entity>,
    image: Option<egui::ColorImage>,
    texture: Option<egui::TextureHandle>,
    started: std::time::Instant,
    split: f32,
}

impl Comparison {
    pub(super) fn begin(frontend: &Frontend) -> Self {
        Self {
            original: (frontend.graphics, frontend.video),
            requested: None,
            image: None,
            texture: None,
            started: std::time::Instant::now(),
            split: 0.5,
        }
    }
}

fn captured(event: On<ScreenshotCaptured>, mut menu: ResMut<Frontend>) {
    let Some(state) = menu
        .compare
        .as_mut()
        .filter(|s| s.requested == Some(event.entity))
    else {
        return;
    };
    if let Ok(image) = event.image.clone().try_into_dynamic() {
        let pixels = image.into_rgba8();
        state.image = Some(egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            &pixels,
        ));
    }
}

pub(super) fn show(ui: &mut egui::Ui, menu: &mut Frontend, commands: &mut Commands) {
    let Some(mut state) = menu.compare.take() else {
        return;
    };
    if state.requested.is_none() {
        state.requested = Some(
            commands
                .spawn(Screenshot::primary_window())
                .observe(captured)
                .id(),
        );
    }
    if let Some(image) = state.image.take() {
        state.texture = Some(ui.ctx().load_texture(
            "graphics-reference",
            image,
            egui::TextureOptions::LINEAR,
        ));
    }
    let Some(texture) = state.texture.as_ref() else {
        if state.started.elapsed().as_secs() >= 5 {
            menu.error = Some("Preview unavailable. Try again when loading finishes.".into());
        } else {
            menu.compare = Some(state);
        }
        return;
    };
    let mut close = false;
    let mut undo = false;
    egui::Panel::bottom("compare-actions")
        .frame(egui::Frame::new().fill(BACKDROP).inner_margin(10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                presets(ui, menu);
                undo = ui.button("Cancel").clicked();
                close = ui.button("Keep").clicked();
            });
        });
    let scene = ui.available_rect_before_wrap();
    let mut viewport = ui.ctx().content_rect();
    // Only accept drags above the action bar. Sample the source at the same
    // pixel coordinates as the live image, including the area under the bar.
    viewport.max.y = scene.bottom().min(viewport.bottom());
    let before = state.original.1.preset().map_or("Custom", Quality::label);
    let now = menu.video.preset().map_or("Custom", Quality::label);
    wipe(
        ui,
        viewport,
        ui.ctx().content_rect(),
        texture,
        [before, now],
        &mut state.split,
    );
    if undo {
        (menu.graphics, menu.video) = state.original;
    } else if !close {
        menu.compare = Some(state);
    }
}

pub(super) fn presets(ui: &mut egui::Ui, menu: &mut Frontend) {
    for quality in Quality::ALL {
        let active = menu.video.preset() == Some(quality);
        if ui
            .selectable_label(active, quality.label())
            .on_hover_text(quality.description())
            .clicked()
        {
            menu.graphics = quality;
            menu.video = quality.video();
        }
    }
}

fn wipe(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    full: egui::Rect,
    reference: &egui::TextureHandle,
    names: [&str; 2],
    split: &mut f32,
) {
    let drag = ui
        .interact(rect, ui.id().with("split"), egui::Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    if let Some(pos) = drag.interact_pointer_pos() {
        *split = ((pos.x - rect.left()) / rect.width()).clamp(0., 1.);
    }
    let x = rect.left() + rect.width() * *split;
    let painter = ui.painter_at(rect);
    let mut left = rect;
    left.max.x = x;
    painter.with_clip_rect(left).image(
        reference.id(),
        full,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::WHITE,
    );
    painter.vline(x, rect.y_range(), egui::Stroke::new(2., Color32::WHITE));
    let point = egui::pos2(x, rect.center().y);
    painter.circle_filled(point, 16., Color32::WHITE);
    for d in [-1., 1.] {
        let at = |dx, dy| point + egui::vec2(dx * d, dy);
        painter.add(egui::Shape::line(
            vec![at(4., -5.), at(9., 0.), at(4., 5.)],
            egui::Stroke::new(2., WELL),
        ));
        let origin = if d < 0. {
            rect.left_top()
        } else {
            rect.right_top()
        };
        let center = origin + egui::vec2(-d * 54., 23.);
        painter.rect_filled(
            egui::Rect::from_center_size(center, egui::vec2(90., 28.)),
            4.,
            Color32::from_black_alpha(214),
        );
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            names[usize::from(d > 0.)],
            egui::FontId::proportional(16.),
            Color32::WHITE,
        );
    }
}

/// Same Spa benchmark tick (213), track mesh and camera at Medium and High.
pub(super) fn examples(ui: &mut egui::Ui) {
    let id = egui::Id::new("spa-presets");
    let textures = ui
        .ctx()
        .data(|d| d.get_temp::<[egui::TextureHandle; 2]>(id))
        .unwrap_or_else(|| {
            let pair = [
                include_bytes!("../../menu/spa-medium.jpg").as_slice(),
                include_bytes!("../../menu/spa-high.jpg").as_slice(),
            ]
            .map(|bytes| {
                let img = Image::from_buffer(
                    bytes,
                    bevy::image::ImageType::Extension("jpg"),
                    bevy::image::CompressedImageFormats::NONE,
                    true,
                    bevy::image::ImageSampler::linear(),
                    default(),
                )
                .expect("embedded Spa JPEG")
                .try_into_dynamic()
                .unwrap()
                .into_rgba8();
                let pixels = egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    &img,
                );
                ui.ctx()
                    .load_texture("spa-example", pixels, egui::TextureOptions::LINEAR)
            });
            ui.ctx().data_mut(|d| d.insert_temp(id, pair.clone()));
            pair
        });
    let width = ui.available_width().min(972.);
    let rect = ui
        .add(egui::Image::new((
            textures[1].id(),
            egui::vec2(width, width * 420. / 972.),
        )))
        .rect;
    let mut split = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.5);
    wipe(ui, rect, rect, &textures[0], ["Medium", "High"], &mut split);
    ui.data_mut(|d| d.insert_temp(id, split));
}
