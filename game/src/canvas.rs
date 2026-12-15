//! Immediate HUD geometry submitted to egui's Bevy render pass.

use bevy_egui::egui::{
    self, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, Vec2,
};
use std::sync::OnceLock;

struct DiscLut {
    unit: Vec<(f32, f32)>,
    indices: Vec<u32>,
}

impl DiscLut {
    fn build(n: u32) -> Self {
        let mut unit = Vec::with_capacity(n as usize + 1);
        for index in 0..=n {
            let angle = index as f32 / n as f32 * std::f32::consts::TAU;
            let (s, c) = angle.sin_cos();
            unit.push((c, s));
        }
        let mut indices = Vec::with_capacity(n as usize * 3);
        for index in 1..=n {
            indices.extend_from_slice(&[0, index, index + 1]);
        }
        Self { unit, indices }
    }
}

type RimStep = (f32, f32, [(f32, Color32); 7]);

struct RimLut {
    /// `(cos, sin, [(depth, color); 7])` per angular step.
    steps: Vec<RimStep>,
    indices: Vec<u32>,
}

impl RimLut {
    fn build(n: u32) -> Self {
        let mut steps = Vec::with_capacity(n as usize + 1);
        let mut indices = Vec::with_capacity(n as usize * 6 * 6);
        let stride = 7u32;
        for i in 0..=n {
            let angle = i as f32 / n as f32 * std::f32::consts::TAU;
            let (y, x) = angle.sin_cos();
            let light = -0.58 * x - 0.815 * y;
            let glint = (0.84 * x - 0.543 * y).abs().powi(42);
            let shine = light.abs().powi(18);
            let front = light.max(0.);
            let back = (-light).max(0.);
            let raw = [
                (0., 12.),
                (0.13, 42. + 155. * front + 66. * shine),
                (0.33, 24. + 84. * front + 125. * glint),
                (0.55, 19. + 28. * back + 53. * glint),
                (0.76, 34. + 130. * back + 85. * shine),
                (0.92, 15. + 29. * back),
                (1., 5.),
            ];
            let stops = raw.map(|(depth, luma)| {
                (
                    depth,
                    Color32::from_rgb((luma * 0.96) as u8, luma as u8, (luma * 1.045) as u8),
                )
            });
            steps.push((x, y, stops));
            if i > 0 {
                for j in 1..stride {
                    let k = i * stride + j;
                    indices.extend_from_slice(&[
                        k - stride - 1,
                        k - stride,
                        k,
                        k - stride - 1,
                        k,
                        k - 1,
                    ]);
                }
            }
        }
        Self { steps, indices }
    }
}

fn disc_lut(large: bool) -> &'static DiscLut {
    static SMALL: OnceLock<DiscLut> = OnceLock::new();
    static LARGE: OnceLock<DiscLut> = OnceLock::new();
    if large {
        LARGE.get_or_init(|| DiscLut::build(64))
    } else {
        SMALL.get_or_init(|| DiscLut::build(24))
    }
}

fn rim_lut(large: bool) -> &'static RimLut {
    static SMALL: OnceLock<RimLut> = OnceLock::new();
    static LARGE: OnceLock<RimLut> = OnceLock::new();
    if large {
        LARGE.get_or_init(|| RimLut::build(128))
    } else {
        SMALL.get_or_init(|| RimLut::build(24))
    }
}

pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Hud {
    pub painter: Painter,
    pub size: Vec2,
    pub finish: Finish,
}

#[derive(Clone, Copy)]
pub enum Finish {
    Digital,
    Analog,
}

pub struct SurfaceColors {
    pub top: Color32,
    pub bottom: Color32,
    pub edge: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub accent: Color32,
}

impl Finish {
    pub fn colors(self) -> SurfaceColors {
        match self {
            Self::Digital => SurfaceColors {
                top: Color32::from_rgb(34, 37, 36),
                bottom: Color32::from_rgb(10, 13, 13),
                edge: Color32::from_rgb(84, 87, 79),
                ink: Color32::from_rgb(234, 240, 213),
                muted: Color32::from_rgb(163, 172, 153),
                accent: Color32::from_rgb(246, 61, 49),
            },
            Self::Analog => SurfaceColors {
                top: Color32::from_rgb(34, 35, 36),
                bottom: Color32::from_rgb(12, 14, 16),
                edge: Color32::from_rgb(85, 88, 89),
                ink: Color32::from_rgb(235, 233, 219),
                muted: Color32::from_rgb(174, 177, 171),
                accent: Color32::from_rgb(223, 225, 211),
            },
        }
    }
}

pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (r * 255.0) as u8,
        (g * 255.0) as u8,
        (b * 255.0) as u8,
        (a * 255.0) as u8,
    )
}

