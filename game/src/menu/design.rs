//! Shared artwork and type for the race menus.
use super::{Color32, Frontend, Tab, DIM, RED};
use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, Image, ImageSampler, ImageType},
};
use bevy_egui::egui::{self, pos2, vec2, Align2, FontId, Painter, Rect, Shape, Stroke, Ui};

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("bold".into()))
}

pub(super) fn slash(painter: &Painter, rect: Rect, skew: f32, color: Color32) {
    painter.add(Shape::convex_polygon(
        vec![
            rect.left_top() + vec2(skew, 0.),
            rect.right_top(),
            rect.right_bottom() - vec2(skew, 0.),
            rect.left_bottom(),
        ],
        color,
        Stroke::NONE,
    ));
}

pub(super) fn wordmark(ui: &mut Ui, title: &str, small: bool) {
    let h = if small { 18. } else { 24. };
    let (r, _) = ui.allocate_exact_size(vec2(h * 10., h * 1.65), egui::Sense::hover());
    for i in 0..3 {
        let strip = Rect::from_min_size(
            r.min + vec2(h * 0.44 * i as f32, h * 0.32),
            vec2(h * 0.85, h),
        );
        slash(ui.painter(), strip, h * 0.5, RED);
    }
    // The pause title shares the wordmark's footprint so the navigation
    // remains under the pointer even when the title changes.
    italic(
        ui.painter(),
        r.left_center() + vec2(2.25 * h, 0.),
        &title.to_uppercase(),
        h * 1.22,
        7.75 * h,
        Color32::WHITE,
    );
}

