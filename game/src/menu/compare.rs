//! The settings list and full-window inspector share one set of choices.
use super::*;
use crate::graphics::{AntiAlias, Level, Quality, ShadowFilter, TextureDetail, ToneMap, Video};

pub(super) struct Comparison {
    pub(super) original: (Quality, Video),
}
impl Comparison {
    pub(super) fn begin(menu: &Frontend) -> Self {
        Self {
            original: (menu.graphics, selected_video(menu)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Group {
    #[default]
    Image,
    Shadows,
    Track,
    Lens,
    Colour,
}
impl Group {
    const GRAPHICS: [Self; 3] = [Self::Image, Self::Shadows, Self::Track];
    const EFFECTS: [Self; 2] = [Self::Lens, Self::Colour];
    fn name(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Shadows => "Shadows",
            Self::Track => "Track",
            Self::Lens => "Lens",
            Self::Colour => "Colour",
        }
    }
}

// A choice changes just its own field, including when the rest is custom.
struct Row {
    group: Group,
    title: &'static str,
    field: &'static str,
    choices: fn(Video) -> Vec<(&'static str, Video)>,
}
macro_rules! row {
    ($group:ident,$title:literal,$field:ident,$options:expr) => {
        Row {
            group: Group::$group,
            title: $title,
            field: stringify!($field),
            choices: |v| {
                ($options)
                    .into_iter()
                    .map(|(name, value)| (name, Video { $field: value, ..v }))
                    .collect()
            },
        }
    };
}
const SWITCH: [(&str, bool); 2] = [("Off", false), ("On", true)];
const DETAIL: [(&str, Level); 3] = [
    ("Low", Level::Low),
    ("Medium", Level::Medium),
    ("High", Level::High),
];
fn strengths(values: [f32; 4]) -> impl Iterator<Item = (&'static str, f32)> {
    ["Off", "Low", "Medium", "High"].into_iter().zip(values)
}
const ROWS: &[Row] = &[
    Row {
        group: Group::Image,
        title: "Preset",
        field: "preset",
        choices: |_| Quality::ALL.map(|q| (q.label(), q.video())).to_vec(),
    },
    row!(
        Image,
        "Anti-aliasing",
        anti_alias,
        AntiAlias::ALL.map(|a| (a.label(), a))
    ),
    row!(
        Image,
        "Sharpening",
        sharpening,
        strengths([0., 0.1, 0.18, 0.4])
    ),
    row!(
        Image,
        "Textures",
        texture,
        TextureDetail::ALL.map(|t| (t.label(), t))
    ),
    row!(Image, "Opponent detail", ai_detail, DETAIL),
    row!(Image, "Sky lighting", sky, DETAIL),
    row!(Image, "Reflections", cinematic_lighting, SWITCH),
    row!(
        Shadows,
        "Resolution",
        shadow_resolution,
        [
            ("512", 512),
            ("1024", 1024),
            ("2048", 2048),
            ("4096", 4096),
            ("8192", 8192)
        ]
    ),
    row!(
        Shadows,
        "Distance",
        shadow_distance,
        [
            ("30 m", 30.),
            ("120 m", 120.),
            ("240 m", 240.),
            ("320 m", 320.),
            ("480 m", 480.),
            ("600 m", 600.)
        ]
    ),
    row!(
        Shadows,
        "Cascades",
        shadow_cascades,
        [("1", 1), ("2", 2), ("3", 3), ("4", 4)]
    ),
    row!(
        Shadows,
        "Filtering",
        shadow_filter,
        ShadowFilter::ALL.map(|s| (s.label(), s))
    ),
    row!(Shadows, "Contact shadows", contact_shadows, SWITCH),
    row!(
        Shadows,
        "Ambient occlusion",
        ambient_occlusion,
        Level::ALL.map(|l| (l.label(), l))
    ),
    row!(Track, "Asphalt detail", surface_detail, SWITCH),
    row!(Track, "Haze", haze, strengths([0., 0.05, 0.105, 0.24])),
    row!(
        Track,
        "Smoke & sparks",
        effects,
        Level::ALL.map(|l| (l.label(), l))
    ),
    row!(Track, "Cockpit mirrors", mirrors, SWITCH),
    row!(Track, "Camera motion", camera_motion, SWITCH),
    row!(
        Lens,
        "Motion blur",
        motion_blur,
        strengths([0., 0.17, 0.24, 0.45])
    ),
    row!(Lens, "Glow", bloom, strengths([0., 0.04, 0.1, 0.22])),
    row!(
        Lens,
        "Vignette",
        vignette,
        strengths([0., 0.12, 0.25, 0.45])
    ),
    row!(
        Lens,
        "Colour fringing",
        chromatic_aberration,
        strengths([0., 0.04, 0.1, 0.25])
    ),
    row!(Lens, "Depth of field", depth_of_field, SWITCH),
    row!(Lens, "Bokeh", bokeh, SWITCH),
    row!(
        Lens,
        "Focus distance",
        focus_distance,
        [
            ("1 m", 1.),
            ("5 m", 5.),
            ("15 m", 15.),
            ("30 m", 30.),
            ("80 m", 80.),
            ("200 m", 200.),
            ("500 m", 500.)
        ]
    ),
    row!(
        Colour,
        "Tone mapping",
        tonemapping,
        ToneMap::ALL.map(|t| (t.label(), t))
    ),
    row!(
        Colour,
        "Exposure",
        exposure,
        [
            ("-3 EV", -3.),
            ("-2 EV", -2.),
            ("-1 EV", -1.),
            ("0 EV", 0.),
            ("+1 EV", 1.),
            ("+2 EV", 2.),
            ("+3 EV", 3.)
        ]
    ),
    row!(
        Colour,
        "Saturation",
        saturation,
        [
            ("Mono", 0.),
            ("Muted", 0.75),
            ("Natural", 1.),
            ("Rich", 1.035),
            ("Vivid", 1.25),
            ("Max", 2.)
        ]
    ),
    row!(
        Colour,
        "Contrast",
        contrast,
        [
            ("Soft", 0.5),
            ("Natural", 1.),
            ("Rich", 1.018),
            ("Deep", 1.2),
            ("Max", 1.5)
        ]
    ),
    row!(
        Colour,
        "Temperature",
        temperature,
        [
            ("Cold", -1.),
            ("Cool", -0.4),
            ("Neutral", 0.),
            ("Warm", 0.4),
            ("Hot", 1.)
        ]
    ),
];

impl Row {
    fn disabled(&self, v: Video) -> Option<&'static str> {
        match self.field {
            "contact_shadows" | "ambient_occlusion" if v.anti_alias == AntiAlias::Msaa4 => {
                Some("Off with MSAA")
            }
            "bokeh" | "focus_distance" if !v.depth_of_field => Some("Depth of field off"),
            _ => None,
        }
    }
    fn label(&self, v: Video) -> &'static str {
        if let Some(reason) = self.disabled(v) {
            return reason;
        }
        if self.field == "shadow_filter"
            && v.shadow_filter == ShadowFilter::Temporal
            && v.anti_alias != AntiAlias::Taa
        {
            return "Soft";
        }
        (self.choices)(v)
            .into_iter()
            .find(|(_, value)| *value == v)
            .map_or("Custom", |(name, _)| name)
    }
}

pub(super) struct Preview {
    pub(super) ids: Option<[egui::TextureId; 2]>,
    pub(super) live: usize,
    pub(super) aspect: f32,
    pub(super) frozen_aspect: f32,
    pub(super) live_aspect: f32,
    pub(super) baseline: Option<Video>,
    row: usize,
    previous_quality: Quality,
    pending: Option<(Video, std::time::Instant)>,
    pub(super) settling: u8,
    dragging_split: bool,
    pub(super) split: f32,
    zoom: f32,
    center: egui::Pos2,
}
impl Default for Preview {
    fn default() -> Self {
        Self {
            ids: None,
            live: 0,
            aspect: 16. / 9.,
            frozen_aspect: 16. / 9.,
            live_aspect: 16. / 9.,
            baseline: None,
            row: 1,
            previous_quality: Quality::default(),
            pending: None,
            settling: 0,
            dragging_split: false,
            split: 0.5,
            zoom: 1.,
            center: egui::pos2(0.5, 0.5),
        }
    }
}
impl Preview {
    pub(super) fn can_compare(&self) -> bool {
        self.baseline.is_some() && self.pending.is_none() && self.settling == 0
    }

    fn select(&mut self, index: usize) {
        if self.row != index {
            self.row = index;
            // Keep the last complete frame when a second row is adjusted
            // before the first change has rendered.
            if self.pending.is_none() && self.settling == 0 {
                self.baseline = None;
            }
            self.split = 0.5;
        }
    }
    fn change(&mut self, index: usize, old: Video, new: Video) {
        self.select(index);
        if new == old {
            return;
        }
        if self.baseline.is_none() && self.ids.is_some() {
            self.live = 1 - self.live;
            self.baseline = Some(old);
            self.split = 0.5;
        }
        if self.baseline == Some(new) {
            self.baseline = None;
        }
    }
}

fn selected_video(menu: &Frontend) -> Video {
    menu.preview.pending.map_or(menu.video, |(v, _)| v)
}

impl Preview {
    pub(super) fn cancel(&mut self) {
        self.baseline = None;
        self.pending = None;
        self.settling = 0;
    }
}

// Coalesce fast clicks before touching texture assets and GPU pipelines.
// Leaving the inspector or launching a race commits the final choice immediately.
pub(super) fn flush(menu: &mut Frontend, force: bool) {
    if let Some((video, at)) = menu.preview.pending {
        if force || at.elapsed() >= std::time::Duration::from_millis(250) {
            menu.preview.pending = None;
            if menu.video != video {
                apply(menu, video);
                menu.preview.settling = 4;
            }
        }
    }
}

fn apply(menu: &mut Frontend, video: Video) {
    menu.video = video;
    if let Some(p) = video.preset() {
        menu.graphics = p;
    }
}

fn choices(ui: &mut egui::Ui, menu: &mut Frontend, index: usize) {
    let row = &ROWS[index];
    let video = selected_video(menu);
    let disabled = row.disabled(video);
    ui.add_enabled_ui(disabled.is_none(), |ui| {
        let combo = egui::ComboBox::from_id_salt(("video", index))
            .width(ui.available_width().min(232.))
            .selected_text(row.label(video))
            .show_ui(ui, |ui| values(ui, menu, index));
        if combo.response.clicked() {
            menu.preview.select(index);
        }
    });
}

fn values(ui: &mut egui::Ui, menu: &mut Frontend, index: usize) {
    let row = &ROWS[index];
    let video = selected_video(menu);
    let current = row.label(video);
    for (name, value) in (row.choices)(video) {
        let unavailable = row.field == "shadow_filter"
            && value.shadow_filter == ShadowFilter::Temporal
            && video.anti_alias != AntiAlias::Taa;
        let selected = current == name;
        let button =
            egui::Button::selectable(selected, if unavailable { "Temporal (TAA)" } else { name });
        if ui.add_enabled(!unavailable, button).clicked() {
            choose(menu, index, value);
        }
    }
}

fn zoom(ui: &mut egui::Ui, p: &mut Preview) {
    for (n, text) in [(1., "1×"), (2., "2×"), (4., "4×")] {
        if ui.selectable_value(&mut p.zoom, n, text).clicked() && n == 1. {
            p.center = egui::pos2(0.5, 0.5);
        }
    }
}

fn scene(ui: &mut egui::Ui, rect: egui::Rect, menu: &mut Frontend) {
    let video = selected_video(menu);
    let p = &mut menu.preview;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0, WELL);
    let Some(ids) = p.ids else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Waiting for track",
            egui::FontId::proportional(16.),
            DIM,
        );
        return;
    };
    let drag = ui.interact(rect, ui.id().with("scene"), egui::Sense::click_and_drag());
    let busy = p.pending.is_some() || p.settling > 0;
    let compare = p.can_compare();
    #[cfg(test)]
    menu.widgets.insert("comparison", rect);
    let handle_x = rect.left() + rect.width() * p.split;
    let near = |at: egui::Pos2| (at.x - handle_x).abs() < 22.;
    if drag.drag_started() || drag.clicked() {
        p.dragging_split =
            compare && (p.zoom == 1. || ui.input(|i| i.pointer.press_origin()).is_some_and(near));
    }
    if compare && p.dragging_split {
        if let Some(pos) = drag.interact_pointer_pos() {
            p.split = ((pos.x - rect.left()) / rect.width()).clamp(0., 1.);
        }
    } else if p.zoom > 1. {
        p.center -= drag.drag_delta() / rect.size() / p.zoom;
    }
    if !drag.dragged() {
        p.dragging_split = false;
    }
    if compare && (p.dragging_split || drag.hover_pos().is_some_and(near) || p.zoom == 1.) {
        drag.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    } else if p.zoom > 1. {
        drag.on_hover_cursor(egui::CursorIcon::Grab);
    }
    let half = 0.5 / p.zoom;
    p.center = p
        .center
        .clamp(egui::pos2(half, half), egui::pos2(1. - half, 1. - half));
    let uv = egui::Rect::from_center_size(p.center, egui::Vec2::splat(2. * half));
    // The camera keeps a vertical FOV. Crop the wider view around its
    // optical centre so the split shows the same rays after a resize.
    let crop = |aspect: f32| {
        let x = |u: f32| 0.5 + (u - 0.5) * p.aspect / aspect;
        egui::Rect::from_min_max(
            egui::pos2(x(uv.min.x), uv.min.y),
            egui::pos2(x(uv.max.x), uv.max.y),
        )
    };
    if busy && p.baseline.is_some() {
        painter.image(ids[1 - p.live], rect, crop(p.frozen_aspect), Color32::WHITE);
    } else {
        painter.image(ids[p.live], rect, crop(p.live_aspect), Color32::WHITE);
    }
    let row = &ROWS[p.row];
    let badge = |anchor, align, text: &str| {
        let galley =
            painter.layout_no_wrap(text.into(), egui::FontId::proportional(15.), Color32::WHITE);
        let label = egui::Align2::anchor_size(align, anchor, galley.size() + egui::vec2(20., 10.));
        painter.rect_filled(label, 2, Color32::from_black_alpha(218));
        painter.galley(label.min + egui::vec2(10., 5.), galley, Color32::WHITE);
    };
    if busy {
        badge(
            rect.right_top() + egui::vec2(-9., 9.),
            egui::Align2::RIGHT_TOP,
            "Updating preview",
        );
    } else if let Some(old) = p.baseline {
        let x = rect.left() + rect.width() * p.split;
        let mut left = rect;
        left.max.x = x;
        painter.with_clip_rect(left).image(
            ids[1 - p.live],
            rect,
            crop(p.frozen_aspect),
            Color32::WHITE,
        );
        painter.vline(x, rect.y_range(), egui::Stroke::new(2., Color32::WHITE));
        let inset = 21_f32.min(rect.width() * 0.5);
        let handle = egui::pos2(
            x.clamp(rect.left() + inset, rect.right() - inset),
            rect.center().y,
        );
        painter.circle_filled(handle, 19., Color32::from_black_alpha(220));
        for dir in [-1., 1.] {
            design::chevron(
                &painter,
                handle + egui::vec2(dir * 7., 0.),
                dir,
                Color32::WHITE,
            );
        }
        badge(
            rect.left_top() + egui::vec2(9., 9.),
            egui::Align2::LEFT_TOP,
            &format!("Before   {}", row.label(old)),
        );
        badge(
            rect.right_top() + egui::vec2(-9., 9.),
            egui::Align2::RIGHT_TOP,
            &format!("After   {}", row.label(video)),
        );
    }
}