impl Hud {
    /// A chamfered instrument plate with a directional material highlight.
    pub fn plate(&self, rect: Rect, cut: f32, top: Color32, bottom: Color32, edge: Color32) {
        let cut = cut.min(rect.height() * 0.5).min(rect.width() * 0.5);
        let points = vec![
            Pos2::new(rect.left() + cut, rect.top()),
            Pos2::new(rect.right() - cut, rect.top()),
            Pos2::new(rect.right(), rect.top() + cut),
            Pos2::new(rect.right(), rect.bottom() - cut),
            Pos2::new(rect.right() - cut, rect.bottom()),
            Pos2::new(rect.left() + cut, rect.bottom()),
            Pos2::new(rect.left(), rect.bottom() - cut),
            Pos2::new(rect.left(), rect.top() + cut),
        ];
        let mut mesh = egui::Mesh::default();
        for point in &points {
            mesh.colored_vertex(
                *point,
                top.lerp_to_gamma(bottom, (point.y - rect.top()) / rect.height()),
            );
        }
        for index in 1..7 {
            mesh.add_triangle(0, index, index + 1);
        }
        self.painter.add(egui::Shape::mesh(mesh));
        self.painter
            .add(egui::Shape::closed_line(points, Stroke::new(1., edge)));
    }

    /// A radial material ramp for dial faces, turned hubs and lamp lenses.
    pub fn disc(&self, center: (f32, f32), radius: f32, inner: Color32, outer: Color32) {
        let lut = disc_lut(radius > 30.);
        let mut mesh = egui::Mesh::default();
        mesh.vertices.reserve(lut.unit.len() + 1);
        mesh.colored_vertex(Pos2::new(center.0, center.1), inner);
        for &(c, s) in &lut.unit {
            mesh.colored_vertex(
                Pos2::new(center.0 + radius * c, center.1 + radius * s),
                outer,
            );
        }
        mesh.indices.extend_from_slice(&lut.indices);
        self.painter.add(egui::Shape::mesh(mesh));
    }
    /// Concentric facets of turned metal. Opposed facets catch the same
    /// overhead light on opposite sides of the rim.
    pub fn rim(&self, center: (f32, f32), r: f32, width: f32) {
        let lut = rim_lut(r > 20.);
        let mut mesh = egui::Mesh::default();
        mesh.vertices.reserve(lut.steps.len() * 7);
        for &(x, y, stops) in &lut.steps {
            for (depth, color) in stops {
                let radius = r - depth * width;
                mesh.colored_vertex(
                    Pos2::new(center.0 + x * radius, center.1 + y * radius),
                    color,
                );
            }
        }
        mesh.indices.extend_from_slice(&lut.indices);
        self.painter.add(egui::Shape::mesh(mesh));
    }

    /// An oblique reflection in curved glass. The soft edge falls away above
    /// the needle pivot, leaving the centre of the dial clear.
    pub fn glass(&self, c: (f32, f32), r: f32) {
        let mut mesh = egui::Mesh::default();
        for i in 0..=48 {
            let x = i as f32 / 24. - 1.;
            let edge = (1. - x * x).max(0.).sqrt();
            let bottom = -edge * (0.22 + 0.02 * x);
            let power = (1. - 0.52 * x) * edge;
            for (j, (t, alpha)) in [
                (0., 0.),
                (0.045, 51.),
                (0.12, 31.),
                (0.76, 9.),
                (0.96, 18.),
                (1., 0.),
            ]
            .into_iter()
            .enumerate()
            {
                let y = -edge + (bottom + edge) * t;
                let pos = Pos2::new(
                    c.0 + r * (0.977 * x - 0.212 * y),
                    c.1 + r * (0.212 * x + 0.977 * y),
                );
                mesh.colored_vertex(
                    pos,
                    Color32::from_rgba_unmultiplied(202, 225, 248, (power * alpha) as u8),
                );
                if i > 0 && j > 0 {
                    let k = i * 6 + j as u32;
                    mesh.add_triangle(k - 7, k - 6, k);
                    mesh.add_triangle(k - 7, k, k - 1);
                }
            }
        }
        self.painter.add(egui::Shape::mesh(mesh));
    }