// Keep one GPU texture per egui context. The menu is available before scene loading.
fn texture(ctx: &egui::Context, name: &'static str, bytes: &[u8]) -> egui::TextureHandle {
    let id = egui::Id::new(("race-photo", name));
    if let Some(handle) = ctx.data(|data| data.get_temp(id)) {
        return handle;
    }
    let image = Image::from_buffer(
        bytes,
        ImageType::Extension("jpg"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::default(),
    )
    .expect("embedded menu photo")
    .try_into_dynamic()
    .unwrap()
    .to_rgba8();
    let pixels = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        &image,
    );
    let texture = ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

pub(super) fn photo(ui: &Ui, rect: Rect, tint: Color32) {
    let texture = texture(ui.ctx(), "Grid", include_bytes!("../../menu/spa-grid.jpg"));
    let aspect = rect.aspect_ratio() / texture.aspect_ratio();
    let size = vec2(aspect.min(1.), aspect.recip().min(1.));
    let uv = Rect::from_min_size(pos2((1. - size.x) * 0.30, (1. - size.y) * 0.60), size);
    ui.painter().image(texture.id(), rect, uv, tint);
}

pub(super) fn shade(painter: &Painter, rect: Rect, top: u8, bottom: u8) {
    let mut mesh = egui::Mesh::default();
    for (p, alpha) in [
        (rect.left_top(), top),
        (rect.right_top(), top),
        (rect.right_bottom(), bottom),
        (rect.left_bottom(), bottom),
    ] {
        mesh.colored_vertex(p, Color32::from_black_alpha(alpha));
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

pub(super) fn studio(ui: &Ui, menu: &Frontend) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    if menu.tab == Tab::Track {
        photo(ui, rect, Color32::WHITE);
        let mut shadow = egui::Mesh::default();
        for (x, alpha) in [(0., 246), (0.32, 212), (0.75, 18), (1., 6)] {
            let x = rect.left() + rect.width() * x;
            for y in [rect.top(), rect.bottom()] {
                shadow.colored_vertex(pos2(x, y), Color32::from_black_alpha(alpha));
            }
        }
        for i in [0, 2, 4] {
            shadow.add_triangle(i, i + 1, i + 2);
            shadow.add_triangle(i + 1, i + 3, i + 2);
        }
        painter.add(shadow);
        shade(painter, rect, 146, 0);
        shade(painter, rect, 0, 128);
        return;
    }
    let team_page = matches!(menu.tab, Tab::Car | Tab::Setup);
    let mut mesh = egui::Mesh::default();
    let tint = if team_page {
        team_color(menu)
    } else {
        Color32::from_rgb(55, 76, 117)
    };
    // Angle the pool of light behind the showroom, leaving a dark reading edge.
    for (y, intensity) in [(0., 0.12), (0.46, 0.53), (0.72, 0.19), (1., 0.02)] {
        let top = rect.top() + y * rect.height();
        let color = |channel: u8, base: f32| (base + channel as f32 * intensity) as u8;
        mesh.colored_vertex(pos2(rect.left(), top), Color32::from_rgb(8, 13, 22));
        mesh.colored_vertex(
            pos2(rect.right(), top),
            Color32::from_rgb(
                color(tint.r(), 15.),
                color(tint.g(), 22.),
                color(tint.b(), 33.),
            ),
        );
    }
    for i in [0, 2, 4] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    painter.add(mesh);
    let h = rect.height();
    let x = rect.left() + rect.width() * 0.61;
    for (offset, w, a) in [(0., 0.22, 10), (0.245, 0.025, 16), (0.30, 0.44, 8)] {
        let left = x + h * offset;
        slash(
            painter,
            Rect::from_min_size(pos2(left, rect.top()), vec2(h * (w + 0.42), h)),
            h * 0.42,
            Color32::from_white_alpha(a),
        );
    }
    shade(painter, rect, 0, 135);
}

fn team_color(menu: &Frontend) -> Color32 {
    let [r, g, b] = menu
        .teams
        .selection(&menu.draft.team, &menu.draft.driver)
        .ok()
        .and_then(|(team, _)| crate::teams::rgb(&team.colors.primary))
        .unwrap_or([48, 76, 118]);
    Color32::from_rgb(r, g, b)
}

impl Tab {
    pub(super) fn group(self) -> &'static str {
        match self {
            Self::Track | Self::Event => "Race",
            Self::Join | Self::Host | Self::Room => "Lobby",
            Self::Car | Self::Setup | Self::Energy => "Garage",
            Self::Aids | Self::Controls | Self::Camera => "Driving",
            Self::Hud | Self::Audio | Self::Graphics | Self::Effects | Self::Benchmark => {
                "Settings"
            }
        }
    }
}

pub(super) fn navigation(ui: &mut Ui, menu: &mut Frontend, nav: &[Tab]) {
    #[cfg(test)]
    for tab in nav {
        menu.widgets.remove(tab.label());
    }
    let groups: Vec<_> = nav
        .iter()
        .copied()
        .enumerate()
        .filter(|(i, t)| !nav[..*i].iter().any(|a| a.group() == t.group()))
        .map(|(_, t)| t)
        .collect();
    let width = (ui.available_width() / groups.len() as f32).min(142.);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), egui::Sense::hover());
    for (i, tab) in groups.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            row.min + vec2(i as f32 * width, 0.),
            vec2(width, row.height()),
        );
        let selected = tab.group() == menu.tab.group();
        let response = ui.interact(rect, ui.id().with(("section", tab)), egui::Sense::click());
        let p = ui.painter();
        let focus = response.hovered() || response.has_focus();
        if focus {
            p.rect_filled(rect, 2, Color32::from_white_alpha(30));
        }
        let label = p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tab.group().to_uppercase(),
            bold(if width < 108. { 16. } else { 20. }),
            if selected || focus {
                Color32::WHITE
            } else {
                DIM
            },
        );
        if selected {
            p.hline(label.x_range(), rect.bottom() - 1.5, Stroke::new(3., RED));
        }
        #[cfg(test)]
        {
            menu.widgets.insert(tab.group(), rect);
            menu.widgets.insert(tab.label(), rect);
        }
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            menu.tab = tab;
        }
    }
}