// The entire row is usable: select its label for comparison or step either way.
fn stepper(ui: &mut egui::Ui, menu: &mut Frontend, index: usize, height: f32) {
    let row = &ROWS[index];
    let video = selected_video(menu);
    let active = menu.preview.row == index;
    let disabled = row.disabled(video);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let color = if disabled.is_some() {
        LABEL
    } else {
        Color32::WHITE
    };
    let hover = ui.rect_contains_pointer(rect) && disabled.is_none();
    p.rect_filled(
        rect,
        1,
        if hover {
            Color32::from_rgb(55, 76, 104)
        } else if active {
            HOUSING_EDGE
        } else {
            BACKDROP
        },
    );
    let value_w = (width * 0.47).clamp(130., 172.);
    let mut label = rect;
    label.max.x -= value_w;
    let font = design::bold(if width < 335. { 14. } else { 16. });
    p.text(
        label.left_center() + egui::vec2(10., 0.),
        egui::Align2::LEFT_CENTER,
        row.title,
        font.clone(),
        if active { color } else { DIM },
    );
    if ui
        .interact(
            label,
            ui.id().with(("preview", index)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        menu.preview.select(index);
    }
    let centre = rect.right_center() - egui::vec2(value_w * 0.5, 0.);
    if let Some(reason) = disabled {
        p.text(
            centre,
            egui::Align2::CENTER_CENTER,
            reason,
            design::bold(13.),
            LABEL,
        );
        return;
    }
    let current = row.label(video);
    p.text(centre, egui::Align2::CENTER_CENTER, current, font, color);
    for dir in [-1, 1] {
        let arrow = centre + egui::vec2(dir as f32 * (value_w * 0.5 - 15.), 0.);
        let area = egui::Rect::from_center_size(arrow, egui::vec2(30., height));
        let response = ui.interact(
            area,
            ui.id().with(("step", index, dir)),
            egui::Sense::click(),
        );
        #[cfg(test)]
        if row.field == "exposure" && dir > 0 {
            menu.widgets.insert("exposure-next", area);
        }
        if response.hovered() || response.has_focus() {
            p.rect_filled(area, 0, RED);
        }
        design::chevron(&p, arrow, dir as f32, Color32::WHITE);
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            let mut choices = (row.choices)(video);
            choices.retain(|(_, value)| {
                row.field != "shadow_filter"
                    || value.shadow_filter != ShadowFilter::Temporal
                    || video.anti_alias == AntiAlias::Taa
            });
            let count = choices.len() as i32;
            let next = choices
                .iter()
                .position(|(n, _)| *n == current)
                .map_or(if dir > 0 { 0 } else { count - 1 }, |i| {
                    (i as i32 + dir).rem_euclid(count)
                });
            choose(menu, index, choices[next as usize].1);
        }
    }
}