    /// Reflection across the top lip of a recessed LCD.
    pub fn lcd_glass(&self, rect: Rect) {
        let mut mesh = egui::Mesh::default();
        for (x, depth, alpha) in [
            (0., 0.62, 24),
            (0.24, 0.5, 36),
            (0.68, 0.33, 20),
            (1., 0.22, 8),
        ] {
            let start = mesh.vertices.len() as u32;
            for (t, a) in [(0., alpha), (0.95, alpha / 2), (1., 0)] {
                mesh.colored_vertex(
                    rect.min + Vec2::new(x * rect.width(), t * depth * rect.height()),
                    Color32::from_rgba_unmultiplied(190, 221, 230, a),
                );
            }
            if start > 0 {
                for k in start..start + 2 {
                    mesh.add_triangle(k - 3, k, k + 1);
                    mesh.add_triangle(k - 3, k + 1, k - 2);
                }
            }
        }
        self.painter.add(egui::Shape::mesh(mesh));
    }

    /// Seven illuminated bars plus a decimal point, drawn without a font atlas.
    pub fn segments(
        &self,
        height: f32,
        position: (f32, f32),
        align: Align,
        color: Color32,
        text: &str,
    ) {
        let advance = |ch| match ch {
            '.' | ':' | '°' => height * 0.28,
            '/' => height * 0.42,
            _ => height * 0.72,
        };
        let width = text.chars().map(advance).sum::<f32>();
        let mut x = position.0
            - match align {
                Align::Left => 0.,
                Align::Center => width * 0.5,
                Align::Right => width,
            };
        let y = position.1;
        let off = Color32::from_rgb(28, 29, 28);
        let mut bars = egui::Mesh::default();
        let w = height * 0.58;
        let t = height * 0.095;
        let mid = height * 0.5;
        let mut push_hex = |pts: [Pos2; 6], fill: Color32| {
            let base = bars.vertices.len() as u32;
            for pt in pts {
                bars.colored_vertex(pt, fill);
            }
            bars.indices.extend_from_slice(&[
                base,
                base + 1,
                base + 2,
                base,
                base + 2,
                base + 3,
                base,
                base + 3,
                base + 4,
                base,
                base + 4,
                base + 5,
            ]);
            // Feather the outside of each convex bar within the same mesh.
            let fringe = 0.5 / self.painter.ctx().pixels_per_point();
            for i in 0..6 {
                let a = (pts[i] - pts[(i + 5) % 6]).normalized();
                let b = (pts[(i + 1) % 6] - pts[i]).normalized();
                let normal = (a + b).normalized().rot90();
                bars.colored_vertex(pts[i] + normal * fringe, Color32::TRANSPARENT);
                let j = base + i as u32;
                let k = base + ((i + 1) % 6) as u32;
                bars.indices
                    .extend_from_slice(&[j, j + 6, k + 6, j, k + 6, k]);
            }
        };
        for ch in text.chars() {
            let mask = segment_mask(ch);
            if mask != 0 {
                let horizontal = |cy: f32| {
                    [
                        Pos2::new(x + t * 0.55, cy),
                        Pos2::new(x + t * 1.35, cy - t * 0.5),
                        Pos2::new(x + w - t * 1.35, cy - t * 0.5),
                        Pos2::new(x + w - t * 0.55, cy),
                        Pos2::new(x + w - t * 1.35, cy + t * 0.5),
                        Pos2::new(x + t * 1.35, cy + t * 0.5),
                    ]
                };
                let vertical = |cx: f32, top: f32, bottom: f32| {
                    [
                        Pos2::new(cx, top),
                        Pos2::new(cx + t * 0.5, top + t * 0.65),
                        Pos2::new(cx + t * 0.5, bottom - t * 0.65),
                        Pos2::new(cx, bottom),
                        Pos2::new(cx - t * 0.5, bottom - t * 0.65),
                        Pos2::new(cx - t * 0.5, top + t * 0.65),
                    ]
                };
                for (bit, polygon) in [
                    horizontal(y + t * 0.5),
                    vertical(x + w - t * 0.5, y + t * 0.8, y + mid - t * 0.25),
                    vertical(x + w - t * 0.5, y + mid + t * 0.25, y + height - t * 0.8),
                    horizontal(y + height - t * 0.5),
                    vertical(x + t * 0.5, y + mid + t * 0.25, y + height - t * 0.8),
                    vertical(x + t * 0.5, y + t * 0.8, y + mid - t * 0.25),
                    horizontal(y + mid),
                ]
                .into_iter()
                .enumerate()
                {
                    push_hex(polygon, if mask & (1 << bit) != 0 { color } else { off });
                }
            } else {
                match ch {
                    '.' => self.circle((x + height * 0.07, y + height - t), t * 0.6, color),
                    ':' => {
                        self.circle((x + height * 0.07, y + height * 0.3), t * 0.6, color);
                        self.circle((x + height * 0.07, y + height * 0.72), t * 0.6, color);
                    }
                    '/' => self.line(
                        (x + height * 0.02, y + height),
                        (x + height * 0.28, y),
                        t * 0.7,
                        color,
                    ),
                    '%' => {
                        self.line(
                            (x + height * 0.05, y + height * 0.9),
                            (x + height * 0.53, y + height * 0.1),
                            t * 0.7,
                            color,
                        );
                        for (cx, cy) in [
                            (x + height * 0.13, y + height * 0.18),
                            (x + height * 0.45, y + height * 0.82),
                        ] {
                            self.painter.circle_stroke(
                                Pos2::new(cx, cy),
                                height * 0.09,
                                Stroke::new(t * 0.5, color),
                            );
                        }
                    }
                    '°' => {
                        self.painter.circle_stroke(
                            Pos2::new(x + t, y + t),
                            t,
                            Stroke::new(t * 0.5, color),
                        );
                    }
                    '+' => {
                        self.line(
                            (x + w * 0.5, y + height * 0.3),
                            (x + w * 0.5, y + height * 0.7),
                            t,
                            color,
                        );
                        self.line((x, y + mid), (x + w, y + mid), t, color);
                    }
                    _ => {}
                }
            }
            x += advance(ch);
        }
        if !bars.vertices.is_empty() {
            self.painter.add(egui::Shape::mesh(bars));
        }
    }
    /// Whether every character has a seven-segment form.
    pub fn can_segment(text: &str) -> bool {
        text.chars().all(|ch| {
            segment_mask(ch) != 0 || matches!(ch, '.' | ':' | '/' | '%' | '°' | '+' | ' ')
        })
    }