pub(super) fn pages(ui: &mut Ui, menu: &mut Frontend, nav: &[Tab]) {
    let group = menu.tab.group();
    let pages: Vec<_> = nav.iter().copied().filter(|t| t.group() == group).collect();
    if pages.len() < 2 || menu.tab == Tab::Track {
        return;
    }
    let compact = ui.available_width() < 810.;
    let (row, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if compact { 36. } else { 46. }),
        egui::Sense::hover(),
    );
    let width = (row.width() / pages.len() as f32).min(180.);
    for (i, tab) in pages.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            row.min + vec2(i as f32 * width, 0.),
            vec2(width - 4., row.height()),
        );
        let response = ui.interact(rect, ui.id().with(("page", tab)), egui::Sense::click());
        let p = ui.painter();
        let name = match tab {
            Tab::Track => "Overview",
            Tab::Event => "Starting grid",
            Tab::Energy => "Power unit",
            Tab::Effects if compact => "Effects",
            _ => tab.label(),
        };
        let selected = tab == menu.tab;
        let focus = response.hovered() || response.has_focus();
        p.rect_filled(
            rect,
            2,
            if selected {
                Color32::from_rgb(225, 231, 241)
            } else if focus {
                super::HOUSING_EDGE
            } else {
                super::HOUSING
            },
        );
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            name,
            bold(if compact { 15. } else { 18. }),
            if selected {
                super::WELL
            } else {
                Color32::WHITE
            },
        );
        #[cfg(test)]
        menu.widgets.insert(tab.label(), rect);
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            menu.tab = tab;
        }
    }
}

pub(super) fn record(ui: &mut Ui, progress: &crate::race_loop::Progress, best: Option<String>) {
    if progress.finishes == 0 && best.is_none() {
        return;
    }
    for (label, value) in [
        ("FINISHES", progress.finishes.to_string()),
        ("WINS", progress.wins.to_string()),
        ("BEST LAP", best.unwrap_or_default()),
    ] {
        if value.is_empty() || (progress.finishes == 0 && label != "BEST LAP") {
            continue;
        }
        let (r, _) = ui.allocate_exact_size(vec2(105., 44.), egui::Sense::hover());
        let p = ui.painter();
        p.text(
            r.left_center() - vec2(0., 11.),
            Align2::LEFT_CENTER,
            label,
            bold(13.),
            super::LABEL,
        );
        p.text(
            r.left_center() + vec2(0., 10.),
            Align2::LEFT_CENTER,
            value,
            bold(19.),
            Color32::WHITE,
        );
    }
}
fn italic(p: &Painter, origin: egui::Pos2, name: &str, size: f32, width: f32, color: Color32) {
    let width_at_size = p.layout_no_wrap(name.into(), bold(size), color).size().x;
    let mut job = egui::text::LayoutJob::default();
    job.append(
        name,
        0.,
        egui::TextFormat {
            font_id: bold(size * (width / (width_at_size + 5.)).min(1.)),
            color,
            italics: true,
            ..Default::default()
        },
    );
    let galley = p.layout_job(job);
    p.galley(origin - vec2(0., galley.size().y * 0.5), galley, color);
}

