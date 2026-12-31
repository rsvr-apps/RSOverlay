//! New Year on the wrist: a countdown beside the clock all day on
//! 31 December, big numbers for the last ten seconds, and fireworks at
//! midnight. A line under it follows the New Year around the world, city by
//! city, until the last one is there. Nothing here runs (or asks for a redraw) on any other day.

#[allow(unused_imports)]
use crate::i18n::{tf, tr};
use crate::{motion, theme};
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use egui::{Align2, Color32, Pos2, Rect, Stroke, Vec2};
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

/// The countdown's last seconds, drawn big.
const FINALE_S: f64 = 10.0;
/// How long the fireworks go on after midnight.
const SHOW_S: f64 = 60.0;
/// How long the greeting stays after midnight.
const GREETING_S: f64 = 3600.0;

/// Milliseconds added to the clock, to look at midnight on any day
/// (screenshots only).
static SHIFT_MS: AtomicI64 = AtomicI64::new(0);

/// Pretend it is `ms` after midnight on 1 January 2027 (negative:
/// before), with the clock running on from there.
pub fn pretend(ms: i64) {
    let Some(at) = NaiveDate::from_ymd_opt(2027, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)).map(|d| d + chrono::Duration::milliseconds(ms)) else { return };
    SHIFT_MS.store((at - chrono::Local::now().naive_local()).num_milliseconds(), Ordering::Relaxed);
}

/// The time the wrist clock shows.
pub fn now() -> chrono::DateTime<chrono::Local> {
    chrono::Local::now() + chrono::Duration::milliseconds(SHIFT_MS.load(Ordering::Relaxed))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// Seconds left until `year` starts.
    Countdown { left: f64, year: i32 },
    /// Seconds since `year` started.
    Greeting { since: f64, year: i32 },
}

/// What the wrist shows at `now` (local time); `None` on ordinary days.
pub fn phase(now: NaiveDateTime) -> Option<Phase> {
    let start = |year| NaiveDate::from_ymd_opt(year, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0));
    let secs = |d: chrono::Duration| d.num_milliseconds() as f64 / 1000.0;
    if (now.month(), now.day()) == (12, 31) {
        let year = now.year() + 1;
        return Some(Phase::Countdown { left: secs(start(year)? - now), year });
    }
    let since = secs(now - start(now.year())?);
    (since < GREETING_S).then_some(Phase::Greeting { since, year: now.year() })
}

/// A place in every time zone in use, with its UTC offset on 1 January in
/// minutes (summer time in the south), earliest first. Checked against
/// Windows' own list: 38 different offsets that day.
const CITIES: [(&str, i64); 38] = [
    ("Kiritimati", 840), ("Chatham Islands", 825), ("Auckland", 780), ("Suva", 720), // i18n: keys
    ("Sydney", 660), ("Adelaide", 630), ("Brisbane", 600), ("Darwin", 570), // i18n: keys
    ("Tokyo", 540), ("Eucla", 525), ("Beijing", 480), ("Bangkok", 420), // i18n: keys
    ("Yangon", 390), ("Dhaka", 360), ("Kathmandu", 345), ("Delhi", 330), // i18n: keys
    ("Karachi", 300), ("Kabul", 270), ("Dubai", 240), ("Tehran", 210), // i18n: keys
    ("Moscow", 180), ("Cairo", 120), ("Berlin", 60), ("London", 0), // i18n: keys
    ("Azores", -60), ("Nuuk", -120), ("São Paulo", -180), ("St. John's", -210), // i18n: keys
    ("Halifax", -240), ("New York", -300), ("Chicago", -360), ("Denver", -420), // i18n: keys
    ("Los Angeles", -480), ("Anchorage", -540), ("Marquesas Islands", -570), ("Honolulu", -600), // i18n: keys
    ("Pago Pago", -660), ("Baker Island", -720), // i18n: keys
];
/// How long a city is congratulated.
const CITY_S: f64 = 600.0;
/// Its smaller fireworks.
const CITY_SHOW_S: f64 = 15.0;

