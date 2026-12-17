use super::*;
use racecraft_sim::car::powertrain::ShiftRefusal;

pub(super) fn draw(hud: &Hud, style: &HudStyle, session: &Session, layout: Layout, scale: f32) {
    match layout {
        Layout::Segments => segments(hud, style, session, scale),
        Layout::Gauges => gauges(hud, style, session, scale),
    }
}

/// What the DRS badge shows for the player's car.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum DrsLamp {
    /// The car has DRS but may not open it here.
    Off,
    /// In a zone with DRS earned: press to open.
    Ready,
    Open,
}

impl DrsLamp {
    pub(super) fn of(session: &Session) -> Option<Self> {
        let car = &session.race.entrants[session.player].car;
        if !car.spec.aero.has_drs()
            || (session.race.drs_zones.is_empty() && !car.assists.drs_anywhere)
        {
            return None;
        }
        Some(if car.drs.flap > 0.0 {
            Self::Open
        } else if car.drs.available {
            Self::Ready
        } else {
            Self::Off
        })
    }
}

/// DRS tell-tale shared by every cluster: unlit when the car may not open
/// it, outlined green when it can, solid green while the flap is open.
fn drs_lamp(hud: &Hud, style: &HudStyle, rect: egui::Rect, text: f32, lamp: Option<DrsLamp>) {
    let radius = rect.height() * 0.22;
    let unlit = Color::from_rgb(20, 22, 23);
    let (fill, ink) = match lamp {
        None => (unlit, Color::from_gray(55)),
        Some(DrsLamp::Off) => (unlit, Color::from_gray(85)),
        Some(DrsLamp::Ready) => (unlit, GREEN),
        Some(DrsLamp::Open) => (GREEN, Color::from_rgb(8, 9, 10)),
    };
    let (x, y, w, h) = (rect.left(), rect.top(), rect.width(), rect.height());
    hud.fill_round(x, y, w, h, radius, fill);
    if lamp == Some(DrsLamp::Ready) {
        hud.stroke_round(x, y, w, h, radius, (h * 0.08).max(1.5), GREEN);
    }
    hud.text_mid(
        &style.bold,
        text,
        (rect.center().x, rect.center().y),
        Align::Center,
        ink,
        "DRS",
    );
}

/// What the 2026 energy cell shows for the player's car.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct EnergyLamp {
    /// Battery charge, 0..1.
    pub charge: f32,
    flow: Option<&'static str>,
    pub mode: racecraft_sim::hybrid::DeployMode,
}

impl EnergyLamp {
    pub(super) fn of(session: &Session) -> Option<Self> {
        let car = &session.race.entrants[session.player].car;
        let hybrid = car.spec.hybrid.as_ref()?;
        Some(Self {
            charge: car.battery.charge(hybrid) as f32,
            mode: car.battery.mode,
            flow: if car.battery.power < 0.
                && car.battery.mode != racecraft_sim::hybrid::DeployMode::Harvest
            {
                Some(if car.battery.clipping {
                    "CLIP"
                } else {
                    "REGEN"
                })
            } else if session.guidance.activity.input.brake > 0. {
                if car.battery.energy >= hybrid.capacity {
                    Some("FULL")
                } else if car.battery.lap_harvest >= car.battery.recovery_limit(hybrid) {
                    Some("LIMIT")
                } else {
                    None
                }
            } else if car.battery.overtake_ready(car.drs.available)
                && car.battery.mode == racecraft_sim::hybrid::DeployMode::Normal
            {
                Some("READY")
            } else {
                None
            },
        })
    }

    fn label(self) -> &'static str {
        if let Some(flow) = self.flow {
            return flow;
        }
        use racecraft_sim::hybrid::DeployMode;
        match self.mode {
            DeployMode::Normal => "NORMAL",
            DeployMode::Harvest => "HARVEST",
            DeployMode::Overtake => "OVERTAKE",
            DeployMode::Boost => "BOOST",
        }
    }

    fn color(self) -> Color {
        if let Some(flow) = self.flow {
            return if flow == "LIMIT" { AMBER } else { GREEN };
        }
        use racecraft_sim::hybrid::DeployMode;
        match self.mode {
            DeployMode::Normal => STRAIGHT_CYAN,
            DeployMode::Boost => AMBER,
            DeployMode::Overtake => OVERTAKE_PURPLE,
            DeployMode::Harvest => GREEN,
        }
    }

    fn charge_color(self) -> Color {
        if self.charge <= 0.1 {
            ACCENT
        } else if self.charge < 0.25 {
            AMBER
        } else if self.mode == racecraft_sim::hybrid::DeployMode::Harvest {
            GREEN
        } else {
            Color::from_rgb(236, 229, 105)
        }
    }
}

const OVERTAKE_PURPLE: Color = Color::from_rgb(211, 146, 255);
const STRAIGHT_CYAN: Color = Color::from_rgb(94, 215, 245);

pub(crate) fn progress(ui: &mut egui::Ui, label: &str, fraction: f32, color: Color) {
    let (area, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.), egui::Sense::hover());
    paint_meter(
        ui.painter(),
        area,
        label,
        egui::FontId::proportional(17.),
        fraction,
        color,
        WHITE,
    );
}

/// The egui shader interpolates the colour ramp. Clip both text passes to
/// opposite sides of the same edge so even a half-filled digit stays crisp.
fn paint_meter(
    painter: &egui::Painter,
    area: egui::Rect,
    text: &str,
    font: egui::FontId,
    fraction: f32,
    color: Color,
    ink: Color,
) {
    let mut fill = area;
    fill.max.x = area.left() + area.width() * fraction.clamp(0., 1.);
    painter.rect_filled(area, 0., Color::from_rgb(32, 37, 40));
    if fill.is_positive() {
        let mut mesh = egui::Mesh::default();
        let top = color.lerp_to_gamma(WHITE, 0.23);
        let bottom = color.lerp_to_gamma(WELL, 0.14);
        mesh.colored_vertex(fill.left_top(), top);
        mesh.colored_vertex(fill.right_top(), top);
        mesh.colored_vertex(fill.left_bottom(), bottom);
        mesh.colored_vertex(fill.right_bottom(), bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.add(mesh);
    }
    let label = painter.layout_no_wrap(text.to_owned(), font, WHITE);
    let origin = area.center() - label.size() * 0.5;
    let mut empty = area;
    empty.min.x = fill.right();
    for (clip, ink) in [(fill, WELL), (empty, ink)] {
        if clip.is_positive() {
            painter
                .with_clip_rect(clip)
                .galley_with_override_text_color(origin, label.clone(), ink);
        }
    }
}

// Small angled LCD segments share the slant of the battery electrodes.
// A partially lit segment keeps low values visible without rounding up.
fn cells(hud: &Hud, area: egui::Rect, count: usize, fraction: f32, color: Color) {
    let lean = area.height() * 0.18;
    let step = (area.width() - lean) / count as f32;
    let mut mesh = egui::Mesh::default();
    let off = Color::from_rgb(33, 39, 38);
    for i in 0..count {
        let lit = (fraction * count as f32 - i as f32).clamp(0., 1.);
        let base = off.lerp_to_gamma(color, lit);
        let top = base.lerp_to_gamma(WHITE, lit * 0.28);
        let bottom = base.lerp_to_gamma(WELL, lit * 0.22);
        let x = area.left() + step * i as f32;
        let w = step * 0.72;
        let a = mesh.vertices.len() as u32;
        mesh.colored_vertex(egui::pos2(x + lean, area.top()), top);
        mesh.colored_vertex(egui::pos2(x + lean + w, area.top()), top);
        mesh.colored_vertex(egui::pos2(x + w, area.bottom()), bottom);
        mesh.colored_vertex(egui::pos2(x, area.bottom()), bottom);
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a, a + 2, a + 3);
    }
    hud.painter.add(mesh);
}