pub(super) fn home(ui: &mut Ui, menu: &mut Frontend) {
    let draft = &menu.draft;
    let Some(track) = menu.catalog.circuits.iter().find(|t| t.id == draft.track) else {
        ui.colored_label(
            Color32::LIGHT_RED,
            "No converted circuit found. Check the asset directory.",
        );
        return;
    };
    if let Some(reason) = &track.unavailable {
        ui.colored_label(Color32::LIGHT_RED, reason);
    }
    let size = ui.available_size();
    let scale = (size.x / 1200.).min(size.y / 505.).clamp(0.71, 1.38);
    let w = (530. * scale).min(size.x);
    let (r, _) =
        ui.allocate_exact_size(vec2(size.x, size.y.max(330. * scale)), egui::Sense::hover());
    let p = ui.painter_at(r);
    let origin = r.left_center() - vec2(0., 158. * scale);
    let white = Color32::WHITE;
    if track.id == "spa" {
        for (i, c) in [Color32::BLACK, Color32::from_rgb(255, 211, 12), RED]
            .into_iter()
            .enumerate()
        {
            p.rect_filled(
                Rect::from_min_size(
                    origin + vec2(11. * i as f32, 0.) * scale,
                    vec2(11., 21.) * scale,
                ),
                0,
                c,
            );
        }
        p.text(
            origin + vec2(46., 10.) * scale,
            Align2::LEFT_CENTER,
            "BELGIAN GRAND PRIX",
            bold(19. * scale),
            white,
        );
    }
    italic(
        &p,
        origin + vec2(-4., 65.) * scale,
        &track.name.to_uppercase(),
        68. * scale,
        w * 1.08,
        white,
    );
    let stats = Rect::from_min_size(origin + vec2(0., 127.) * scale, vec2(w, 71. * scale));
    let grid = if draft.opponents == 0 {
        "Solo".into()
    } else {
        format!("P{} of {}", draft.grid_slot, draft.opponents + 1)
    };
    for (fraction, key, value) in [
        (0., "LAPS", draft.laps.to_string()),
        (0.14, "GRID", grid),
        (0.40, "WEATHER", draft.weather.label().into()),
        (
            0.69,
            "POWER UNIT",
            if draft.engine_only {
                "Engine only"
            } else {
                "Hybrid"
            }
            .into(),
        ),
    ] {
        let at = stats.left_center() + vec2(fraction * w, 0.);
        p.text(
            at - vec2(0., 16. * scale),
            Align2::LEFT_CENTER,
            key,
            bold(14. * scale.max(0.9)),
            super::LABEL,
        );
        p.text(
            at + vec2(0., 9. * scale),
            Align2::LEFT_CENTER,
            value,
            bold(23. * scale),
            white,
        );
    }
    if let Ok((team, driver)) = menu.teams.selection(&draft.team, &draft.driver) {
        let at = origin + vec2(0., 224.) * scale;
        let label = p.text(
            at,
            Align2::LEFT_CENTER,
            format!("#{}   {}", driver.number, driver.name),
            bold(23. * scale),
            white,
        );
        p.text(
            label.right_center() + vec2(18., 0.) * scale,
            Align2::LEFT_CENTER,
            &team.short,
            bold(19. * scale),
            DIM,
        );
    }
    for (i, (tab, name)) in [(Tab::Event, "Edit race"), (Tab::Car, "Choose driver")]
        .into_iter()
        .enumerate()
    {
        let button = Rect::from_min_size(
            origin + vec2(i as f32 * 190., 273.) * scale,
            vec2(175., 46.) * scale,
        );
        let response = ui.interact(button, ui.id().with(tab), egui::Sense::click());
        let focus = response.hovered() || response.has_focus();
        p.rect_filled(
            button,
            2,
            if focus {
                white
            } else {
                Color32::from_white_alpha(27)
            },
        );
        p.rect_stroke(
            button,
            2,
            Stroke::new(1., Color32::from_white_alpha(100)),
            egui::StrokeKind::Inside,
        );
        p.text(
            button.center(),
            Align2::CENTER_CENTER,
            name,
            bold(18. * scale.max(0.88)),
            if focus { super::WELL } else { white },
        );
        #[cfg(test)]
        menu.widgets.insert(tab.label(), button);
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            menu.tab = tab;
        }
    }
}
pub(super) fn chevron(p: &Painter, c: egui::Pos2, dir: f32, ink: Color32) {
    p.add(Shape::line(
        vec![
            c + vec2(-dir * 3., -6.),
            c + vec2(dir * 3., 0.),
            c + vec2(-dir * 3., 6.),
        ],
        Stroke::new(2., ink),
    ));
}

