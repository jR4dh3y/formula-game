//! The steering wheel's own LCD, painted into the texture on the player's
//! cockpit wheel.

use super::*;
use racecraft_sim::car::powertrain::ShiftRefusal;

/// Logical size of the wheel screen; matches the LCD quad's 1.72:1 aspect.
pub const SIZE: (u32, u32) = (768, 448);
/// Height of the strip used by the slim pod on wheels without their own LCD.
pub const COMPACT_HEIGHT: f32 = 156.;

const LABEL: Color = Color::from_rgb(151, 194, 218);
const PANEL: Color = Color::from_rgb(12, 20, 29);

// The target is only about 170 pixels wide from the driver's seat. Use
// measured bold type and reserve the outer margin for the physical bezel.
fn readout(hud: &Hud, style: &HudStyle, rect: egui::Rect, size: f32, ink: Color, text: &str) {
    let width = hud.text_width(&style.bold, size, text);
    let fitted = size * ((rect.width() - 10.) / width.max(1.)).min(1.);
    let cell = Hud {
        painter: hud.painter.with_clip_rect(rect),
        size: hud.size,
        finish: hud.finish,
    };
    cell.text_mid(
        &style.bold,
        fitted,
        (rect.center().x, rect.center().y),
        Align::Center,
        ink,
        text,
    );
}