fn mode_legend(hud: &Hud, style: &HudStyle, lamp: EnergyLamp, at: (f32, f32), size: f32) {
    hud.text_mid(
        &style.bold,
        size,
        at,
        Align::Center,
        lamp.color(),
        lamp.label(),
    );
}

const ENERGY_WIDTH: f32 = 264.;
const ENERGY_HEIGHT: f32 = 46.;

fn energy_lcd(hud: &Hud, style: &HudStyle, lamp: EnergyLamp, (x, y): (f32, f32), s: f32) {
    let colors = hud.finish.colors();
    well(hud, x, y, ENERGY_WIDTH * s, ENERGY_HEIGHT * s, s);
    let at = |u: f32, v: f32| (x + u * s, y + v * s);
    let (bx, by) = at(9., 7.);
    hud.stroke_round(bx, by, 111. * s, 32. * s, 4. * s, 2. * s, colors.muted);
    hud.fill_round(
        x + 121. * s,
        y + 17. * s,
        5. * s,
        12. * s,
        1. * s,
        colors.muted,
    );
    cells(
        hud,
        rect(bx + 5. * s, by + 5. * s, 46. * s, 22. * s),
        6,
        lamp.charge,
        lamp.charge_color(),
    );
    let pct = format!("{:.0}", lamp.charge * 100.);
    let height = if pct.len() == 3 { 18. } else { 22. };
    hud.segments(
        height * s,
        at(100., 23. - height / 2.),
        Align::Right,
        colors.ink,
        &pct,
    );
    hud.text_mid(
        &style.bold,
        16. * s,
        at(100., 25.),
        Align::Left,
        colors.ink,
        "%",
    );
    mode_legend(hud, style, lamp, at(194., 23.), 22. * s);
}

/// The battery has a fixed empty/full scale. Reserve colour for the
/// charge sweep so changing mode never changes the meaning of the scale.
fn energy_dial(hud: &Hud, style: &HudStyle, lamp: EnergyLamp, c: (f32, f32), s: f32) {
    let at = |x: f32, y: f32| (c.0 + x * s, c.1 + y * s);
    let colors = hud.finish.colors();
    bezel(hud, c, 86. * s, s);
    let sweep = |fraction: f32| 146. + 248. * fraction;
    let charge = if lamp.charge <= 0.1 {
        ACCENT
    } else {
        Color::from_rgb(239, 202, 105)
    };
    arc(
        hud,
        c,
        67. * s,
        (sweep(0.), sweep(1.)),
        4.5 * s,
        Color::from_rgb(50, 54, 53),
    );
    if lamp.charge > 0. {
        arc(
            hud,
            c,
            67. * s,
            (sweep(0.), sweep(lamp.charge)),
            4.5 * s,
            charge,
        );
    }
    for i in 0..=20 {
        let theta = sweep(i as f32 / 20.);
        let major = i % 5 == 0;
        hud.line(
            polar(c, 78. * s, theta),
            polar(c, if major { 70. * s } else { 74. * s }, theta),
            if major { 1.8 * s } else { s },
            if i < 2 {
                ACCENT
            } else if major {
                colors.ink
            } else {
                colors.muted
            },
        );
    }
    for (x, label) in [(-48., "E"), (48., "F")] {
        hud.text_mid(
            &style.bold,
            12. * s,
            at(x, 30.),
            Align::Center,
            colors.ink,
            label,
        );
    }
    hud.text_mid(
        &style.regular,
        13. * s,
        at(0., -35.),
        Align::Center,
        colors.muted,
        "BATTERY",
    );
    let pct = format!("{:.0}%", lamp.charge * 100.);
    let size = if pct.len() == 4 { 37. } else { 43. };
    hud.text_mid(&style.bold, size * s, c, Align::Center, colors.ink, &pct);
    hud.text_mid(
        &style.bold,
        17. * s,
        at(0., 43.),
        Align::Center,
        colors.ink,
        lamp.label(),
    );
    hud.glass(c, 79. * s);
}

/// Compact mode and charge readout on the actual steering wheel.
pub(super) fn power_lamp(
    hud: &Hud,
    style: &HudStyle,
    rect: egui::Rect,
    text: f32,
    session: &Session,
) {
    let Some(lamp) = EnergyLamp::of(session) else {
        return aero_lamp(hud, style, session, rect, text);
    };
    let pct = format!("{:.0}%", lamp.charge * 100.);
    let size = text.min(rect.width() * 0.127);
    let mid = rect.center().y;
    hud.text_mid(
        &style.bold,
        size,
        (rect.left() + 2., mid),
        Align::Left,
        lamp.charge_color(),
        &pct,
    );
    mode_legend(
        hud,
        style,
        lamp,
        (rect.left() + rect.width() * 0.68, mid),
        size,
    );
}

