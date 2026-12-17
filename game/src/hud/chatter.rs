//! Keep each line over its moving source, including in rear view.
use super::{scale, Color, HudStyle};
use crate::{audio::GameAudio, menu::Screen, Session};
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts, PrimaryEguiContext};

pub fn draw(
    mut contexts: EguiContexts,
    camera: Query<(&Camera, &GlobalTransform), With<PrimaryEguiContext>>,
    session: Res<Session>,
    audio: Res<GameAudio>,
    style: Res<HudStyle>,
    fixed: Res<Time<Fixed>>,
) -> Result {
    if !session.ready || session.screen != Screen::Racing || session.paused {
        return Ok(());
    }
    let Ok((camera, transform)) = camera.single() else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?;
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("driver-lines"),
    ));
    let mut occupied = [egui::Rect::NOTHING; crate::audio::MAX_LINES];
    for (slot, (index, text)) in audio.lines().enumerate() {
        let pose = session
            .poses
            .at(&session.race, index, fixed.overstep_fraction_f64());
        let Some(p) = camera.world_to_ndc(transform, pose.origin.as_vec3() + Vec3::Y * 1.65) else {
            continue;
        };
        if !(0.0..=1.).contains(&p.z) || p.x.abs() > 1. || p.y.abs() > 1. {
            continue;
        }
        let anchor = screen.center() + egui::vec2(p.x, -p.y) * screen.size() * 0.5;
        let distance = transform.translation().distance(pose.origin.as_vec3());
        let size = ((32. - distance * 0.32).max(19.) * scale(screen.size())).max(13.);
        let [r, g, b] = session
            .identities
            .get(index)
            .and_then(Option::as_ref)
            .map_or([255; 3], |id| id.primary);
        let tint = |v: u8| (v as f32 * 0.78 + 56.) as u8;
        let color = Color::from_rgb(tint(r), tint(g), tint(b));
        let font = egui::FontId::new(size, style.bold.clone());
        let extent = painter
            .layout_no_wrap(text.into(), font.clone(), color)
            .size();
        let mut rect =
            egui::Rect::from_center_size(anchor - egui::vec2(0., extent.y * 0.5), extent)
                .expand(3.);
        if rect.width() > screen.width() {
            continue;
        }
        rect = rect.translate(egui::vec2(
            (screen.left() - rect.left()).max(0.) - (rect.right() - screen.right()).max(0.),
            0.,
        ));
        while let Some(other) = occupied[..slot].iter().find(|r| r.intersects(rect)) {
            rect = rect.translate(egui::vec2(0., other.top() - rect.bottom() - 2.));
        }
        if rect.top() < screen.top() {
            continue;
        }
        occupied[slot] = rect;
        let outline = (size * 0.085).max(1.);
        for (x, y) in [
            (-1., 0.),
            (1., 0.),
            (0., 1.),
            (0., -1.),
            (-0.7, 0.7),
            (0.7, 0.7),
            (-0.7, -0.7),
            (0.7, -0.7),
        ] {
            painter.text(
                rect.center() + egui::vec2(x, y) * outline,
                egui::Align2::CENTER_CENTER,
                text,
                font.clone(),
                Color::BLACK,
            );
        }
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font,
            color,
        );
    }
    Ok(())
}