fn slot(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

pub fn draw(hud: &Hud, style: &HudStyle, session: &Session) {
    let race = &session.race;
    let player = &race.entrants[session.player];
    let car = &player.car;
    hud.fill_rect(0., 0., hud.width(), hud.height(), Color::from_rgb(3, 6, 10));

    for i in 0..15 {
        let color = rev_light(session, i, 15).unwrap_or(Color::from_rgb(32, 42, 50));
        hud.fill_round(28. + i as f32 * 48., 17., 40., 17., 4., color);
    }

    let field = |x, y, label: &str, value: String, color| {
        hud.fill_round(x, y, 236., 134., 6., PANEL);
        readout(hud, style, slot(x, y + 4., 236., 42.), 38., LABEL, label);
        readout(hud, style, slot(x, y + 46., 236., 84.), 88., color, &value);
    };
    let speed = session.telemetry.speed.value(car.speed() * 3.6);
    field(24., 46., "KM/H", format!("{speed:.0}"), WHITE);
    let (delta, ink) = session.delta.current.map_or(("--".into(), DIM), |d| {
        (format!("{d:+.2}"), if d <= 0. { GREEN } else { ACCENT })
    });
    field(24., 188., "DELTA", delta, ink);
    let lap = (player.timing.laps_completed + 1).min(race.laps);
    field(508., 46., "LAP", format!("{lap}/{}", race.laps), WHITE);
    field(
        508.,
        188.,
        "POS",
        format!(
            "{}/{}",
            race.position_of(session.player),
            race.entrants.len()
        ),
        WHITE,
    );

    let gear = match car.powertrain.gear {
        -1 => "R".into(),
        0 => "N".into(),
        n => n.to_string(),
    };
    let at_limit =
        rev_light(session, 14, 15).is_some() && !matches!(race.phase, Phase::Countdown { .. });
    readout(
        hud,
        style,
        slot(268., 46., 232., 192.),
        222.,
        if at_limit { BLUE } else { WHITE },
        &gear,
    );
    // Refusals replace the RPM line, never the gear or energy readout.
    if let Some(reason) = car.powertrain.last_refusal {
        let message = match reason {
            ShiftRefusal::OverRev => "OVER-REV",
            ShiftRefusal::TooFast => "TOO FAST",
        };
        readout(hud, style, slot(268., 238., 232., 84.), 46., AMBER, message);
    } else {
        let rpm = (session.telemetry.rpm.value(car.powertrain.rpm) / 50.).round() * 50.;
        readout(hud, style, slot(268., 238., 232., 34.), 32., LABEL, "RPM");
        readout(
            hud,
            style,
            slot(268., 272., 232., 50.),
            55.,
            WHITE,
            &format!("{rpm:.0}"),
        );
    }
    readout(
        hud,
        style,
        slot(24., 330., 236., 72.),
        53.,
        WHITE,
        &lap_clock(race, session.player),
    );
    instruments::power_lamp(hud, style, slot(268., 338., 232., 56.), 39., session);
    for (axle, label) in ["F", "R"].into_iter().enumerate() {
        let tyre = car.tyres[axle];
        let band = TyreBand::of(tyre.temperature, car.setup.compound);
        let temp = session.telemetry.temperatures[axle].value(tyre.temperature);
        let x = 508. + axle as f32 * 120.;
        readout(
            hud,
            style,
            slot(x, 330., 116., 72.),
            41.,
            band.color(),
            &format!("{label}{temp:.0}°"),
        );
        if car.wheels[axle * 2..axle * 2 + 2]
            .iter()
            .any(|w| w.locked || w.sliding > 0.3)
        {
            hud.stroke_round(x, 330., 116., 72., 4., 3., WHITE);
        }
    }
    let input = session.guidance.activity.input;
    for (x, value, color) in [
        (24., session.telemetry.brake.value(input.brake), ACCENT),
        (
            390.,
            session.telemetry.throttle.value(input.throttle),
            GREEN,
        ),
    ] {
        hud.fill_rect(x, 411., 354., 14., PANEL);
        hud.fill_rect(x, 411., 354. * value.clamp(0., 1.) as f32, 14., color);
    }
}

/// Shared rev-light rule for physical LEDs and on-screen lamps: green, red,
/// then blue towards the change point, blue flashing on the limiter, and the
/// start gantry's reds during the countdown.
pub fn rev_light(session: &Session, index: usize, count: usize) -> Option<Color> {
    let race = &session.race;
    let car = &race.entrants[session.player].car;
    if let Phase::Countdown { lights, .. } = race.phase {
        return (index < lights as usize * count / 5).then_some(ACCENT);
    }
    if car.powertrain.limiter {
        return ((race.time * 12.).sin() > 0.).then_some(BLUE);
    }
    let engine = &car.spec.engine;
    let rpm = ((car.powertrain.rpm - engine.idle_rpm) / (engine.rev_limit - engine.idle_rpm))
        .clamp(0., 1.) as f32;
    (rpm >= 0.55 + 0.45 * index as f32 / count as f32).then_some(match index * 3 / count {
        0 => GREEN,
        1 => ACCENT,
        _ => BLUE,
    })
}

/// Slim pod display for wheels modelled without an LCD: rev lights across
/// the top, then speed, gear and delta.
pub fn draw_compact(hud: &Hud, style: &HudStyle, session: &Session) {
    let colors = hud.finish.colors();
    let car = &session.race.entrants[session.player].car;
    let width = hud.width();
    hud.fill_rect(0., 0., width, COMPACT_HEIGHT, Color::from_rgb(4, 6, 7));
    let lamps = 15;
    let pitch = (width - 80.) / (lamps - 1) as f32;
    for index in 0..lamps {
        let centre = (40. + index as f32 * pitch, 18.);
        hud.circle(centre, 10., Color::BLACK);
        hud.circle(
            centre,
            8.,
            rev_light(session, index, lamps).unwrap_or(Color::from_rgb(28, 30, 28)),
        );
    }
    let (y, h) = (38., COMPACT_HEIGHT - 46.);
    let side_w = 252.;
    let gear_x = 10. + side_w + 10.;
    let gear_w = width - 2. * (side_w + 20.);
    for (x, label) in [(10., "KM/H"), (width - 10. - side_w, "DELTA")] {
        well(hud, x, y, side_w, h, 1.);
        hud.text_mid(
            &style.bold,
            20.,
            (x + 12., y + 18.),
            Align::Left,
            colors.muted,
            label,
        );
    }
    hud.segments(
        58.,
        (10. + side_w - 12., y + 40.),
        Align::Right,
        colors.ink,
        &format!("{:.0}", session.telemetry.speed.value(car.speed() * 3.6)),
    );
    let (delta, delta_color) = match session.delta.current {
        Some(delta) => (
            format!("{delta:+.2}"),
            if delta <= 0. { GREEN } else { ACCENT },
        ),
        None => ("-.--".into(), colors.muted),
    };
    hud.segments(
        58.,
        (width - 22., y + 40.),
        Align::Right,
        delta_color,
        &delta,
    );
    well(hud, gear_x, y, gear_w, h, 1.);
    let gear = match car.powertrain.gear {
        -1 => "R".to_string(),
        0 => "N".to_string(),
        n => n.to_string(),
    };
    let shifting = rev_light(session, 14, 15).is_some()
        && !matches!(session.race.phase, Phase::Countdown { .. });
    hud.segments(
        h - 16.,
        (gear_x + gear_w * 0.5 + 6., y + 8.),
        Align::Center,
        if shifting { BLUE } else { colors.ink },
        &gear,
    );
}