/// Midnight at the start of the year the list is about.
fn new_year_start(utc: NaiveDateTime) -> NaiveDateTime {
    let year = if utc.month() == 12 { utc.year() + 1 } else { utc.year() };
    NaiveDate::from_ymd_opt(year, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)).unwrap_or(utc)
}

/// Seconds from `utc` until each city's New Year (negative: since).
fn cities(utc: NaiveDateTime) -> impl Iterator<Item = (&'static str, i64, f64)> {
    let start = new_year_start(utc);
    CITIES.iter().map(move |&(name, offset)| {
        let left = start - chrono::Duration::minutes(offset) - utc;
        (name, offset, left.num_milliseconds() as f64 / 1000.0)
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum World {
    /// The New Year reached this city `since` seconds ago.
    There { city: &'static str, since: f64 },
    Next { city: &'static str, left: f64 },
}

/// Where in the world the New Year is. `own`: your UTC offset in minutes;
/// your own time zone is what the big countdown shows, so it's left out.
fn world(utc: NaiveDateTime, own: i64) -> Option<World> {
    let others = || cities(utc).filter(|c| c.1 != own);
    others()
        .filter(|c| c.2 <= 0.0 && c.2 > -CITY_S)
        .last()
        .map(|(city, _, left)| World::There { city, since: -left })
        .or_else(|| others().find(|c| c.2 > 0.0 && c.2 < 86400.0 * 1.5).map(|(city, _, left)| World::Next { city, left }))
}

/// Whole seconds left, as the countdown shows them ("00:00:01" lasts
/// until midnight itself).
fn countdown_text(left: f64) -> String {
    let s = left.ceil() as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn gold() -> Color32 {
    if theme::is_light() { Color32::from_rgb(0x9A, 0x6A, 0x00) } else { Color32::from_rgb(0xFF, 0xCF, 0x5C) }
}

/// Text ending at `right`, smaller if it would run into the clock.
fn text_right(p: &egui::Painter, right: Pos2, text: &str, size: f32, max_w: f32, color: Color32) {
    let g = p.layout_no_wrap(text.to_owned(), theme::medium(size), color);
    let g = if g.size().x > max_w { p.layout_no_wrap(text.to_owned(), theme::medium((size * max_w / g.size().x).floor().max(8.0)), color) } else { g };
    p.galley(right - egui::vec2(g.size().x, g.size().y / 2.0), g, color);
}

/// Draw into the free right side of the clock row.
pub fn show(ui: &mut egui::Ui, area: Rect, now: chrono::DateTime<chrono::Local>) {
    let local = now.naive_local();
    if !matches!((local.month(), local.day()), (12, 31) | (1, 1)) {
        return;
    }
    let (utc, own) = (now.naive_utc(), i64::from(now.offset().local_minus_utc()) / 60);
    let (phase, world) = (phase(local), world(utc, own));
    if phase.is_none() && world.is_none() {
        return;
    }
    // The laser on it lists every city.
    let hover = ui.interact(area, ui.id().with("new-year"), egui::Sense::hover());
    hover.on_hover_ui(|ui| city_list(ui, utc, own));
    let ctx = ui.ctx();
    let p = ui.painter();
    let (right, w) = (area.right(), area.width());
    let at = |dy: f32| egui::pos2(right, area.center().y + dy);
    let mut show_world = true;
    match phase {
        Some(Phase::Countdown { left, .. }) if left <= FINALE_S => {
            show_world = false;
            // 0 → 1 through each second.
            let beat = (left.ceil() - left) as f32;
            let c = egui::pos2(right - 46.0, area.center().y);
            if motion::reduced() {
                ctx.request_repaint_after(Duration::from_millis(100));
            } else {
                p.circle_stroke(c, 24.0 + 20.0 * motion::ease_out(beat), Stroke::new(3.0_f32, gold().gamma_multiply(1.0 - beat)));
                ctx.request_repaint();
            }
            p.text(c, Align2::CENTER_CENTER, (left.ceil() as u32).to_string(), theme::display(40.0), gold());
        }
        Some(Phase::Countdown { left, .. }) => {
            text_right(p, at(-32.0), tr("New Year in"), theme::SIZE_BODY, w, theme::fg_muted());
            text_right(p, at(-6.0), &countdown_text(left), 28.0, w, gold());
            // Wake right after the shown second changes.
            ctx.request_repaint_after(Duration::from_secs_f64((left - (left.ceil() - 1.0)).clamp(0.02, 1.0)));
        }
        Some(Phase::Greeting { since, year }) => {
            text_right(p, at(-32.0), tr("Happy New Year!"), 20.0, w, gold());
            text_right(p, at(-4.0), &year.to_string(), 28.0, w, theme::fg_primary());
            launch(ctx, since, SHOW_S);
        }
        None => {}
    }
    let Some(world) = world.filter(|_| show_world) else { return };
    let y = if phase.is_some() { 27.0 } else { 0.0 };
    match world {
        World::There { city, since } => {
            text_right(p, at(y), &tf("Happy New Year, {0}!", &[&tr(city)]), theme::SIZE_BODY, w, gold());
            if !matches!(phase, Some(Phase::Greeting { since, .. }) if since < SHOW_S) {
                launch(ctx, since, CITY_SHOW_S);
            }
        }
        World::Next { city, left } => {
            text_right(p, at(y), &tf("Next: {0} · {1}", &[&tr(city), &time_left(left)]), theme::SIZE_BODY, w, theme::fg_muted());
            // Be there on time for the city's own moment.
            ctx.request_repaint_after(Duration::from_secs_f64(left.clamp(0.02, 60.0)));
        }
    }
}

/// "4h 09m", rounded up so it never says 0 minutes.
fn time_left(left: f64) -> String {
    let m = (left / 60.0).ceil() as u64;
    if m >= 60 { format!("{}h {:02}m", m / 60, m % 60) } else { format!("{m}m") }
}

/// When the New Year gets to a city on your clock (UTC offsets in
/// minutes: `city`'s and your `own`).
fn your_time(utc: NaiveDateTime, own: i64, city: i64) -> NaiveDateTime {
    new_year_start(utc) + chrono::Duration::minutes(own - city)
}

/// Every city: when the New Year gets there on your clock and how long
/// that is from now, or the new year in gold once it has. (It used to show
/// the time there now, which read as the time of its New Year.)
fn city_list(ui: &mut egui::Ui, utc: NaiveDateTime, own: i64) {
    ui.label(egui::RichText::new(tr("New Year, in your time")).color(theme::fg_primary()));
    ui.add_space(4.0);
    let all: Vec<_> = cities(utc).collect();
    // The next one stands out.
    let next = all.iter().position(|c| c.2 > 0.0);
    // Two columns, read downwards: one would be taller than the wrist.
    let rows = all.len().div_ceil(2);
    ui.horizontal_top(|ui| {
        for (part, half) in all.chunks(rows).enumerate() {
            if part > 0 {
                ui.add_space(20.0);
            }
            egui::Grid::new(("new-year-cities", part)).num_columns(3).min_row_height(0.0).spacing(egui::vec2(12.0, 5.0)).show(ui, |ui| {
                for (i, &(name, offset, left)) in half.iter().enumerate() {
                    let there = left <= 0.0;
                    let color = if there {
                        gold()
                    } else if next == Some(part * rows + i) {
                        theme::fg_primary()
                    } else {
                        theme::fg_muted()
                    };
                    let at = your_time(utc, own, offset);
                    let at = if crate::locale::uses_24h_clock() { at.format("%H:%M") } else { at.format("%-I:%M %p") };
                    let when = if there { (new_year_start(utc).year()).to_string() } else { time_left(left) };
                    let cell = |text: String| egui::RichText::new(text).size(13.0).color(color);
                    ui.add(egui::Label::new(cell(tr(name).to_string())).wrap(false));
                    ui.add(egui::Label::new(cell(at.to_string()).monospace()).wrap(false));
                    ui.add(egui::Label::new(cell(when).monospace()).wrap(false));
                    ui.end_row();
                }
            });
        }
    });
}

/// Fireworks over the wrist, `since` seconds into a show of `secs`.
fn launch(ctx: &egui::Context, since: f64, secs: f64) {
    if since >= secs || motion::reduced() {
        return;
    }
    let sky = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("new-year-fireworks")));
    let screen = ctx.screen_rect();
    fireworks(&sky, screen.intersect(Rect::from_min_size(screen.min, egui::vec2(f32::INFINITY, 420.0))), since as f32, secs as f32);
    ctx.request_repaint();
}

/// Seconds between two rockets.
const EVERY_S: f32 = 0.35;
/// A rocket's climb, then its sparks' life.
const CLIMB_S: f32 = 0.5;
const SPARK_S: f32 = 1.5;
const SPARKS: u32 = 64;
const COLORS: [Color32; 6] = [
    Color32::from_rgb(0xFF, 0xCF, 0x5C),
    Color32::from_rgb(0xFF, 0x6B, 0x8B),
    Color32::from_rgb(0x6B, 0xC8, 0xFF),
    Color32::from_rgb(0x8C, 0xF0, 0x9A),
    Color32::from_rgb(0xC5, 0x8C, 0xFF),
    Color32::from_rgb(0xFF, 0xF4, 0xD6),
];

/// A repeatable 0..1 for rocket `i`, property `k`.
fn rnd(i: u32, k: u32) -> f32 {
    let mut x = (i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B)).wrapping_add(0x1234_5678);
    x = (x ^ (x >> 15)).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ (x >> 12)).wrapping_mul(0x297A_2D39);
    ((x ^ (x >> 15)) >> 8) as f32 / (1u32 << 24) as f32
}

/// The rockets in the air `t` seconds into the show. Everything follows
/// from `t`, so there is no state to keep between frames.
fn fireworks(p: &egui::Painter, area: Rect, t: f32, secs: f32) {
    let life = CLIMB_S + SPARK_S;
    let first = ((t - life) / EVERY_S).ceil().max(0.0) as u32;
    let last = (t.min(secs - life) / EVERY_S).floor() as u32;
    for i in first..=last {
        let age = t - i as f32 * EVERY_S;
        if !(0.0..life).contains(&age) {
            continue;
        }
        let color = COLORS[(rnd(i, 0) * COLORS.len() as f32) as usize % COLORS.len()];
        let burst = egui::pos2(egui::lerp(area.left() + 80.0..=area.right() - 80.0, rnd(i, 1)), egui::lerp(area.top() + 70.0..=area.center().y + 30.0, rnd(i, 2)));
        if age < CLIMB_S {
            let from = egui::pos2(burst.x + (rnd(i, 3) - 0.5) * 60.0, area.bottom());
            let along = |a: f32| from + (burst - from) * motion::ease_out(a / CLIMB_S);
            p.line_segment([along((age - 0.06).max(0.0)), along(age)], Stroke::new(2.5_f32, color.gamma_multiply(0.8)));
            continue;
        }
        let a = age - CLIMB_S;
        let size = egui::lerp(60.0..=110.0, rnd(i, 4));
        let turn = rnd(i, 5) * std::f32::consts::TAU;
        let fade = 1.0 - (a / SPARK_S).powi(2);
        for s in 0..SPARKS {
            let dir = Vec2::angled(turn + s as f32 / SPARKS as f32 * std::f32::consts::TAU);
            // Sparks fill the ball rather than draw a ring.
            let reach = size * egui::lerp(0.25..=1.0, rnd(i.wrapping_mul(97).wrapping_add(s), 6).sqrt());
            let at = |a: f32| burst + dir * reach * motion::ease_out(a / SPARK_S) + egui::vec2(0.0, 34.0 * a * a);
            let c = if s % 5 == 0 { COLORS[5] } else { color };
            p.line_segment([at((a - 0.09).max(0.0)), at(a)], Stroke::new(2.0_f32, c.gamma_multiply(fade * 0.6)));
            p.circle_filled(at(a), 2.2, c.gamma_multiply(fade));
        }
        // The flash as it goes off.
        let flash = (1.0 - a / 0.25).max(0.0);
        if flash > 0.0 {
            p.circle_filled(burst, 26.0 * (1.0 - flash * 0.5), COLORS[5].gamma_multiply(flash * 0.6));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d).unwrap().and_hms_opt(h, mi, s).unwrap()
    }

    #[test]
    fn counts_down_only_on_new_years_eve() {
        assert_eq!(phase(at(2026, 12, 30, 23, 59, 59)), None);
        assert_eq!(phase(at(2026, 12, 31, 0, 0, 0)), Some(Phase::Countdown { left: 86400.0, year: 2027 }));
        assert_eq!(phase(at(2026, 12, 31, 23, 59, 59)), Some(Phase::Countdown { left: 1.0, year: 2027 }));
        assert_eq!(phase(at(2027, 1, 1, 0, 0, 0)), Some(Phase::Greeting { since: 0.0, year: 2027 }));
        assert_eq!(phase(at(2027, 1, 1, 0, 59, 59)), Some(Phase::Greeting { since: 3599.0, year: 2027 }));
        assert_eq!(phase(at(2027, 1, 1, 1, 0, 0)), None);
        assert_eq!(phase(at(2027, 6, 15, 0, 0, 5)), None);
    }

    #[test]
    fn the_countdown_never_shows_zero() {
        assert_eq!(countdown_text(86400.0), "24:00:00");
        assert_eq!(countdown_text(3723.4), "01:02:04");
        assert_eq!(countdown_text(0.01), "00:00:01");
    }

    #[test]
    fn follows_the_new_year_around_the_world() {
        let prague = 60;
        // 31 December, 06:20 in Prague: Kiritimati is first.
        assert_eq!(world(at(2026, 12, 31, 5, 20, 0), prague), Some(World::Next { city: "Kiritimati", left: 16800.0 }));
        assert_eq!(world(at(2026, 12, 31, 11, 0, 5), prague), Some(World::There { city: "Auckland", since: 5.0 }));
        assert_eq!(world(at(2026, 12, 31, 11, 10, 0), prague), Some(World::Next { city: "Suva", left: 3000.0 }));
        // Prague's own midnight is the big countdown's: London is next.
        assert_eq!(world(at(2026, 12, 31, 23, 0, 0), prague), Some(World::Next { city: "London", left: 3600.0 }));
        // Past midnight UTC the Americas are still to come.
        assert_eq!(world(at(2027, 1, 1, 4, 10, 0), prague), Some(World::Next { city: "New York", left: 3000.0 }));
        assert_eq!(world(at(2027, 1, 1, 10, 0, 0), prague), Some(World::There { city: "Honolulu", since: 0.0 }));
        // Quarter and half hours count too.
        assert_eq!(world(at(2026, 12, 31, 18, 15, 0), prague), Some(World::There { city: "Kathmandu", since: 0.0 }));
        // Baker Island is the last place on Earth.
        assert_eq!(world(at(2027, 1, 1, 11, 10, 0), prague), Some(World::Next { city: "Baker Island", left: 3000.0 }));
        assert_eq!(world(at(2027, 1, 1, 12, 10, 0), prague), None);
        assert_eq!(world(at(2027, 6, 1, 0, 0, 0), prague), None);
    }

    /// Owner: London showed the time there now, not when it's New Year.
    #[test]
    fn the_list_shows_each_new_year_on_your_clock() {
        let list = |utc: NaiveDateTime, own: i64| -> Vec<(&str, String)> { cities(utc).map(|(c, offset, _)| (c, your_time(utc, own, offset).format("%d %H:%M").to_string())).collect() };
        let prague = list(at(2026, 12, 31, 6, 49, 17), 60);
        for want in [("Auckland", "31 12:00"), ("Tokyo", "31 16:00"), ("Delhi", "31 19:30"), ("Kiritimati", "31 11:00"), ("St. John's", "01 04:30"), ("Baker Island", "01 13:00"), ("Berlin", "01 00:00"), ("London", "01 01:00"), ("New York", "01 06:00"), ("Honolulu", "01 11:00")] {
            assert!(prague.contains(&(want.0, want.1.to_string())), "{want:?} in {prague:?}");
        }
        // The same all day, and after midnight.
        assert_eq!(prague, list(at(2027, 1, 1, 3, 0, 0), 60));
        assert_eq!(time_left(15043.0), "4h 11m");
        assert_eq!(time_left(20.0), "1m");
    }

    #[test]
    fn cities_run_from_the_earliest_to_the_latest() {
        assert!(CITIES.windows(2).all(|w| w[0].1 > w[1].1));
    }
}