fn aero_lamp(hud: &Hud, style: &HudStyle, session: &Session, area: egui::Rect, size: f32) {
    let car = &session.race.entrants[session.player].car;
    if car.spec.aero.active.is_some() {
        let (label, ink) = if car.active_aero.position > 0.5 {
            ("AERO  STRAIGHT", STRAIGHT_CYAN)
        } else {
            ("AERO  CORNER", DIM)
        };
        let fit = (area.width() / hud.text_width(&style.bold, size, label).max(1.)).min(1.);
        hud.text_mid(
            &style.bold,
            size * fit,
            (area.center().x, area.center().y),
            Align::Center,
            ink,
            label,
        );
    } else {
        drs_lamp(hud, style, area, size, DrsLamp::of(session));
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

fn segments(hud: &Hud, style: &HudStyle, session: &Session, scale: f32) {
    let ink = hud.finish.colors().ink;
    let width = hud.width();
    let height = hud.height();
    let race = &session.race;
    let player = &race.entrants[session.player];
    let car = &player.car;
    let lap = (player.timing.laps_completed + 1).min(race.laps);
    // ---- Dash (bottom right): RPM LEDs, lap / gear / speed, lap time and
    // position, then pedal traces.
    let pad = 14.0 * scale;
    let gap = 10.0 * scale;
    let dash_w = 508.0 * scale;
    let wheel_lights =
        session.camera.mode == crate::camera::Mode::Cockpit && !session.rig.driver_poses.is_empty();
    let led_h = if wheel_lights { 0. } else { 34.0 * scale };
    let main_h = 78.0 * scale;
    let lower_h = 46.0 * scale;
    let lamp = EnergyLamp::of(session);
    let dash_h = pad + led_h + gap + main_h + gap + lower_h + 48.0 * scale;
    let px = width - dash_w - 24.0 * scale;
    let py = height - dash_h - 24.0 * scale;
    housing(hud, px, py, dash_w, dash_h, scale);
    for (x, y) in [
        (px + 7. * scale, py + 7. * scale),
        (px + dash_w - 7. * scale, py + 7. * scale),
        (px + 7. * scale, py + dash_h - 7. * scale),
        (px + dash_w - 7. * scale, py + dash_h - 7. * scale),
    ] {
        hud.circle((x, y), 3.6 * scale, Color::from_gray(74));
        hud.rim((x, y), 3.6 * scale, 2. * scale);
        hud.line(
            (x - 1.5 * scale, y),
            (x + 1.5 * scale, y),
            scale,
            Color::from_gray(12),
        );
    }
    let inner_x = px + pad;
    let inner_w = dash_w - pad * 2.0;

    if !wheel_lights {
        let engine = &car.spec.engine;
        let rpm_fraction = ((car.powertrain.rpm - engine.idle_rpm)
            / (engine.rev_limit - engine.idle_rpm))
            .clamp(0.0, 1.0) as f32;
        // Shift lights: green, red, then blue at the optimum change point.
        let led_y = py + pad;
        hud.fill_round(inner_x, led_y, inner_w, led_h, led_h * 0.5, WELL);
        hud.stroke_round(
            inner_x,
            led_y,
            inner_w,
            led_h,
            led_h * 0.5,
            1.0 * scale,
            WELL_RIM,
        );
        let lights = 15;
        let led_pitch = (inner_w - led_h) / (lights - 1) as f32;
        let flash = car.powertrain.limiter && (race.time * 12.0).sin() > 0.0;
        for light in 0..lights {
            let threshold = 0.55 + 0.45 * light as f32 / lights as f32;
            let lit = rpm_fraction >= threshold;
            let color = if light < 5 {
                GREEN
            } else if light < 10 {
                ACCENT
            } else {
                BLUE
            };
            let color = if flash {
                BLUE
            } else if lit {
                color
            } else {
                Color::from_rgb(80, 83, 69)
            };
            let centre = (
                inner_x + led_h * 0.5 + light as f32 * led_pitch,
                led_y + led_h * 0.5,
            );
            if lit || flash {
                hud.disc(
                    centre,
                    19. * scale,
                    color.gamma_multiply(0.6),
                    Color::TRANSPARENT,
                );
            }
            hud.circle(centre, 12.0 * scale, Color::BLACK);
            hud.rim(centre, 12.5 * scale, 2. * scale);
            hud.disc(centre, 10.5 * scale, color, color.gamma_multiply(0.35));
            // Lens highlight.
            hud.circle(
                (centre.0 - 3.0 * scale, centre.1 - 3.5 * scale),
                3.0 * scale,
                rgba(1.0, 1.0, 1.0, if flash || lit { 0.45 } else { 0.08 }),
            );
        }
    }
    let main_y = py + pad + led_h + gap;
    let gear_w = 92.0 * scale;
    let side_w = (inner_w - gear_w - gap * 2.0) * 0.5;
    let gear_x = inner_x + side_w + gap;
    let speed_x = gear_x + gear_w + gap;
    // Lap / laps.
    well(hud, inner_x, main_y, side_w, main_h, scale);
    caption(
        hud,
        style,
        14.0 * scale,
        (inner_x + 10.0 * scale, main_y + 5.0 * scale),
        Align::Left,
        "LAP",
    );
    if lamp.is_some() {
        aero_lamp(
            hud,
            style,
            session,
            rect(
                inner_x + 48. * scale,
                main_y + 7. * scale,
                side_w - 58. * scale,
                17. * scale,
            ),
            14. * scale,
        );
    }
    let value_y = main_y + 27.0 * scale;
    let value_size = 42.0 * scale;
    hud.segments(
        value_size,
        (inner_x + side_w - 12.0 * scale, value_y),
        Align::Right,
        ink,
        &format!("{lap}/{}", race.laps),
    );
    // Gear sits in the same recessed aperture as the other LCD readouts.
    let refusal = car.powertrain.last_refusal.map(|refusal| match refusal {
        ShiftRefusal::OverRev => "OVER-REV",
        ShiftRefusal::TooFast => "TOO FAST",
    });
    let bezel = if refusal.is_some() { AMBER } else { WELL_RIM };
    hud.fill_round(
        gear_x,
        main_y - 9. * scale,
        gear_w,
        main_h + 18. * scale,
        5.0 * scale,
        WELL,
    );
    hud.stroke_round(
        gear_x,
        main_y - 9. * scale,
        gear_w,
        main_h + 18. * scale,
        5.0 * scale,
        1.0 * scale,
        bezel,
    );
    let gear = match car.powertrain.gear {
        -1 => "R".to_string(),
        0 => "N".to_string(),
        gear => gear.to_string(),
    };
    let gear_size = 62.0 * scale;
    let gear_y = main_y + 8.0 * scale;
    hud.segments(
        gear_size,
        (gear_x + gear_w * 0.5, gear_y),
        Align::Center,
        ink,
        &gear,
    );
    // Speed, with engine speed as its caption.
    well(hud, speed_x, main_y, side_w, main_h, scale);
    caption(
        hud,
        style,
        14.0 * scale,
        (speed_x + 10.0 * scale, main_y + 5.0 * scale),
        Align::Left,
        "KM/H",
    );
    caption(
        hud,
        style,
        14.0 * scale,
        (speed_x + side_w - 10.0 * scale, main_y + 5.0 * scale),
        Align::Right,
        "RPM",
    );
    hud.segments(
        11. * scale,
        (speed_x + side_w - 42. * scale, main_y + 6. * scale),
        Align::Right,
        DIM,
        &format!(
            "{:.0}",
            (session.telemetry.rpm.value(car.powertrain.rpm) / 50.).round() * 50.
        ),
    );
    let kmh = (session.telemetry.speed.value(car.speed() * 3.6)).round() as i32;
    hud.segments(
        value_size,
        (speed_x + side_w - 12.0 * scale, value_y),
        Align::Right,
        ink,
        &kmh.to_string(),
    );

    // Keep lap time and hybrid status on the same row.
    let lower_y = main_y + main_h + 14. * scale;
    let time_w = if lamp.is_some() {
        inner_w - ENERGY_WIDTH * scale - gap
    } else {
        speed_x - gap - inner_x
    };
    well(hud, inner_x, lower_y, time_w, lower_h, scale);
    caption(
        hud,
        style,
        14.0 * scale,
        (inner_x + 10.0 * scale, lower_y + 14.0 * scale),
        Align::Left,
        "LAP TIME",
    );
    let lower_size = if lamp.is_some() { 22. } else { 25. } * scale;
    let lower_value_y = lower_y + (lower_h - lower_size) * 0.5;
    hud.segments(
        lower_size,
        (inner_x + time_w - 12.0 * scale, lower_value_y),
        Align::Right,
        ink,
        &lap_clock(race, session.player),
    );
    if let Some(lamp) = lamp {
        energy_lcd(hud, style, lamp, (inner_x + time_w + gap, lower_y), scale);
    } else {
        well(hud, speed_x, lower_y, side_w, lower_h, scale);
        aero_lamp(
            hud,
            style,
            session,
            rect(
                speed_x + 6. * scale,
                lower_y + 6. * scale,
                side_w - 12. * scale,
                lower_h - 12. * scale,
            ),
            20. * scale,
        );
    }
    if let Some(text) = refusal {
        let tag_w = hud.text_width(&style.bold, 20.0 * scale, text) + 24.0 * scale;
        let tag_x = gear_x + gear_w * 0.5 - tag_w * 0.5;
        hud.fill_round(
            tag_x,
            py - 38.0 * scale,
            tag_w,
            30.0 * scale,
            6.0 * scale,
            WELL,
        );
        hud.stroke_round(
            tag_x,
            py - 38.0 * scale,
            tag_w,
            30.0 * scale,
            6.0 * scale,
            2.0 * scale,
            AMBER,
        );
        hud.text(
            &style.bold,
            20.0 * scale,
            (gear_x + gear_w * 0.5, py - 36.0 * scale),
            Align::Center,
            AMBER,
            text,
        );
    }

    let pedal_y = lower_y + lower_h + 8. * scale;
    let pedal_w = (inner_w - 18. * scale) * 0.5;
    pedal(
        hud,
        style,
        egui::Rect::from_min_size(
            egui::pos2(inner_x, pedal_y),
            egui::vec2(pedal_w, 28. * scale),
        ),
        "BRAKE",
        session
            .telemetry
            .brake
            .value(session.guidance.activity.input.brake) as f32,
        ACCENT,
    );
    pedal(
        hud,
        style,
        egui::Rect::from_min_size(
            egui::pos2(inner_x + pedal_w + 18. * scale, pedal_y),
            egui::vec2(pedal_w, 28. * scale),
        ),
        "THROTTLE",
        session
            .telemetry
            .throttle
            .value(session.guidance.activity.input.throttle) as f32,
        GREEN,
    );
}

fn polar(center: (f32, f32), radius: f32, degrees: f32) -> (f32, f32) {
    let angle = degrees.to_radians();
    (
        center.0 + radius * angle.cos(),
        center.1 + radius * angle.sin(),
    )
}

fn arc(
    hud: &Hud,
    center: (f32, f32),
    radius: f32,
    angles: (f32, f32),
    thickness: f32,
    color: Color,
) {
    let steps = ((angles.1 - angles.0).abs() / 4.0).ceil().max(1.0) as usize;
    let points = (0..=steps)
        .map(|i| {
            let p = polar(
                center,
                radius,
                angles.0 + (angles.1 - angles.0) * i as f32 / steps as f32,
            );
            egui::pos2(p.0, p.1)
        })
        .collect();
    hud.painter.add(egui::Shape::line(
        points,
        egui::Stroke::new(thickness, color),
    ));
}

/// Keep the label fixed on the faceplate and light the individual segments.
fn pedal(hud: &Hud, style: &HudStyle, area: egui::Rect, label: &str, value: f32, color: Color) {
    let s = area.height() / 28.;
    let start = if area.width() > 180. * s { 75. } else { 44. } * s;
    let y = area.center().y;
    hud.text_mid(
        &style.bold,
        14. * s,
        (area.left() + 3. * s, y),
        Align::Left,
        hud.finish.colors().muted,
        label,
    );
    let w = area.width() - start;
    hud.fill_round(area.left() + start, y - 10. * s, w, 20. * s, 3. * s, WELL);
    cells(
        hud,
        rect(
            area.left() + start + 3. * s,
            y - 7. * s,
            w - 6. * s,
            14. * s,
        ),
        if w > 120. * s { 18 } else { 10 },
        value,
        color,
    );
}

/// Offset shadow, turned metal rim, gasket, then a slightly dished face.
fn bezel(hud: &Hud, c: (f32, f32), r: f32, scale: f32) {
    hud.circle(
        (c.0 + 2. * scale, c.1 + 5. * scale),
        r + 2. * scale,
        Color::from_black_alpha(90),
    );
    hud.circle(c, r, Color::from_rgb(4, 5, 6));
    hud.rim(c, r, 6.5 * scale);
    hud.disc(
        c,
        r - 7. * scale,
        Color::from_rgb(38, 39, 40),
        Color::from_rgb(8, 10, 11),
    );
}

/// Machined bezel and matte face; every graduation maps to a simulation value.
struct Dial {
    center: (f32, f32),
    radius: f32,
    minimum: f32,
    maximum: f32,
    divisions: usize,
    major_every: usize,
    redline: Option<f32>,
}

impl Dial {
    const START: f32 = 150.;
    const SWEEP: f32 = 240.;

    fn angle(fraction: f32) -> f32 {
        Self::START + fraction * Self::SWEEP
    }

    fn point(&self, fraction: f32, radius: f32) -> (f32, f32) {
        polar(self.center, self.radius * radius, Self::angle(fraction))
    }

    fn fraction(&self, value: f32) -> f32 {
        ((value - self.minimum) / (self.maximum - self.minimum)).clamp(0., 1.)
    }

    /// Coloured scale band just inside the graduations.
    fn band(&self, hud: &Hud, from: f32, to: f32, color: Color) {
        let (from, to) = (self.fraction(from), self.fraction(to));
        if to > from {
            arc(
                hud,
                self.center,
                self.radius * 0.86,
                (Self::angle(from), Self::angle(to)),
                self.radius * 0.06,
                color,
            );
        }
    }

    fn face(&self, hud: &Hud, style: &HudStyle, scale: f32) {
        let c = self.center;
        let r = self.radius;
        bezel(hud, c, r, scale);
        let ink = hud.finish.colors().ink;
        if let Some(redline) = self.redline {
            let span = self.maximum - self.minimum;
            self.band(hud, self.minimum + redline * span, self.maximum, ACCENT);
        }
        // Small meters keep only their graduations; numerals there would be
        // too small to read at a glance.
        let numeral = r * 0.14;
        let numbered = numeral >= 9. * scale;
        for i in 0..=self.divisions {
            let fraction = i as f32 / self.divisions as f32;
            let major = i % self.major_every == 0;
            let color = if self.redline.is_some_and(|redline| fraction >= redline) {
                ACCENT
            } else {
                ink
            };
            hud.line(
                self.point(
                    fraction,
                    if major {
                        0.75
                    } else if i % 4 == 0 {
                        0.81
                    } else {
                        0.85
                    },
                ),
                self.point(fraction, 0.89),
                if major { 1.8 } else { 0.8 } * scale,
                color,
            );
            if major && numbered {
                hud.text_mid(
                    &style.regular,
                    numeral,
                    self.point(fraction, 0.62),
                    Align::Center,
                    color,
                    &format!(
                        "{:.0}",
                        self.minimum + fraction * (self.maximum - self.minimum)
                    ),
                );
            }
        }
    }

    fn needle(&self, hud: &Hud, value: f32, color: Color, scale: f32) {
        self.pointer(hud, value, 0.8, color, scale);
    }

    fn pointer(&self, hud: &Hud, value: f32, length: f32, color: Color, scale: f32) {
        let theta = Self::angle(self.fraction(value));
        let points = [
            polar(self.center, self.radius * 0.17, theta + 180.),
            polar(self.center, 2. * scale, theta + 90.),
            polar(self.center, self.radius * length, theta),
            polar(self.center, 2. * scale, theta - 90.),
        ];
        let pts = points.map(|(x, y)| egui::pos2(x, y));
        let offset = egui::vec2(1.5, 3.) * scale;
        hud.painter.add(egui::Shape::convex_polygon(
            pts.map(|p| p + offset).to_vec(),
            Color::from_black_alpha(155),
            egui::Stroke::NONE,
        ));
        hud.painter.add(egui::Shape::convex_polygon(
            pts.to_vec(),
            color,
            egui::Stroke::NONE,
        ));
        hud.painter.add(egui::Shape::convex_polygon(
            vec![pts[0], pts[1], pts[2]],
            Color::from_white_alpha(91),
            egui::Stroke::NONE,
        ));
        hud.circle(
            (self.center.0 + offset.x, self.center.1 + offset.y),
            8. * scale,
            Color::from_black_alpha(144),
        );
        hud.disc(
            self.center,
            8. * scale,
            Color::from_gray(64),
            Color::from_gray(16),
        );
        hud.rim(self.center, 8. * scale, 3.5 * scale);
    }
}

/// Print each letter tangent to its pedal scale. The text reads from
/// left to right along the inside of the lower half of the dial.
fn pedal_legend(
    hud: &Hud,
    style: &HudStyle,
    center: (f32, f32),
    radius: f32,
    angle: f32,
    label: &str,
) {
    let size = radius * 0.102;
    let tracking = size * 0.085;
    let font = egui::FontId::new(size, style.bold.clone());
    let ink = hud.finish.colors().ink;
    let glyphs = label
        .chars()
        .map(|ch| {
            hud.painter
                .layout_no_wrap(ch.to_string(), font.clone(), ink)
        })
        .collect::<Vec<_>>();
    let width = glyphs.iter().map(|g| g.size().x + tracking).sum::<f32>() - tracking;
    let mut cursor = -width * 0.5;
    for glyph in glyphs {
        let width = glyph.size().x;
        let theta = angle.to_radians() - (cursor + width * 0.5) / radius;
        let pos = egui::pos2(
            center.0 + radius * theta.cos(),
            center.1 + radius * theta.sin(),
        ) - glyph.size() * 0.5;
        hud.painter.add(
            egui::epaint::TextShape::new(pos, glyph, ink).with_angle_and_anchor(
                theta - std::f32::consts::FRAC_PI_2,
                egui::Align2::CENTER_CENTER,
            ),
        );
        cursor += width + tracking;
    }
}

/// Rear view of the wing between the two pedal scales. The flap
/// presents its broad face in corners and rotates edge-on on straights.
fn wing(hud: &Hud, (x, y): (f32, f32), s: f32, straight: f32) {
    let at = |dx: f32, dy: f32| (x + dx * s, y + dy * s);
    let colors = hud.finish.colors();
    let height = 2.5 + 4.5 * (1. - straight.clamp(0., 1.));
    for side in [-1., 1.] {
        hud.line(at(side * 18., -8.), at(side * 16., 5.), 2.6 * s, colors.ink);
        hud.line(at(side * 4., 3.), at(side * 2., 9.), 2. * s, colors.muted);
    }
    hud.fill_rect(
        x - 15. * s,
        y - (2. + height) * s,
        30. * s,
        height * s,
        colors.ink,
    );
    hud.painter.add(egui::Shape::line(
        [at(-16., 1.), at(-10., 3.), at(10., 3.), at(16., 1.)]
            .map(Into::into)
            .to_vec(),
        egui::Stroke::new(2. * s, colors.muted),
    ));
}

/// Keep the readouts below the spindle, clear of the needle sweep.
fn gauges(hud: &Hud, style: &HudStyle, session: &Session, scale: f32) {
    let race = &session.race;
    let car = &race.entrants[session.player].car;
    let colors = hud.finish.colors();
    let r = 165. * scale;
    let c = (
        hud.width() - 28. * scale - r,
        hud.height() - 24. * scale - r,
    );
    let at = |x: f32, y: f32| (c.0 + x * r, c.1 + y * r);
    let engine = &car.spec.engine;
    let maximum = (engine.rev_limit / 1000.).ceil() as f32;
    let redline = 0.92;
    let tach = Dial {
        center: c,
        radius: r,
        minimum: 0.,
        maximum,
        divisions: (maximum * 4.) as usize,
        major_every: 8,
        redline: Some(redline),
    };
    tach.face(hud, style, scale);
    hud.text_mid(
        &style.regular,
        14. * scale,
        at(0., -0.31),
        Align::Center,
        colors.muted,
        "RPM × 1000",
    );
    // Light the redline itself on upshift. The gear stays in the same ink.
    let rpm_fraction = ((car.powertrain.rpm - engine.idle_rpm)
        / (engine.rev_limit - engine.idle_rpm))
        .clamp(0.0, 1.0);
    let flash = car.powertrain.limiter && (race.time * 12.).sin() > 0.;
    if rpm_fraction >= f64::from(redline) && (!car.powertrain.limiter || flash) {
        arc(
            hud,
            c,
            0.92 * r,
            (Dial::angle(redline), Dial::angle(1.)),
            scale * 3.,
            colors.ink,
        );
    }
    tach.needle(
        hud,
        session.telemetry.rpm.value(car.powertrain.rpm) as f32 / 1000.,
        ACCENT,
        scale,
    );
    let gear = match car.powertrain.gear {
        -1 => "R".to_string(),
        0 => "N".to_string(),
        n => n.to_string(),
    };
    let speed = format!("{:.0}", session.telemetry.speed.value(car.speed() * 3.6));
    hud.line(at(0.10, 0.21), at(0.10, 0.489), scale, colors.edge);
    for (x, value, unit) in [(-0.112, &speed, "KM/H"), (0.237, &gear, "GEAR")] {
        hud.text_mid(
            &style.bold,
            37. * scale,
            at(x, 0.312),
            Align::Center,
            colors.ink,
            value,
        );
        hud.text_mid(
            &style.bold,
            11. * scale,
            at(x, 0.47),
            Align::Center,
            colors.muted,
            unit,
        );
    }
    // Pedal travel fills inward from both ends of the gap under the sweep.
    for (start, direction, value, color, label) in [
        (
            136.,
            -1.,
            session
                .telemetry
                .brake
                .value(session.guidance.activity.input.brake),
            ACCENT,
            "BRAKE",
        ),
        (
            44.,
            1.,
            session
                .telemetry
                .throttle
                .value(session.guidance.activity.input.throttle),
            GREEN,
            "THROTTLE",
        ),
    ] {
        let span = 36.;
        arc(
            hud,
            c,
            r * 0.86,
            (start, start + direction * span),
            r * 0.05,
            Color::from_rgb(8, 9, 10),
        );
        if value > 0.005 {
            arc(
                hud,
                c,
                r * 0.86,
                (start, start + direction * span * value as f32),
                r * 0.05,
                color,
            );
        }
        pedal_legend(
            hud,
            style,
            c,
            r * 0.758,
            start + direction * span * 0.5,
            label,
        );
    }

    if let Some(lamp) = EnergyLamp::of(session) {
        energy_dial(
            hud,
            style,
            lamp,
            (c.0 - 244. * scale, c.1 + 78. * scale),
            scale,
        );
    }
    if car.spec.aero.active.is_some() {
        wing(hud, at(0., 0.809), scale, car.active_aero.position as f32);
    } else if car.spec.hybrid.is_none() {
        aero_lamp(
            hud,
            style,
            session,
            rect(c.0 - 0.2 * r, c.1 + 0.61 * r, 0.4 * r, 0.11 * r),
            0.075 * r,
        );
    }

    hud.glass(c, r - 7. * scale);
    if let Some(refusal) = car.powertrain.last_refusal {
        let text = match refusal {
            ShiftRefusal::OverRev => "OVER-REV",
            ShiftRefusal::TooFast => "TOO FAST",
        };
        hud.text_mid(
            &style.bold,
            16. * scale,
            (c.0, c.1 - r - 16. * scale),
            Align::Center,
            AMBER,
            text,
        );
    }
}

pub(super) fn tyres(hud: &Hud, style: &HudStyle, session: &Session, layout: Layout, scale: f32) {
    match layout {
        Layout::Segments => tyre_display(hud, style, session, scale),
        Layout::Gauges => tyre_dials(hud, style, session, scale),
    }
}

/// LCD tyre module matching the segmented dash: per-axle temperature and wear
/// windows, then tow and wake as segmented readouts.
fn tyre_display(hud: &Hud, style: &HudStyle, session: &Session, scale: f32) {
    let car = &session.race.entrants[session.player].car;
    let compound = car.setup.compound;
    let pad = 14. * scale;
    let gap = 10. * scale;
    let tyre_h = 72. * scale;
    let aero_h = 28. * scale;
    let header_h = 22. * scale;
    let panel_w = 330. * scale;
    let panel_h = pad + header_h + tyre_h + gap + aero_h + pad;
    let px = 24. * scale;
    let py = hud.height() - panel_h - 24. * scale;
    housing(hud, px, py, panel_w, panel_h, scale);
    caption(
        hud,
        style,
        13. * scale,
        (px + pad, py + pad - 2. * scale),
        Align::Left,
        &format!("{} TYRES", compound.label()),
    );
    caption(
        hud,
        style,
        13. * scale,
        (px + panel_w - pad, py + pad - 2. * scale),
        Align::Right,
        "°C / WEAR",
    );
    let inner_w = panel_w - pad * 2.;
    let cell_w = (inner_w - gap) * 0.5;
    let tyre_y = py + pad + header_h;
    for (axle, label) in [(0, "FRONT"), (1, "REAR")] {
        let tyre = car.tyres[axle];
        let band = TyreBand::of(tyre.temperature, compound);
        let color = band.color();
        let x = px + pad + axle as f32 * (cell_w + gap);
        well(hud, x, tyre_y, cell_w, tyre_h, scale);
        caption(
            hud,
            style,
            13. * scale,
            (x + 10. * scale, tyre_y + 5. * scale),
            Align::Left,
            label,
        );
        // Two tyre footprints retain the per-wheel lock and slide indication.
        for side in 0..2 {
            let wheel = &car.wheels[axle * 2 + side];
            let fx = x + cell_w - (32. - side as f32 * 13.) * scale;
            hud.fill_round(
                fx,
                tyre_y + 7. * scale,
                9. * scale,
                15. * scale,
                2. * scale,
                color,
            );
            if wheel.locked || wheel.sliding > 0.3 {
                hud.stroke_round(
                    fx,
                    tyre_y + 7. * scale,
                    9. * scale,
                    15. * scale,
                    2. * scale,
                    2. * scale,
                    WHITE,
                );
            }
        }
        hud.segments(
            34. * scale,
            (x + cell_w - 12. * scale, tyre_y + 28. * scale),
            Align::Right,
            color,
            &format!(
                "{:.0}°C",
                session.telemetry.temperatures[axle].value(tyre.temperature)
            ),
        );
        readout(
            hud,
            style,
            11. * scale,
            (x + cell_w - 42. * scale, tyre_y + 14. * scale),
            Align::Right,
            hud.finish.colors().ink,
            &format!(
                "{:.0}%",
                session.telemetry.wear[axle].value(tyre.wear) * 100.
            ),
        );
    }
    let aero_y = tyre_y + tyre_h + gap;
    for (slot, label, value, color) in [
        (
            0,
            "TOW",
            session.telemetry.tow.value(car.aero.slipstream()),
            BLUE,
        ),
        (
            1,
            "WAKE",
            session.telemetry.wake.value(car.aero.dirty_air()),
            AMBER,
        ),
    ] {
        let x = px + pad + slot as f32 * (cell_w + gap);
        pedal(
            hud,
            style,
            rect(x, aero_y, cell_w, aero_h),
            label,
            value as f32,
            color,
        );
    }
}

/// Tyre gauge: the temperature scale sweeps the top of the face, with the
/// front pointer outside its band and the rear pointer inside. Beneath it a
/// top-down car shows each tyre's thermal band and tread life, and tow and
/// wake fill the arc gap below like the rev dial's pedal arcs.
fn tyre_dials(hud: &Hud, style: &HudStyle, session: &Session, scale: f32) {
    const MIN: f32 = 40.;
    const MAX: f32 = 160.;
    // Screen angles (y down): 200° is left of centre, 340° right, over the top.
    const FROM: f32 = 200.;
    const SWEEP: f32 = 140.;
    let car = &session.race.entrants[session.player].car;
    let colors = hud.finish.colors();
    let compound = car.setup.compound;
    let props = compound.properties();
    let (optimal, window) = (props.optimal_temperature as f32, props.window as f32);
    let r = 104. * scale;
    let c = (24. * scale + r, hud.height() - 24. * scale - r);
    let at = |x: f32, y: f32| (c.0 + x * r, c.1 + y * r);
    let angle = |value: f32| FROM + ((value - MIN) / (MAX - MIN)).clamp(0., 1.) * SWEEP;
    let ink = colors.ink;
    bezel(hud, c, r, scale);

    for (low, high, color) in [
        (MIN, optimal - window, BLUE),
        (optimal - window, optimal + window, GREEN),
        (optimal + window, optimal + 2. * window, TYRE_YELLOW),
        (optimal + 2. * window, MAX, ACCENT),
    ] {
        let (low, high) = (low.max(MIN), high.min(MAX));
        if high > low {
            arc(
                hud,
                c,
                r * 0.8,
                (angle(low), angle(high)),
                r * 0.06,
                color.gamma_multiply(0.85),
            );
        }
    }
    for step in 0..=12 {
        let value = MIN + step as f32 * 10.;
        let major = step % 3 == 0;
        hud.line(
            polar(c, r * if major { 0.64 } else { 0.68 }, angle(value)),
            polar(c, r * 0.73, angle(value)),
            if major { 1.6 } else { 0.8 } * scale,
            Color::from_gray(150),
        );
    }
    for (value, x) in [(MIN, -0.72), (MAX, 0.72)] {
        hud.text_mid(
            &style.regular,
            0.09 * r,
            at(x, -0.12),
            Align::Center,
            colors.muted,
            &format!("{value:.0}"),
        );
    }
    // Compound badge: Pirelli-style ring with the compound initial.
    let compound_color = match compound {
        racecraft_sim::Compound::Soft => Color::from_rgb(232, 48, 44),
        racecraft_sim::Compound::Medium => TYRE_YELLOW,
        racecraft_sim::Compound::Hard => Color::from_gray(235),
    };
    let badge = at(0., -0.56);
    hud.disc(
        badge,
        0.065 * r,
        Color::from_rgb(14, 15, 16),
        Color::from_rgb(14, 15, 16),
    );
    hud.painter.circle_stroke(
        egui::pos2(badge.0, badge.1),
        0.058 * r,
        egui::Stroke::new(0.022 * r, compound_color),
    );
    hud.text_mid(
        &style.bold,
        0.075 * r,
        badge,
        Align::Center,
        ink,
        &compound.label()[..1],
    );

    // Top-down car: wings, body and wishbones in outline. Each tyre fills
    // with its thermal band colour to the tread life left, edged white for
    // the front and amber for the rear to match the pointers.
    let p = |x: f32, y: f32| egui::pos2(c.0 + x * r, c.1 + y * r);
    let edge = egui::Stroke::new(1. * scale, Color::from_gray(118));
    let shell = Color::from_rgb(34, 37, 39);
    let carbon = Color::from_rgb(20, 22, 23);
    let shape = |points: &[(f32, f32)], fill: Color| {
        hud.painter.add(egui::Shape::convex_polygon(
            points.iter().map(|&(x, y)| p(x, y)).collect(),
            fill,
            edge,
        ));
    };
    // Wishbones first so the body and tyres sit over their ends.
    let arm = egui::Stroke::new(1. * scale, Color::from_gray(92));
    for (axle_y, half_track) in [(-0.22_f32, 0.3_f32), (0.3, 0.31)] {
        for sign in [-1., 1.] {
            let hub = p(sign * (half_track - 0.06), axle_y);
            hud.painter
                .line_segment([p(sign * 0.07, axle_y - 0.05), hub], arm);
            hud.painter
                .line_segment([p(sign * 0.07, axle_y + 0.04), hub], arm);
        }
    }
    // Front wing with endplates, then the nose cone.
    shape(
        &[
            (-0.27, -0.44),
            (0.27, -0.44),
            (0.27, -0.4),
            (0.0, -0.37),
            (-0.27, -0.4),
        ],
        shell,
    );
    for sign in [-1., 1.] {
        shape(
            &[
                (sign * 0.27, -0.46),
                (sign * 0.29, -0.46),
                (sign * 0.29, -0.38),
                (sign * 0.27, -0.38),
            ],
            carbon,
        );
    }
    shape(
        &[
            (-0.028, -0.41),
            (0.028, -0.41),
            (0.055, -0.17),
            (-0.055, -0.17),
        ],
        shell,
    );
    // Chassis and sidepods narrowing to the gearbox.
    shape(
        &[
            (-0.055, -0.17),
            (0.055, -0.17),
            (0.15, -0.05),
            (0.17, 0.12),
            (0.13, 0.28),
            (0.05, 0.4),
            (-0.05, 0.4),
            (-0.13, 0.28),
            (-0.17, 0.12),
            (-0.15, -0.05),
        ],
        shell,
    );
    // Cockpit opening and engine-cover spine.
    hud.fill_round(
        c.0 - 0.032 * r,
        c.1 - 0.13 * r,
        0.064 * r,
        0.12 * r,
        0.03 * r,
        carbon,
    );
    hud.painter.line_segment(
        [p(0., 0.02), p(0., 0.36)],
        egui::Stroke::new(1. * scale, Color::from_gray(70)),
    );
    // Rear wing with endplates.
    shape(
        &[(-0.18, 0.43), (0.18, 0.43), (0.18, 0.48), (-0.18, 0.48)],
        shell,
    );
    for sign in [-1., 1.] {
        shape(
            &[
                (sign * 0.18, 0.41),
                (sign * 0.2, 0.41),
                (sign * 0.2, 0.5),
                (sign * 0.18, 0.5),
            ],
            carbon,
        );
    }
    let tyre_w = [0.12 * r, 0.14 * r];
    let tyre_h = [0.22 * r, 0.24 * r];
    let axle_y = [-0.22, 0.3];
    let half_track = [0.3, 0.31];
    for axle in 0..2 {
        let tyre = car.tyres[axle];
        let temperature = session.telemetry.temperatures[axle].value(tyre.temperature);
        let band = TyreBand::of(temperature, compound).color();
        let life = (1. - session.telemetry.wear[axle].value(tyre.wear)).clamp(0., 1.) as f32;
        let key = if axle == 0 { ink } else { AMBER };
        let y = c.1 + axle_y[axle] * r;
        for side in 0..2 {
            let wheel = &car.wheels[axle * 2 + side];
            let sign = if side == 0 { -1. } else { 1. };
            let (w, h) = (tyre_w[axle], tyre_h[axle]);
            let left = c.0 + sign * half_track[axle] * r - w * 0.5;
            let top = y - h * 0.5;
            let radius = 3. * scale;
            hud.fill_round(left, top, w, h, radius, Color::from_rgb(12, 13, 14));
            hud.fill_round(left, top, w, h, radius, band.gamma_multiply(0.22));
            hud.fill_round(left, top + h * (1. - life), w, h * life, radius, band);
            let warning = wheel.locked || wheel.sliding > 0.3;
            hud.stroke_round(
                left,
                top,
                w,
                h,
                radius,
                if warning { 2. } else { 1. } * scale,
                if warning { ACCENT } else { key },
            );
        }
    }

    // Tow and wake fill the arc gap under the car from its ends inward.
    for (start, direction, value, color, label) in [
        (
            160.,
            -1.,
            session.telemetry.tow.value(car.aero.slipstream()),
            BLUE,
            "TOW",
        ),
        (
            20.,
            1.,
            session.telemetry.wake.value(car.aero.dirty_air()),
            AMBER,
            "WAKE",
        ),
    ] {
        let span = 60.;
        let value = value.clamp(0., 1.) as f32;
        arc(
            hud,
            c,
            r * 0.8,
            (start, start + direction * span),
            r * 0.06,
            Color::from_rgb(30, 32, 34),
        );
        if value > 0.005 {
            arc(
                hud,
                c,
                r * 0.8,
                (start, start + direction * span * value),
                r * 0.06,
                color,
            );
        }
        hud.text_mid(
            &style.bold,
            0.085 * r,
            polar(c, r * 0.67, start + direction * (span - 8.)),
            Align::Center,
            colors.muted,
            label,
        );
    }

    // Front pointer outside the band pointing in, rear inside pointing out;
    // rear first so the front reads on top.
    for axle in [1, 0] {
        let value = session.telemetry.temperatures[axle].value(car.tyres[axle].temperature) as f32;
        let theta = angle(value);
        let (base, tip) = if axle == 0 {
            (0.93, 0.83)
        } else {
            (0.66, 0.77)
        };
        let points = [
            polar(c, r * base, theta - 6.5),
            polar(c, r * tip, theta),
            polar(c, r * base, theta + 6.5),
        ];
        hud.painter.add(egui::Shape::convex_polygon(
            points.into_iter().map(|p| egui::pos2(p.0, p.1)).collect(),
            if axle == 0 { ink } else { AMBER },
            egui::Stroke::new(1.5 * scale, Color::from_rgb(8, 9, 10)),
        ));
    }
    hud.glass(c, r - 7. * scale);
}

/// Use the dashboard's real battery geometry and map colours on the ERS page.
pub(crate) fn energy_example(
    ui: &mut egui::Ui,
    mode: racecraft_sim::hybrid::DeployMode,
    key: &str,
    hint: &str,
) {
    use racecraft_sim::hybrid::DeployMode::*;
    let lamp = EnergyLamp {
        charge: match mode {
            Normal => 0.72,
            Boost => 0.18,
            Overtake => 0.63,
            Harvest => 0.48,
        },
        mode,
        flow: None,
    };
    let style = HudStyle {
        regular: FontFamily::Name("regular".into()),
        bold: FontFamily::Name("bold".into()),
    };
    let wide = ui.available_width() >= 440.;
    let layout = if wide {
        egui::Layout::left_to_right(egui::Align::Center)
    } else {
        egui::Layout::top_down(egui::Align::Min)
    };
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ENERGY_HEIGHT + 4.),
        layout,
        |ui| {
            let s = (ui.available_width() / ENERGY_WIDTH).min(1.);
            let (r, _) = ui.allocate_exact_size(
                egui::vec2(ENERGY_WIDTH, ENERGY_HEIGHT) * s,
                egui::Sense::hover(),
            );
            let hud = Hud {
                painter: ui.painter().clone(),
                size: r.size(),
                finish: Finish::Digital,
            };
            energy_lcd(&hud, &style, lamp, (r.left(), r.top()), s);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.strong(key);
                ui.label(egui::RichText::new(hint).size(14.));
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use racecraft_sim::drs::Zone;

    #[test]
    fn mode_changes_do_not_replace_battery_charge_with_overtake_allowance() {
        use racecraft_sim::hybrid::DeployMode;
        let mut session = crate::tests::session();
        let player = session.player;
        let car = &mut session.race.entrants[player].car;
        car.spec = std::sync::Arc::new(racecraft_sim::CarSpec::gen26(car.spec.wheels, 5.45, 1.92));
        let spec = car.spec.hybrid.as_ref().unwrap();
        car.battery.energy = spec.capacity * 0.7;
        car.battery.power = spec.mguk_power;
        car.battery.mode = DeployMode::Normal;
        let normal = EnergyLamp::of(&session).unwrap();
        session.race.entrants[player].car.drs.available = true;
        assert_eq!(normal.label(), "NORMAL");
        assert_eq!(EnergyLamp::of(&session).unwrap().label(), "READY");
        session.race.entrants[player].car.battery.mode = DeployMode::Overtake;
        let lamp = EnergyLamp::of(&session).unwrap();
        assert_eq!((lamp.charge, lamp.mode), (0.7, DeployMode::Overtake));
        session.race.entrants[player].car.battery.power = -350_000.;
        let spent = EnergyLamp::of(&session).unwrap();
        assert_eq!((spent.charge, spent.label()), (0.7, "REGEN"));
    }

    #[test]
    fn drs_lamp_tracks_the_players_flap() {
        let mut session = crate::tests::session();
        let player = session.player;
        // A circuit without zones shows no badge at all.
        assert_eq!(DrsLamp::of(&session), None);
        session.race.drs_zones = vec![Zone {
            detection: 0.,
            start: 10.,
            end: 100.,
        }];
        assert_eq!(DrsLamp::of(&session), Some(DrsLamp::Off));
        session.race.entrants[player].car.drs.available = true;
        assert_eq!(DrsLamp::of(&session), Some(DrsLamp::Ready));
        session.race.entrants[player].car.drs.flap = 0.4;
        assert_eq!(DrsLamp::of(&session), Some(DrsLamp::Open));
    }
}