    pub fn width(&self) -> f32 {
        self.size.x
    }
    pub fn height(&self) -> f32 {
        self.size.y
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: Color32) {
        self.painter.rect_filled(
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)),
            0.0,
            color,
        );
    }

    pub fn fill_round(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color32) {
        self.painter.rect_filled(
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)),
            radius,
            color,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_round(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        thickness: f32,
        color: Color32,
    ) {
        self.painter.rect_stroke(
            Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)),
            radius,
            Stroke::new(thickness, color),
            egui::StrokeKind::Inside,
        );
    }

    pub fn circle(&self, center: (f32, f32), radius: f32, color: Color32) {
        self.painter
            .circle_filled(Pos2::new(center.0, center.1), radius, color);
    }

    pub fn line(&self, a: (f32, f32), b: (f32, f32), thickness: f32, color: Color32) {
        self.painter.line_segment(
            [Pos2::new(a.0, a.1), Pos2::new(b.0, b.1)],
            Stroke::new(thickness, color),
        );
    }

    pub fn text(
        &self,
        family: &FontFamily,
        size: f32,
        position: (f32, f32),
        align: Align,
        color: Color32,
        text: &str,
    ) {
        let anchor = match align {
            Align::Left => Align2::LEFT_TOP,
            Align::Center => Align2::CENTER_TOP,
            Align::Right => Align2::RIGHT_TOP,
        };
        self.painter.text(
            Pos2::new(position.0, position.1),
            anchor,
            text,
            FontId::new(size, family.clone()),
            color,
        );
    }

    /// Text whose capitals are centred on `position.1`, so words line up with
    /// segment digits and the middle of their row regardless of font padding.
    pub fn text_mid(
        &self,
        family: &FontFamily,
        size: f32,
        position: (f32, f32),
        align: Align,
        color: Color32,
        text: &str,
    ) {
        let galley =
            self.painter
                .layout_no_wrap(text.to_owned(), FontId::new(size, family.clone()), color);
        let baseline = galley
            .rows
            .first()
            .and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
            .unwrap_or(size);
        let x = position.0
            - galley.size().x
                * match align {
                    Align::Left => 0.,
                    Align::Center => 0.5,
                    Align::Right => 1.,
                };
        let top = position.1 - baseline + CAP_HEIGHT * size * 0.5;
        self.painter.galley(Pos2::new(x, top), galley, color);
    }

    pub fn text_width(&self, family: &FontFamily, size: f32, text: &str) -> f32 {
        self.painter
            .layout_no_wrap(
                text.to_owned(),
                FontId::new(size, family.clone()),
                Color32::WHITE,
            )
            .size()
            .x
    }
}

/// Titillium Web cap height as a fraction of the em.
const CAP_HEIGHT: f32 = 0.685;

fn segment_mask(ch: char) -> u8 {
    match ch {
        '0' => 0x3f,
        '1' => 0x06,
        '2' => 0x5b,
        '3' => 0x4f,
        '4' => 0x66,
        '5' => 0x6d,
        '6' => 0x7d,
        '7' => 0x07,
        '8' => 0x7f,
        '9' => 0x6f,
        'N' => 0x54,
        'R' => 0x50,
        'C' => 0x39,
        'P' => 0x73,
        '-' => 0x40,
        _ => 0,
    }
}