pub(super) fn camera_photo(ui: &mut Ui, mode: super::Mode) -> egui::Response {
    let bytes: &[u8] = match mode {
        super::Mode::Cockpit => include_bytes!("../../menu/cockpit.jpg"),
        super::Mode::Tv => include_bytes!("../../menu/tv.jpg"),
        super::Mode::Chase => include_bytes!("../../menu/chase.jpg"),
    };
    let image = texture(ui.ctx(), mode.label(), bytes);
    let width = ui.available_width();
    ui.add(
        egui::Image::new((image.id(), vec2(width, width / image.aspect_ratio())))
            .sense(egui::Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn row_height(ui: &Ui, base: f32) -> f32 {
    let size = ui.ctx().content_rect().size();
    let extra = ((size.y - 760.) / 320.)
        .min((size.x - 1050.) / 420.)
        .clamp(0., 1.);
    base + 16. * extra
}

pub(super) fn switch(ui: &mut Ui, name: &str, enabled: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(
        vec2(ui.available_width(), row_height(ui, 44.)),
        egui::Sense::click(),
    );
    if response.clicked() {
        *enabled = !*enabled;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *enabled, name)
    });
    let p = ui.painter_at(rect);
    p.rect_filled(
        rect,
        0,
        if response.hovered() || response.has_focus() {
            super::HOUSING_EDGE
        } else {
            super::BACKDROP
        },
    );
    p.text(
        rect.left_center() + vec2(15., 0.),
        Align2::LEFT_CENTER,
        name,
        bold(17.),
        Color32::WHITE,
    );
    let rail = Rect::from_center_size(rect.right_center() - vec2(41., 0.), vec2(60., 26.));
    p.rect_filled(rail, 1, if *enabled { RED } else { super::HOUSING_EDGE });
    let offset = if *enabled { 21. } else { -21. };
    p.rect_filled(
        Rect::from_center_size(rail.center() + vec2(offset, 0.), vec2(12., 20.)),
        0,
        Color32::WHITE,
    );
    p.text(
        rail.center() - vec2(offset * 0.35, 0.),
        Align2::CENTER_CENTER,
        if *enabled { "ON" } else { "OFF" },
        bold(14.),
        Color32::WHITE,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(super) fn power_bar(ui: &mut Ui, power: [f32; 2]) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0, super::HOUSING_EDGE);
    let mut left = rect.left();
    for (kw, color) in power
        .into_iter()
        .zip([RED, Color32::from_rgb(49, 210, 217)])
    {
        let end = left + rect.width() * kw / 740.;
        ui.painter()
            .rect_filled(Rect::from_x_y_ranges(left..=end, rect.y_range()), 0, color);
        left = end;
    }
}

pub(super) fn tyre(
    ui: &mut Ui,
    name: &str,
    hint: &str,
    color: Color32,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width();
    let height = (width * 0.48).clamp(146., 210.);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            name,
        )
    });
    let p = ui.painter_at(rect);
    p.rect_filled(
        rect,
        0,
        if selected || response.hovered() || response.has_focus() {
            super::HOUSING_EDGE
        } else {
            super::BACKDROP
        },
    );
    let r = (height * 0.5 - 36.).min(width * 0.38);
    let c = rect.center() - vec2(0., 26.);
    p.circle_filled(c, r, Color32::from_rgb(4, 6, 10));
    p.circle_stroke(c, r * 0.88, Stroke::new(r * 0.075, color));
    p.circle_stroke(c, r * 0.64, Stroke::new(2., super::WELL_RIM));
    p.circle_filled(c, r * 0.58, super::HOUSING);
    p.text(
        c,
        Align2::CENTER_CENTER,
        name[..1].to_uppercase(),
        bold(r * 0.82),
        color,
    );
    p.text(
        rect.center_bottom() - vec2(0., 43.),
        Align2::CENTER_CENTER,
        name.to_uppercase(),
        bold(19.),
        Color32::WHITE,
    );
    p.text(
        rect.center_bottom() - vec2(0., 21.),
        Align2::CENTER_CENTER,
        hint,
        bold(15.),
        DIM,
    );
    if selected {
        p.hline(rect.x_range(), rect.bottom() - 2., Stroke::new(4., color));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