fn choose(menu: &mut Frontend, index: usize, value: Video) {
    if menu.preview.baseline.is_none() || (index != menu.preview.row && menu.preview.can_compare())
    {
        menu.preview.previous_quality = menu.graphics;
    }
    let previous = selected_video(menu);
    if value == previous {
        return;
    }
    // Mip selection belongs to the next race. A wipe between two identical
    // images here would promise a comparison the current scene cannot show.
    if ROWS[index].field == "texture" {
        menu.preview.select(index);
        menu.preview.baseline = None;
    } else {
        menu.preview.change(index, menu.video, value);
    }
    menu.preview.pending = (value != menu.video).then(|| (value, std::time::Instant::now()));
}

fn inspector(ui: &mut egui::Ui, menu: &mut Frontend, enabled: bool) {
    let width = ui
        .available_width()
        .min((ui.available_height() - 92.).max(180.) * menu.preview.aspect);
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(width, width / menu.preview.aspect),
        egui::Sense::hover(),
    );
    scene(ui, rect, menu);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        zoom(ui, &mut menu.preview);
        if ui
            .add_enabled(
                enabled && menu.preview.ids.is_some(),
                egui::Button::new("Full screen"),
            )
            .clicked()
        {
            menu.compare = Some(Comparison::begin(menu));
        }
        let old = menu.preview.baseline;
        if ui
            .add_enabled(old.is_some(), egui::Button::new("Undo"))
            .clicked()
        {
            if let Some(old) = old {
                menu.graphics = menu.preview.previous_quality;
                apply(menu, old);
                menu.preview.cancel();
            }
        }
    });
    ui.label(if ROWS[menu.preview.row].field == "texture" {
        "Texture detail takes effect at race start."
    } else if menu.preview.baseline.is_some() {
        "Drag the divider to compare."
    } else {
        "Change a setting to compare."
    });
}

fn settings(ui: &mut egui::Ui, menu: &mut Frontend, groups: &[Group], height: f32) {
    for group in groups {
        section(ui, group.name());
        for (i, _) in ROWS
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, r)| r.group == *group)
        {
            stepper(ui, menu, i, height);
        }
    }
}

pub(super) fn panel(
    ui: &mut egui::Ui,
    menu: &mut Frontend,
    session: &mut Session,
    multiplayer: bool,
) {
    let effects = menu.tab == Tab::Effects;
    let groups: &[Group] = if effects {
        &Group::EFFECTS
    } else {
        &Group::GRAPHICS
    };
    if !groups.contains(&ROWS[menu.preview.row].group) {
        menu.preview
            .select(ROWS.iter().position(|r| r.group == groups[0]).unwrap());
    }
    ui.spacing_mut().item_spacing = egui::vec2(12., 3.);
    ui.spacing_mut().button_padding = egui::vec2(10., 5.);
    let width = ui.available_width();
    // Lens and colour have twelve rows plus a reset action.
    let h = if effects {
        ((ui.available_height() - 144.) / 12.).clamp(25., 44.)
    } else {
        ((ui.available_height() - 151.) / 11.).clamp(27., 44.)
    };
    if !effects {
        ui.horizontal_wrapped(|ui| {
            section(ui, "Quality");
            values(ui, menu, 0);
            if selected_video(menu).preset().is_none() && ui.available_width() > 85. {
                ui.colored_label(DIM, "Custom");
            }
        });
        ui.add_space(7.);
    }
    let list_width = if width >= 1040. {
        (width * 0.56).max(626.)
    } else {
        width
    };
    let mut controls = |ui: &mut egui::Ui, menu: &mut Frontend| {
        if effects {
            settings(ui, menu, groups, h);
            if ui.button("Reset image effects").clicked() {
                let mut value = selected_video(menu);
                reset_image_effects(&mut value);
                choose(menu, menu.preview.row, value);
            }
        } else {
            let count = if ui.available_width() >= 595. { 2 } else { 1 };
            ui.columns(count, |cols| {
                settings(&mut cols[0], menu, &[Group::Image, Group::Track], h);
                let other = &mut cols[count - 1];
                settings(other, menu, &[Group::Shadows], h);
                section(other, "Display");
                design::switch(other, "VSync", &mut menu.vsync);
                design::switch(other, "Show FPS", &mut session.show_performance)
                    .on_hover_text("F3");
            });
        }
    };

    let available_height = ui.available_height();
    if width >= 1040. {
        let list_width = if effects { width * 0.37 } else { list_width };
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(list_width, available_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| controls(ui, menu),
            );
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), available_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| inspector(ui, menu, !multiplayer),
            );
        });
    } else {
        controls(ui, menu);
        ui.add_space(10.);
        inspector(ui, menu, !multiplayer);
    }
}

pub(super) fn show(ui: &mut egui::Ui, menu: &mut Frontend) {
    egui::Panel::bottom("compare-actions")
        .frame(egui::Frame::new().fill(BACKDROP).inner_margin(10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                ui.spacing_mut().button_padding = egui::vec2(9., 6.);
                egui::ComboBox::from_id_salt("setting")
                    .width(194.)
                    .selected_text(ROWS[menu.preview.row].title)
                    .show_ui(ui, |ui| {
                        for (index, row) in ROWS.iter().enumerate() {
                            if ui
                                .selectable_label(index == menu.preview.row, row.title)
                                .clicked()
                            {
                                menu.preview.select(index);
                                menu.tab = if Group::EFFECTS.contains(&row.group) {
                                    Tab::Effects
                                } else {
                                    Tab::Graphics
                                };
                            }
                        }
                    });
                ui.allocate_ui(egui::vec2(190., 32.), |ui| {
                    choices(ui, menu, menu.preview.row)
                });
                zoom(ui, &mut menu.preview);
                if ui.button("Cancel").clicked() {
                    menu.cancel_compare();
                }
                if ui.add(egui::Button::new("Keep").fill(RED)).clicked() {
                    menu.compare = None;
                }
            });
        });
    let rect = ui.available_rect_before_wrap();
    let w = rect.width().min(rect.height() * menu.preview.aspect);
    ui.painter().rect_filled(rect, 0, Color32::BLACK);
    scene(
        ui,
        egui::Rect::from_center_size(rect.center(), egui::vec2(w, w / menu.preview.aspect)),
        menu,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_changes_commit_only_the_last_choice() {
        let mut menu = Frontend::new(&Options::parse(std::iter::empty()).unwrap());
        menu.video = Quality::High.video();
        menu.preview.ids = Some([egui::TextureId::User(1), egui::TextureId::User(2)]);
        choose(&mut menu, 0, Quality::Low.video());
        choose(&mut menu, 0, Quality::Medium.video());
        assert_eq!(menu.video, Quality::High.video());
        assert_eq!(selected_video(&menu), Quality::Medium.video());
        flush(&mut menu, true);
        assert_eq!(menu.video, Quality::Medium.video());
        assert_eq!(menu.preview.baseline, Some(Quality::High.video()));
    }

    #[test]
    fn quick_changes_across_rows_keep_the_last_complete_frame() {
        let mut menu = Frontend::new(&Options::parse(std::iter::empty()).unwrap());
        menu.video = Quality::High.video();
        let original = menu.video;
        menu.preview.ids = Some([egui::TextureId::User(1), egui::TextureId::User(2)]);
        choose(
            &mut menu,
            1,
            Video {
                anti_alias: AntiAlias::Fxaa,
                ..original
            },
        );
        let staged = selected_video(&menu);
        choose(
            &mut menu,
            2,
            Video {
                sharpening: 0.4,
                ..staged
            },
        );
        assert_eq!(menu.preview.live, 1);
        assert_eq!(menu.preview.baseline, Some(original));
        assert_eq!(menu.video, original);
    }

    #[test]
    fn each_choice_round_trips_and_only_the_preset_changes_multiple_fields() {
        let video = Video {
            depth_of_field: true,
            ..Quality::High.video()
        };
        let source = serde_json::to_value(video).unwrap();
        assert_eq!(ROWS.len(), source.as_object().unwrap().len() + 1);
        let mut fields = std::collections::HashSet::new();
        for row in &ROWS[1..] {
            let mut field = None;
            for (label, choice) in (row.choices)(video) {
                assert_eq!(row.label(choice), label, "{}", row.title);
                let mut sanitized = choice;
                sanitized.sanitize();
                assert_eq!(sanitized, choice);
                let changed = serde_json::to_value(choice).unwrap();
                for (name, value) in source.as_object().unwrap() {
                    if value != &changed[name] {
                        assert_eq!(*field.get_or_insert(name), name);
                    }
                }
            }
            assert_eq!(field.unwrap(), row.field);
            assert!(fields.insert(row.field), "{}", row.title);
        }
    }

    #[test]
    fn comparing_several_aa_methods_preserves_the_first_frame_until_switching_rows() {
        let mut p = Preview {
            ids: Some([egui::TextureId::User(1), egui::TextureId::User(2)]),
            ..default()
        };
        let first = Quality::High.video();
        let mut current = first;
        for method in [AntiAlias::Fxaa, AntiAlias::Smaa, AntiAlias::Msaa4] {
            let next = Video {
                anti_alias: method,
                ..current
            };
            p.change(1, current, next);
            current = next;
            assert_eq!(p.baseline, Some(first));
            assert_eq!(p.live, 1);
        }
        let sharper = Video {
            sharpening: 0.4,
            ..current
        };
        p.change(2, current, sharper);
        assert_eq!(p.baseline, Some(current));
        assert_eq!(p.live, 0);
        p.change(2, sharper, current);
        assert!(p.baseline.is_none());
    }
}
